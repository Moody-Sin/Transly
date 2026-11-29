use axum::{
    extract::{DefaultBodyLimit, Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::{self, Next},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::RwLock;
use tower_http::cors::CorsLayer;
use transly_core::{
    engine::{BatchItemRequest, BatchItemResult, BatchPipelineDeps},
    translate_batch_with_cache, Glossary, TranslationCache, TranslationRequest,
};

pub mod pairing;

#[derive(Serialize, Deserialize)]
pub struct StatusResponse {
    pub status: &'static str,
    pub version: &'static str,
    pub max_batch_items: usize,
    pub max_batch_total_chars: usize,
    pub max_item_chars: usize,
}

#[derive(Deserialize)]
pub struct TranslateBatchRequest {
    #[serde(default)]
    pub texts: Vec<String>,
    #[serde(default)]
    pub items: Vec<BatchItemRequest>,
    pub source_lang: Option<String>,
    pub target_lang: String,
    pub engine: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct TranslateBatchResponse {
    pub translations: Vec<String>,
    #[serde(default)]
    pub items: Vec<BatchItemResult>,
}

#[derive(Deserialize)]
pub struct PairRequestPayload {
    pub client_id: String,
    pub browser_hint: Option<String>,
}

#[derive(Serialize)]
pub struct PairRequestResponse {
    pub session_id: String,
    pub expires_in: u64,
}

#[derive(Deserialize)]
pub struct PairPollPayload {
    pub session_id: String,
    pub client_id: String,
}

pub type PairingNotifyHook = Arc<dyn Fn(&str, u64, Option<&str>) + Send + Sync>;

#[derive(Clone)]
pub struct ServerState {
    pub token: Arc<RwLock<String>>,
    pub pool: Arc<crate::engine_pool::EnginePool>,
    pub cache: Arc<TranslationCache>,
    pub glossary: Arc<RwLock<Glossary>>,
    pub concurrency_limit: Arc<tokio::sync::Semaphore>,
    pub cache_controller: Arc<crate::cache_controller::CacheController>,
    pub pairing_manager: Arc<pairing::PairingManager>,
    pub pairing_notify_hook: Option<PairingNotifyHook>,
}

impl ServerState {
    pub fn new(
        token: Arc<RwLock<String>>,
        pool: Arc<crate::engine_pool::EnginePool>,
        cache: Arc<TranslationCache>,
        glossary: Arc<RwLock<Glossary>>,
        cache_controller: Arc<crate::cache_controller::CacheController>,
    ) -> Self {
        Self {
            token,
            pool,
            cache,
            glossary,
            concurrency_limit: Arc::new(tokio::sync::Semaphore::new(10)),
            cache_controller,
            pairing_manager: Arc::new(pairing::PairingManager::new()),
            pairing_notify_hook: None,
        }
    }
}

/// 官方 Chrome 扩展 ID 白名单（做身份隔离，防止恶意扩展跨域调用 `/pair/request`）。
pub const ALLOWED_CHROME_EXT_IDS: &[&str] = &["ngfadgochghcplecgmdcjfancoikiihm"];

/// 官方 Firefox 扩展 ID 白名单（Firefox 不为临时扩展生成稳定 UUID，须显式登记）。
pub const ALLOWED_FIREFOX_EXT_IDS: &[&str] = &["d4e73b40-7988-4e89-a2e6-81525a74e2d3"];

fn is_allowed_origin(origin_str: &str) -> bool {
    if let Some(id) = origin_str.strip_prefix("chrome-extension://") {
        return ALLOWED_CHROME_EXT_IDS.contains(&id);
    }

    if let Some(id) = origin_str.strip_prefix("moz-extension://") {
        return ALLOWED_FIREFOX_EXT_IDS.contains(&id);
    }

    #[cfg(debug_assertions)]
    {
        if let Ok(uri) = origin_str.parse::<axum::http::Uri>() {
            if let Some(host) = uri.host() {
                return host == "127.0.0.1" || host == "localhost";
            }
        }
    }

    false
}

/// 恒定时间比较，防止 Bearer Token 遭计时侧信道推断。
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    use subtle::ConstantTimeEq;
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

/// 校验 Host 头是否为回环地址以抵御 DNS Rebinding（同源页面绕过 CORS 预检时由服务端 Host 校验兜底）。
fn host_header_allowed(host: &str) -> bool {
    let host = host.trim();
    let name = match host.strip_prefix('[') {
        Some(rest) => match rest.split_once(']') {
            Some((name, tail))
                if tail.is_empty()
                    || (tail.starts_with(':')
                        && !tail[1..].is_empty()
                        && tail[1..].chars().all(|c| c.is_ascii_digit())) =>
            {
                name
            }
            _ => "",
        },
        None => match host.rsplit_once(':') {
            Some((name, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => {
                name
            }
            _ => host,
        },
    };
    matches!(name, "127.0.0.1" | "localhost" | "::1")
}

async fn host_guard(request: Request, next: Next) -> Result<Response, StatusCode> {
    let allowed = request
        .headers()
        .get(axum::http::header::HOST)
        .and_then(|value| value.to_str().ok())
        .is_some_and(host_header_allowed);

    if allowed {
        Ok(next.run(request).await)
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

fn bearer_matches(header: Option<&str>, expected: &str) -> bool {
    let Some(val) = header else {
        return false;
    };
    // expected 为空时必须 fail-closed，防止空 Bearer 头在 ct_eq 下通过校验
    if expected.is_empty() {
        return false;
    }
    let Some(presented) = val.strip_prefix("Bearer ") else {
        return false;
    };
    constant_time_eq(presented.as_bytes(), expected.as_bytes())
}

pub fn create_router(
    token: Arc<RwLock<String>>,
    cache: Arc<TranslationCache>,
    pool: Arc<crate::engine_pool::EnginePool>,
    glossary: Arc<RwLock<Glossary>>,
    cache_controller: Arc<crate::cache_controller::CacheController>,
) -> Router {
    create_router_with_pairing(
        token,
        cache,
        pool,
        glossary,
        cache_controller,
        Arc::new(pairing::PairingManager::new()),
        None,
    )
}

pub fn create_router_with_pairing(
    token: Arc<RwLock<String>>,
    cache: Arc<TranslationCache>,
    pool: Arc<crate::engine_pool::EnginePool>,
    glossary: Arc<RwLock<Glossary>>,
    cache_controller: Arc<crate::cache_controller::CacheController>,
    pairing_manager: Arc<pairing::PairingManager>,
    pairing_notify_hook: Option<PairingNotifyHook>,
) -> Router {
    let state = ServerState {
        token,
        pool,
        cache,
        glossary,
        concurrency_limit: Arc::new(tokio::sync::Semaphore::new(10)),
        cache_controller,
        pairing_manager,
        pairing_notify_hook,
    };

    let protected = Router::new()
        .route("/translate", post(translate_batch_handler))
        .route("/verify_token", get(verify_token_handler))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ));

    let cors = CorsLayer::new()
        .allow_origin(tower_http::cors::AllowOrigin::predicate(
            |origin: &axum::http::HeaderValue, _parts| {
                if let Ok(s) = origin.to_str() {
                    is_allowed_origin(s)
                } else {
                    false
                }
            },
        ))
        .allow_methods([
            axum::http::Method::GET,
            axum::http::Method::POST,
            axum::http::Method::OPTIONS,
        ])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE]);

    Router::new()
        .route("/health", get(health_handler))
        .route("/pair/request", post(pair_request_handler))
        .route("/pair/poll", post(pair_poll_handler))
        .merge(protected)
        .layer(cors)
        // host_guard 须先于 cors 执行，先校验 Host 再处理 CORS 预检
        .layer(middleware::from_fn(host_guard))
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024))
        .with_state(state)
}

async fn auth_middleware(
    State(state): State<ServerState>,
    headers: HeaderMap,
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());

    let current_token = state.token.read().await;
    if bearer_matches(auth_header, current_token.as_str()) {
        drop(current_token);
        Ok(next.run(request).await)
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

#[cfg(test)]
mod auth_tests {
    use super::*;

    #[test]
    fn test_bearer_matches_exact_token() {
        assert!(bearer_matches(Some("Bearer abc123"), "abc123"));
    }

    #[test]
    fn test_bearer_rejects_malformed_and_mismatched() {
        assert!(!bearer_matches(None, "abc123"));
        assert!(!bearer_matches(Some("abc123"), "abc123"));
        assert!(!bearer_matches(Some("bearer abc123"), "abc123"));
        assert!(!bearer_matches(Some("Bearer abc12"), "abc123"));
        assert!(!bearer_matches(Some("Bearer abc124"), "abc123"));
        assert!(!bearer_matches(Some("Bearer "), "abc123"));
    }

    #[test]
    fn test_constant_time_eq_semantics() {
        assert!(constant_time_eq(b"token", b"token"));
        assert!(!constant_time_eq(b"token", b"tokeN"));
        assert!(!constant_time_eq(b"token", b"token2"));
        assert!(constant_time_eq(b"", b""));
    }
}

async fn health_handler() -> Json<StatusResponse> {
    Json(status_response())
}

async fn verify_token_handler() -> Json<StatusResponse> {
    Json(status_response())
}

async fn pair_request_handler(
    State(state): State<ServerState>,
    Json(payload): Json<PairRequestPayload>,
) -> Result<Json<PairRequestResponse>, StatusCode> {
    let client_id = payload.client_id.trim();
    if client_id.is_empty() || client_id.chars().count() > 128 {
        return Err(StatusCode::BAD_REQUEST);
    }
    if payload
        .browser_hint
        .as_deref()
        .is_some_and(|hint| hint.chars().count() > pairing::MAX_BROWSER_HINT_CHARS)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let (session_id, expires_in) = match state
        .pairing_manager
        .create_session(client_id.to_string(), payload.browser_hint.clone())
        .await
    {
        pairing::CreateSessionOutcome::Created(id, ttl) => (id, ttl),
        pairing::CreateSessionOutcome::Throttled => return Err(StatusCode::TOO_MANY_REQUESTS),
        pairing::CreateSessionOutcome::AtCapacity => {
            return Err(StatusCode::TOO_MANY_REQUESTS);
        }
    };

    if let Some(ref hook) = state.pairing_notify_hook {
        hook(&session_id, expires_in, payload.browser_hint.as_deref());
    }

    Ok(Json(PairRequestResponse {
        session_id,
        expires_in,
    }))
}

async fn pair_poll_handler(
    State(state): State<ServerState>,
    Json(payload): Json<PairPollPayload>,
) -> Result<Json<pairing::PairingPollResult>, StatusCode> {
    let current_token = state.token.read().await.clone();
    let res = state
        .pairing_manager
        .poll_session(&payload.session_id, &payload.client_id, &current_token)
        .await;
    Ok(Json(res))
}

fn status_response() -> StatusResponse {
    StatusResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        max_batch_items: transly_core::MAX_BATCH_ITEMS,
        max_batch_total_chars: transly_core::MAX_BATCH_TOTAL_CHARS,
        max_item_chars: transly_core::MAX_ITEM_CHARS,
    }
}

async fn translate_batch_handler(
    State(state): State<ServerState>,
    Json(payload): Json<TranslateBatchRequest>,
) -> Result<Json<TranslateBatchResponse>, StatusCode> {
    let unified_items: Vec<BatchItemRequest> = if !payload.items.is_empty() {
        payload.items
    } else {
        payload
            .texts
            .into_iter()
            .enumerate()
            .map(|(i, text)| BatchItemRequest {
                id: i.to_string(),
                text,
            })
            .collect()
    };

    if unified_items.is_empty() || unified_items.len() > transly_core::MAX_BATCH_ITEMS {
        return Err(StatusCode::BAD_REQUEST);
    }

    {
        let mut seen_ids = std::collections::HashSet::with_capacity(unified_items.len());
        for it in &unified_items {
            if !seen_ids.insert(&it.id) {
                return Err(StatusCode::BAD_REQUEST);
            }
        }
    }

    let total_chars: usize = unified_items.iter().map(|t| t.text.chars().count()).sum();
    if total_chars > transly_core::MAX_BATCH_TOTAL_CHARS {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    for t in &unified_items {
        if t.text.chars().count() > transly_core::MAX_ITEM_CHARS {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
    }

    let target = payload.target_lang;
    let source = payload.source_lang.unwrap_or_else(|| "auto".to_string());

    if transly_core::validate_language_pair(&source, &target).is_err() {
        return Err(StatusCode::BAD_REQUEST);
    }

    if let Some(ref eng) = payload.engine {
        if !transly_core::validate_engine_id(eng) {
            return Err(StatusCode::BAD_REQUEST);
        }
    }

    let _permit = state
        .concurrency_limit
        .try_acquire()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;

    let active_engine = if let Some(ref eng) = payload.engine {
        state.pool.get_engine(eng).await
    } else {
        state.pool.default_engine()
    };

    let glossary = state.glossary.read().await.clone();
    let (cache_enabled, start_generation) = state.cache_controller.snapshot();
    let cache_writer = crate::cache_controller::batch_cache_writer(
        state.cache_controller.clone(),
        state.cache.clone(),
        start_generation,
    );

    let requests: Vec<TranslationRequest> = unified_items
        .iter()
        .map(|it| TranslationRequest {
            text: it.text.clone(),
            source_lang: source.clone(),
            target_lang: target.clone(),
        })
        .collect();

    let outcome = translate_batch_with_cache(
        BatchPipelineDeps {
            engine: active_engine.as_ref(),
            cache: state.cache.as_ref(),
            glossary: &glossary,
            cache_enabled,
            cache_writer: Some(&cache_writer),
        },
        &requests,
    )
    .await;

    let mut final_items = Vec::with_capacity(unified_items.len());
    let mut final_translations = Vec::with_capacity(unified_items.len());

    for (item_req, res) in unified_items.into_iter().zip(outcome.results) {
        match res {
            Ok(resp) => {
                final_translations.push(resp.text.clone());
                final_items.push(BatchItemResult::Success {
                    id: item_req.id,
                    text: resp.text,
                    detected_source_lang: resp.detected_source_lang,
                    engine: resp.engine,
                });
            }
            Err(e) => {
                final_translations.push(item_req.text);
                final_items.push(BatchItemResult::Failed {
                    id: item_req.id,
                    error_kind: e.kind(),
                    message: e.to_string(),
                });
            }
        }
    }

    Ok(Json(TranslateBatchResponse {
        translations: final_translations,
        items: final_items,
    }))
}

/// `on_listening` 在 bind 成功后立即触发，因 `axum::serve` 正常情况下只在出错时返回。
#[allow(clippy::too_many_arguments)]
pub async fn start_server(
    port: u16,
    token: Arc<RwLock<String>>,
    cache: Arc<TranslationCache>,
    pool: Arc<crate::engine_pool::EnginePool>,
    glossary: Arc<RwLock<Glossary>>,
    cache_controller: Arc<crate::cache_controller::CacheController>,
    pairing_manager: Arc<pairing::PairingManager>,
    pairing_notify_hook: Option<PairingNotifyHook>,
    on_listening: impl FnOnce(),
) -> anyhow::Result<()> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    on_listening();
    axum::serve(
        listener,
        create_router_with_pairing(
            token,
            cache,
            pool,
            glossary,
            cache_controller,
            pairing_manager,
            pairing_notify_hook,
        ),
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests;
