use super::*;

#[derive(Clone, serde::Serialize)]
pub struct FloatRequest {
    pub text: String,
    pub source: &'static str,
    pub request_id: u64,
}

/// 浮窗不可见时 webview JS 可能尚未挂载，emit 会丢事件，故先入队由前端就绪后拉取；
/// 队列同时避免快捷键与剪贴板监听互相覆盖。
#[derive(Default)]
pub struct PendingFloatRequests(pub std::sync::Mutex<std::collections::VecDeque<FloatRequest>>);

pub(crate) const PENDING_FLOAT_CAPACITY: usize = 16;

impl PendingFloatRequests {
    pub fn push(&self, req: FloatRequest) -> bool {
        let Ok(mut queue) = self.0.lock() else {
            return false;
        };
        let mut dropped = false;
        while queue.len() >= PENDING_FLOAT_CAPACITY {
            queue.pop_front();
            dropped = true;
        }
        queue.push_back(req);
        dropped
    }
}

/// 独立 newtype：Tauri 按 TypeId 存 state，不能与其它 `Arc<AtomicBool>` 共用类型。
#[derive(Debug, Default)]
pub struct FloatSticky(pub std::sync::atomic::AtomicBool);

#[tauri::command]
#[specta::specta]
pub fn set_float_sticky(
    enabled: bool,
    sticky: tauri::State<'_, Arc<FloatSticky>>,
) -> Result<(), String> {
    sticky.0.store(enabled, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

/// 使用扁平字段而非 `Option<FloatRequest>`，因 tauri-specta 不支持嵌套 Option 返回值。
#[tauri::command]
#[specta::specta]
pub fn take_pending_float_request(
    pending: tauri::State<'_, Arc<PendingFloatRequests>>,
) -> Result<PendingFloatResponse, String> {
    let mut queue = pending
        .0
        .lock()
        .map_err(|e| format!("读取待处理浮窗请求失败: {e}"))?;
    Ok(match queue.pop_front() {
        Some(req) => PendingFloatResponse {
            has_request: true,
            text: req.text,
            source: req.source.to_string(),
            request_id: req.request_id as u32,
        },
        None => PendingFloatResponse {
            has_request: false,
            text: String::new(),
            source: String::new(),
            request_id: 0,
        },
    })
}

#[derive(serde::Serialize, serde::Deserialize, specta::Type)]
pub struct PendingFloatResponse {
    pub has_request: bool,
    pub text: String,
    pub source: String,
    /// u32 而非 u64：specta 禁止导出 BigInt 类型以避免 JS 精度丢失
    pub request_id: u32,
}

#[tauri::command]
#[specta::specta]
pub async fn get_server_token() -> Result<String, String> {
    tokio::task::spawn_blocking(crate::secrets::get_or_create_server_token)
        .await
        .map_err(|e| format!("Token 读取任务调度异常: {e}"))?
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn rotate_server_token(
    current_token: tauri::State<'_, Arc<RwLock<String>>>,
) -> Result<String, String> {
    let new_token = tokio::task::spawn_blocking(crate::secrets::rotate_server_token)
        .await
        .map_err(|e| format!("Token 轮换任务调度异常: {e}"))?
        .map_err(|e| e.to_string())?;
    let mut lock = current_token.write().await;
    *lock = new_token.clone();
    Ok(new_token)
}

#[tauri::command]
#[specta::specta]
pub async fn approve_pairing(
    pairing_mgr: tauri::State<'_, Arc<crate::server::pairing::PairingManager>>,
    session_id: String,
) -> Result<(), String> {
    if pairing_mgr.approve(&session_id).await {
        Ok(())
    } else {
        Err("配对会话不存在或已过期".to_string())
    }
}

#[tauri::command]
#[specta::specta]
pub async fn reject_pairing(
    pairing_mgr: tauri::State<'_, Arc<crate::server::pairing::PairingManager>>,
    session_id: String,
) -> Result<(), String> {
    if pairing_mgr.reject(&session_id).await {
        Ok(())
    } else {
        Err("配对会话不存在或已过期".to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ServerStatus {
    Starting,
    Running,
    Failed { reason: String },
}

/// 独立 newtype：Tauri 按 TypeId 存 state。
#[derive(Debug, Default)]
pub struct ServerStatusSlot(pub std::sync::Mutex<Option<ServerStatus>>);

impl ServerStatusSlot {
    pub fn set(&self, status: ServerStatus) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(status);
        }
    }

    pub fn get(&self) -> ServerStatus {
        self.0
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
            .unwrap_or(ServerStatus::Starting)
    }
}

#[tauri::command]
#[specta::specta]
pub fn get_server_status(slot: tauri::State<'_, Arc<ServerStatusSlot>>) -> ServerStatus {
    slot.get()
}

#[tauri::command]
#[specta::specta]
pub fn get_pairing_ttl_seconds() -> u32 {
    crate::server::pairing::PAIRING_SESSION_TTL_SECS as u32
}
