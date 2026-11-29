use std::collections::HashMap;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

pub const PAIRING_SESSION_TTL_SECS: u64 = 60;
pub const MAX_PENDING_SESSIONS: usize = 16;

/// 同一 `client_id` 发起配对的最小间隔（秒），防止未鉴权的 `/pair/request` 弹窗轰炸。
pub const PAIRING_MIN_REQUEST_INTERVAL_SECS: u64 = 5;

/// 全局限流窗口与突发上限，须满足不变式：`burst / window × TTL < MAX_PENDING_SESSIONS`，
/// 防止随机 `client_id` 跨窗口占满会话表。
pub const PAIRING_GLOBAL_WINDOW_SECS: u64 = 15;
pub const PAIRING_GLOBAL_BURST: usize = 3;
pub const MAX_CLIENT_THROTTLE_ENTRIES: usize = MAX_PENDING_SESSIONS * 4;
pub const MAX_BROWSER_HINT_CHARS: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PairingStatus {
    Pending,
    Approved,
    Rejected,
    Expired,
}

#[derive(Debug, Clone)]
pub struct PairingSession {
    pub session_id: String,
    pub client_id: String,
    pub browser_hint: Option<String>,
    pub created_at: Instant,
    pub expires_at: Instant,
    pub status: PairingStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "status", rename_all = "lowercase")]
pub enum PairingPollResult {
    Pending,
    Approved { token: String },
    Rejected,
    Expired,
}

pub struct PairingManager {
    sessions: RwLock<HashMap<String, PairingSession>>,
    last_request_at: RwLock<HashMap<String, Instant>>,
    recent_creations: RwLock<std::collections::VecDeque<Instant>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreateSessionOutcome {
    Created(String, u64),
    Throttled,
    AtCapacity,
}

impl PairingManager {
    pub fn new() -> Self {
        Self {
            sessions: RwLock::new(HashMap::new()),
            last_request_at: RwLock::new(HashMap::new()),
            recent_creations: RwLock::new(std::collections::VecDeque::new()),
        }
    }

    #[cfg(test)]
    pub async fn throttle_table_len(&self) -> usize {
        self.last_request_at.read().await.len()
    }

    pub async fn create_session(
        &self,
        client_id: String,
        browser_hint: Option<String>,
    ) -> CreateSessionOutcome {
        let now = Instant::now();

        {
            let mut last = self.last_request_at.write().await;
            if let Some(prev) = last.get(&client_id) {
                if now.duration_since(*prev)
                    < Duration::from_secs(PAIRING_MIN_REQUEST_INTERVAL_SECS)
                {
                    return CreateSessionOutcome::Throttled;
                }
            }
            if !last.contains_key(&client_id) && last.len() >= MAX_CLIENT_THROTTLE_ENTRIES {
                last.retain(|_, t| now.duration_since(*t) < Duration::from_secs(300));
                if last.len() >= MAX_CLIENT_THROTTLE_ENTRIES {
                    return CreateSessionOutcome::Throttled;
                }
            }
            last.insert(client_id.clone(), now);
        }

        let mut lock = self.sessions.write().await;

        lock.retain(|_, s| s.expires_at > now);

        if let Some(existing) = lock.values().find(|s| s.client_id == client_id) {
            let remaining = existing
                .expires_at
                .saturating_duration_since(now)
                .as_secs()
                .max(1);
            return CreateSessionOutcome::Created(existing.session_id.clone(), remaining);
        }

        {
            let mut recent = self.recent_creations.write().await;
            let window = Duration::from_secs(PAIRING_GLOBAL_WINDOW_SECS);
            while recent
                .front()
                .is_some_and(|t| now.duration_since(*t) >= window)
            {
                recent.pop_front();
            }
            if recent.len() >= PAIRING_GLOBAL_BURST {
                return CreateSessionOutcome::Throttled;
            }
            recent.push_back(now);
        }

        if lock.len() >= MAX_PENDING_SESSIONS {
            return CreateSessionOutcome::AtCapacity;
        }

        let session_id = crate::secrets::generate_token();
        let expires_at = now + Duration::from_secs(PAIRING_SESSION_TTL_SECS);

        let session = PairingSession {
            session_id: session_id.clone(),
            client_id,
            browser_hint,
            created_at: now,
            expires_at,
            status: PairingStatus::Pending,
        };
        lock.insert(session_id.clone(), session);

        CreateSessionOutcome::Created(session_id, PAIRING_SESSION_TTL_SECS)
    }

    pub async fn poll_session(
        &self,
        session_id: &str,
        client_id: &str,
        token: &str,
    ) -> PairingPollResult {
        let mut lock = self.sessions.write().await;
        let now = Instant::now();
        lock.retain(|_, s| now < s.expires_at);

        let Some(session) = lock.get_mut(session_id) else {
            return PairingPollResult::Expired;
        };

        if session.client_id != client_id {
            lock.remove(session_id);
            return PairingPollResult::Expired;
        }

        match session.status {
            PairingStatus::Pending => PairingPollResult::Pending,
            PairingStatus::Rejected => {
                let res = PairingPollResult::Rejected;
                lock.remove(session_id);
                res
            }
            PairingStatus::Expired => {
                lock.remove(session_id);
                PairingPollResult::Expired
            }
            PairingStatus::Approved => {
                let res = PairingPollResult::Approved {
                    token: token.to_string(),
                };
                lock.remove(session_id);
                res
            }
        }
    }

    pub async fn approve(&self, session_id: &str) -> bool {
        let mut lock = self.sessions.write().await;
        let now = Instant::now();
        lock.retain(|_, s| now < s.expires_at);

        if let Some(session) = lock.get_mut(session_id) {
            if session.status == PairingStatus::Pending {
                session.status = PairingStatus::Approved;
                return true;
            }
        }
        false
    }

    pub async fn reject(&self, session_id: &str) -> bool {
        let mut lock = self.sessions.write().await;
        let now = Instant::now();
        lock.retain(|_, s| now < s.expires_at);

        if let Some(session) = lock.get_mut(session_id) {
            if session.status == PairingStatus::Pending {
                session.status = PairingStatus::Rejected;
                return true;
            }
        }
        false
    }
}

impl Default for PairingManager {
    fn default() -> Self {
        Self::new()
    }
}
