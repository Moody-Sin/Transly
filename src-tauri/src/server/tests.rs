use super::*;
use axum::body::Body;
use http_body_util::BodyExt;
use tower::util::ServiceExt;

/// 真实请求必带 `Host` 头，用于覆盖 `host_guard` 防线。
fn local_builder() -> axum::http::request::Builder {
    Request::builder().header(axum::http::header::HOST, "127.0.0.1:39281")
}

#[test]
fn test_host_header_allowed() {
    assert!(host_header_allowed("127.0.0.1:39281"));
    assert!(host_header_allowed("localhost:39281"));
    assert!(host_header_allowed("[::1]:39281"));
    assert!(host_header_allowed("127.0.0.1"));
    assert!(host_header_allowed("localhost"));

    assert!(!host_header_allowed("evil.com"));
    assert!(!host_header_allowed("evil.com:39281"));
    assert!(!host_header_allowed("127.0.0.1.evil.com"));
    assert!(!host_header_allowed("127.0.0.1.evil.com:39281"));
    assert!(!host_header_allowed("localhost.evil.com:39281"));
    assert!(!host_header_allowed("evil-localhost"));
    assert!(!host_header_allowed("[::1].evil.com"));
    assert!(!host_header_allowed("[::1].evil.com:39281"));
    assert!(!host_header_allowed("[::1]evil.com"));
    assert!(!host_header_allowed("[::1]:evil"));
    assert!(!host_header_allowed(""));
    assert!(!host_header_allowed("   "));
    assert!(!host_header_allowed("[::1"));
    assert!(!host_header_allowed("127.0.0.1:evil"));
}

#[tokio::test]
async fn test_dns_rebinding_host_guard_rejects_foreign_host() {
    let cache = TranslationCache::in_memory().unwrap();
    let pool = Arc::new(crate::engine_pool::EnginePool::with_default_engine(
        Arc::new(crate::engine_pool::testing::StubEngine),
    ));
    let glossary = Arc::new(RwLock::new(Glossary::new()));
    let cache_controller = Arc::new(crate::cache_controller::CacheController::new(true));
    let token = Arc::new(RwLock::new("test-token".to_string()));
    let app = create_router(token, Arc::new(cache), pool, glossary, cache_controller);

    for uri in ["/health", "/pair/request", "/pair/poll"] {
        let req = Request::builder()
            .method("POST")
            .uri(uri)
            .header(axum::http::header::HOST, "evil.com:39281")
            .header(axum::http::header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap();

        let response = app.clone().oneshot(req).await.unwrap();
        assert_eq!(
            response.status(),
            StatusCode::FORBIDDEN,
            "Host 为攻击者域名的 {uri} 必须被拒绝"
        );
    }

    let req = Request::builder()
        .method("POST")
        .uri("/health")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

const OFFICIAL_CHROME_ORIGIN: &str = "chrome-extension://ngfadgochghcplecgmdcjfancoikiihm";

#[test]
fn test_is_allowed_origin() {
    assert!(is_allowed_origin(OFFICIAL_CHROME_ORIGIN));
    assert!(is_allowed_origin(
        "moz-extension://d4e73b40-7988-4e89-a2e6-81525a74e2d3"
    ));

    assert!(
        !is_allowed_origin("chrome-extension://pppppppppppppppppppppppppppppppp"),
        "任意第三方 32 位 a-p 扩展 ID 必须被拒绝"
    );
    assert!(
        !is_allowed_origin("chrome-extension://abcdefghijklmnopabcdefghijklmnop"),
        "格式合法但不在白名单内的扩展 ID 必须被拒绝"
    );

    assert!(
        !is_allowed_origin("moz-extension://11111111-2222-3333-4444-555555555555"),
        "任意第三方 UUID 扩展必须被拒绝"
    );

    let firefox_build_script = include_str!("../../../extension/scripts/build-firefox.mjs");
    for allowed_ff_id in ALLOWED_FIREFOX_EXT_IDS {
        assert!(
            firefox_build_script.contains(&format!("{{{allowed_ff_id}}}")),
            "extension/scripts/build-firefox.mjs 必须包含服务端白名单 ID {{{allowed_ff_id}}}"
        );
    }

    assert!(!is_allowed_origin("chrome-extension://abcdefg"));
    assert!(!is_allowed_origin(
        "chrome-extension://abcdefghijklmnopabcdefghijklmnox"
    ));
    assert!(!is_allowed_origin(
        "moz-extension://d4e73b40-7988-4e89-a2e6-81525a74e2d"
    ));
    assert!(!is_allowed_origin("chrome-extension://"));
    assert!(!is_allowed_origin("https://evil.com"));
    assert!(!is_allowed_origin("http://localhost.evil.com"));
}

#[tokio::test]
async fn test_health_check() {
    let cache = TranslationCache::in_memory().unwrap();
    let pool = Arc::new(crate::engine_pool::EnginePool::with_default_engine(
        Arc::new(crate::engine_pool::testing::StubEngine),
    ));
    let glossary = Arc::new(RwLock::new(Glossary::new()));
    let cache_controller = Arc::new(crate::cache_controller::CacheController::new(true));
    let token = Arc::new(RwLock::new("test-token".to_string()));
    let app = create_router(token, Arc::new(cache), pool, glossary, cache_controller);
    let req = local_builder().uri("/health").body(Body::empty()).unwrap();

    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_cors_origin_policy() {
    let cache = TranslationCache::in_memory().unwrap();
    let pool = Arc::new(crate::engine_pool::EnginePool::with_default_engine(
        Arc::new(crate::engine_pool::testing::StubEngine),
    ));
    let glossary = Arc::new(RwLock::new(Glossary::new()));
    let cache_controller = Arc::new(crate::cache_controller::CacheController::new(true));
    let token = Arc::new(RwLock::new("test-token".to_string()));
    let app = create_router(token, Arc::new(cache), pool, glossary, cache_controller);

    let allowed_req = local_builder()
        .method("OPTIONS")
        .uri("/health")
        .header(header::ORIGIN, OFFICIAL_CHROME_ORIGIN)
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
        .body(Body::empty())
        .unwrap();
    let allowed_res = app.clone().oneshot(allowed_req).await.unwrap();
    assert_eq!(
        allowed_res
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .map(|v| v.to_str().unwrap()),
        Some(OFFICIAL_CHROME_ORIGIN)
    );

    let denied_req = local_builder()
        .method("OPTIONS")
        .uri("/health")
        .header(header::ORIGIN, "https://malicious-site.com")
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
        .body(Body::empty())
        .unwrap();
    let denied_res = app.clone().oneshot(denied_req).await.unwrap();
    assert!(denied_res
        .headers()
        .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
        .is_none());

    let third_party_req = local_builder()
        .method("OPTIONS")
        .uri("/health")
        .header(
            header::ORIGIN,
            "chrome-extension://pppppppppppppppppppppppppppppppp",
        )
        .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
        .body(Body::empty())
        .unwrap();
    let third_party_res = app.oneshot(third_party_req).await.unwrap();
    assert!(
        third_party_res
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none(),
        "第三方扩展 Origin 绝不能被 CORS 放行"
    );
}

#[tokio::test]
async fn test_translate_unauthorized() {
    let cache = TranslationCache::in_memory().unwrap();
    let pool = Arc::new(crate::engine_pool::EnginePool::with_default_engine(
        Arc::new(crate::engine_pool::testing::StubEngine),
    ));
    let glossary = Arc::new(RwLock::new(Glossary::new()));
    let cache_controller = Arc::new(crate::cache_controller::CacheController::new(true));
    let token = Arc::new(RwLock::new("valid-token".to_string()));
    let app = create_router(token, Arc::new(cache), pool, glossary, cache_controller);
    let req = local_builder()
        .method("POST")
        .uri("/translate")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"texts":["hello"],"target_lang":"zh-CN"}"#))
        .unwrap();

    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_translate_authorized() {
    let cache = Arc::new(TranslationCache::in_memory().unwrap());
    cache
        .set("hello", "你好", "auto", "zh-CN", "google_web")
        .unwrap();
    let pool = Arc::new(crate::engine_pool::EnginePool::with_default_engine(
        Arc::new(crate::engine_pool::testing::StubEngine),
    ));
    let mut glossary_instance = Glossary::new();
    glossary_instance.insert("你好", "世界你好");
    let glossary = Arc::new(RwLock::new(glossary_instance));
    let cache_controller = Arc::new(crate::cache_controller::CacheController::new(true));
    let token = Arc::new(RwLock::new("valid-token".to_string()));
    let state = ServerState::new(token, pool, cache.clone(), glossary, cache_controller);

    let app = Router::new()
        .route(
            "/translate",
            post(translate_batch_handler).layer(middleware::from_fn_with_state(
                state.clone(),
                auth_middleware,
            )),
        )
        .with_state(state);

    let req = local_builder()
        .method("POST")
        .uri("/translate")
        .header(header::AUTHORIZATION, "Bearer valid-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"texts":["hello"],"target_lang":"zh-CN"}"#))
        .unwrap();

    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = response.into_body().collect().await.unwrap().to_bytes();
    let resp: TranslateBatchResponse = serde_json::from_slice(&body).unwrap();
    assert_eq!(resp.translations, vec!["世界你好"]);

    let cached = cache.get("hello", "auto", "zh-CN", "google_web").unwrap();
    assert!(cached.is_some());
}

#[tokio::test]
async fn test_translate_cache_disabled_path() {
    let cache = Arc::new(TranslationCache::in_memory().unwrap());
    let pool = Arc::new(crate::engine_pool::EnginePool::with_default_engine(
        Arc::new(crate::engine_pool::testing::StubEngine),
    ));
    let glossary = Arc::new(RwLock::new(Glossary::new()));

    let cache_controller = Arc::new(crate::cache_controller::CacheController::new(false));

    let token = Arc::new(RwLock::new("valid-token".to_string()));
    let state = ServerState::new(token, pool, cache.clone(), glossary, cache_controller);

    let app = Router::new()
        .route(
            "/translate",
            post(translate_batch_handler).layer(middleware::from_fn_with_state(
                state.clone(),
                auth_middleware,
            )),
        )
        .with_state(state);

    cache
        .set("privacy_test", "旧译文", "auto", "zh-CN", "google_web")
        .unwrap();

    let req = local_builder()
        .method("POST")
        .uri("/translate")
        .header(header::AUTHORIZATION, "Bearer valid-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"texts":["fresh_text"],"target_lang":"zh-CN"}"#,
        ))
        .unwrap();

    let _ = app.oneshot(req).await;
    let fresh_cached = cache
        .get("fresh_text", "auto", "zh-CN", "google_web")
        .unwrap();
    assert_eq!(fresh_cached, None, "关闭缓存时绝对不可向 SQLite 写入新条目");
}

#[tokio::test]
async fn test_translate_language_and_length_validation() {
    let cache = Arc::new(TranslationCache::in_memory().unwrap());
    let pool = Arc::new(crate::engine_pool::EnginePool::with_default_engine(
        Arc::new(crate::engine_pool::testing::StubEngine),
    ));
    let glossary = Arc::new(RwLock::new(Glossary::new()));
    let cache_controller = Arc::new(crate::cache_controller::CacheController::new(true));

    let token = Arc::new(RwLock::new("valid-token".to_string()));
    let state = ServerState::new(token.clone(), pool, cache, glossary, cache_controller);

    let app = Router::new()
        .route(
            "/translate",
            post(translate_batch_handler).layer(middleware::from_fn_with_state(
                state.clone(),
                auth_middleware,
            )),
        )
        .with_state(state);

    let invalid_lang_req = local_builder()
        .method("POST")
        .uri("/translate")
        .header(header::AUTHORIZATION, "Bearer valid-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"texts":["hello"],"target_lang":"auto"}"#))
        .unwrap();
    let res = app.clone().oneshot(invalid_lang_req).await.unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);

    let huge_text = "a".repeat(50_001);
    let payload = serde_json::json!({
        "texts": [huge_text],
        "target_lang": "zh-CN"
    });
    let huge_req = local_builder()
        .method("POST")
        .uri("/translate")
        .header(header::AUTHORIZATION, "Bearer valid-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(payload.to_string()))
        .unwrap();
    let res2 = app.clone().oneshot(huge_req).await.unwrap();
    assert_eq!(res2.status(), StatusCode::PAYLOAD_TOO_LARGE);

    let invalid_engine_req = local_builder()
        .method("POST")
        .uri("/translate")
        .header(header::AUTHORIZATION, "Bearer valid-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"texts":["hello"],"target_lang":"zh-CN","engine":"unknown_provider"}"#,
        ))
        .unwrap();
    let res3 = app.clone().oneshot(invalid_engine_req).await.unwrap();
    assert_eq!(res3.status(), StatusCode::BAD_REQUEST);

    let duplicate_id_req = local_builder()
        .method("POST")
        .uri("/translate")
        .header(header::AUTHORIZATION, "Bearer valid-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"items":[{"id":"1","text":"hello"},{"id":"1","text":"world"}],"target_lang":"zh-CN"}"#,
        ))
        .unwrap();
    let res_dup = app.clone().oneshot(duplicate_id_req).await.unwrap();
    assert_eq!(
        res_dup.status(),
        StatusCode::BAD_REQUEST,
        "重复 ID 必须被 400 拒绝"
    );

    {
        let mut w = token.write().await;
        *w = "rotated-token-123456".to_string();
    }

    let old_token_req = local_builder()
        .method("POST")
        .uri("/translate")
        .header(header::AUTHORIZATION, "Bearer valid-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"texts":["hello"],"target_lang":"zh-CN"}"#))
        .unwrap();
    let res_old = app.clone().oneshot(old_token_req).await.unwrap();
    assert_eq!(
        res_old.status(),
        StatusCode::UNAUTHORIZED,
        "Token 轮换后旧 Token 必须被立即拒绝"
    );

    let new_token_req = local_builder()
        .method("POST")
        .uri("/translate")
        .header(header::AUTHORIZATION, "Bearer rotated-token-123456")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(r#"{"texts":["hello"],"target_lang":"zh-CN"}"#))
        .unwrap();
    let res_new = app.oneshot(new_token_req).await.unwrap();
    assert_eq!(
        res_new.status(),
        StatusCode::OK,
        "新 Token 必须正常鉴权通过"
    );
}

#[tokio::test]
async fn test_cache_disable_and_clear_synchronization_boundary() {
    let cache = Arc::new(TranslationCache::in_memory().unwrap());
    let controller = Arc::new(crate::cache_controller::CacheController::new(true));

    let (enabled, start_gen) = controller.snapshot();
    assert!(enabled);

    let clear_res = controller.disable_and_clear(cache.as_ref());
    assert!(clear_res.is_ok());
    assert!(!controller.is_enabled());

    let write_result = controller.set_if_current(start_gen, || {
        cache.set("concurrent_text", "译文", "en", "zh-CN", "google_web")
    });
    assert!(
        !write_result.unwrap(),
        "请求跨越关闭清空边界时，set_if_current 必须返回 Ok(false) 拒绝写入"
    );

    let read_back = cache
        .get("concurrent_text", "en", "zh-CN", "google_web")
        .unwrap();
    assert_eq!(
        read_back, None,
        "数据库中绝对不得残留关闭前发起的在途请求译文"
    );
}

#[tokio::test]
async fn test_translate_structured_batch_items() {
    let cache = Arc::new(TranslationCache::in_memory().unwrap());
    let pool = Arc::new(crate::engine_pool::EnginePool::with_default_engine(
        Arc::new(crate::engine_pool::testing::StubEngine),
    ));
    let glossary = Arc::new(RwLock::new(Glossary::new()));
    let cache_controller = Arc::new(crate::cache_controller::CacheController::new(true));
    let token = Arc::new(RwLock::new("valid-token".to_string()));

    cache
        .set("item-cached", "已缓存译文", "auto", "zh-CN", "google_web")
        .unwrap();

    let state = ServerState::new(token, pool, cache, glossary, cache_controller);

    let app = Router::new()
        .route(
            "/translate",
            post(translate_batch_handler).layer(middleware::from_fn_with_state(
                state.clone(),
                auth_middleware,
            )),
        )
        .with_state(state);

    let req = local_builder()
        .method("POST")
        .uri("/translate")
        .header(header::AUTHORIZATION, "Bearer valid-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{
                "items": [
                    {"id": "node-1", "text": "item-cached"}
                ],
                "target_lang": "zh-CN"
            }"#,
        ))
        .unwrap();

    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = response.into_body().collect().await.unwrap().to_bytes();
    let resp: TranslateBatchResponse = serde_json::from_slice(&body).unwrap();
    assert_eq!(resp.translations, vec!["已缓存译文"]);
    assert_eq!(resp.items.len(), 1);
    match &resp.items[0] {
        BatchItemResult::Success { id, text, .. } => {
            assert_eq!(id, "node-1");
            assert_eq!(text, "已缓存译文");
        }
        BatchItemResult::Failed { message, .. } => panic!("命中缓存却返回失败项: {message}"),
    }
}

#[tokio::test]
async fn test_translate_structured_batch_items_with_numeric_ids() {
    let cache = Arc::new(TranslationCache::in_memory().unwrap());
    let pool = Arc::new(crate::engine_pool::EnginePool::with_default_engine(
        Arc::new(crate::engine_pool::testing::StubEngine),
    ));
    let glossary = Arc::new(RwLock::new(Glossary::new()));
    let cache_controller = Arc::new(crate::cache_controller::CacheController::new(true));
    let token = Arc::new(RwLock::new("valid-token".to_string()));

    cache
        .set(
            "num-cached",
            "数字ID缓存译文",
            "auto",
            "zh-CN",
            "google_web",
        )
        .unwrap();

    let state = ServerState::new(token, pool, cache, glossary, cache_controller);

    let app = Router::new()
        .route(
            "/translate",
            post(translate_batch_handler).layer(middleware::from_fn_with_state(
                state.clone(),
                auth_middleware,
            )),
        )
        .with_state(state);

    let req = local_builder()
        .method("POST")
        .uri("/translate")
        .header(header::AUTHORIZATION, "Bearer valid-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{
                "items": [
                    {"id": 101, "text": "num-cached"},
                    {"id": "str-2", "text": "num-cached"}
                ],
                "target_lang": "zh-CN"
            }"#,
        ))
        .unwrap();

    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = response.into_body().collect().await.unwrap().to_bytes();
    let resp: TranslateBatchResponse = serde_json::from_slice(&body).unwrap();
    assert_eq!(resp.items.len(), 2);
    assert_eq!(resp.items[0].id(), "101");
    assert_eq!(resp.items[1].id(), "str-2");
}

#[tokio::test]
async fn test_cache_hit_isolation_without_fallback() {
    let cache = Arc::new(TranslationCache::in_memory().unwrap());
    let pool = Arc::new(crate::engine_pool::EnginePool::new());
    let glossary = Arc::new(RwLock::new(Glossary::new()));
    let cache_controller = Arc::new(crate::cache_controller::CacheController::new(true));
    let token = Arc::new(RwLock::new("valid-token".to_string()));

    cache
        .set("cache-test", "谷歌独立译文", "auto", "zh-CN", "google_web")
        .unwrap();

    let state = ServerState::new(token, pool, cache, glossary, cache_controller);

    let app = Router::new()
        .route(
            "/translate",
            post(translate_batch_handler).layer(middleware::from_fn_with_state(
                state.clone(),
                auth_middleware,
            )),
        )
        .with_state(state);

    let req = local_builder()
        .method("POST")
        .uri("/translate")
        .header(header::AUTHORIZATION, "Bearer valid-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{
                "texts": ["cache-test"],
                "target_lang": "zh-CN",
                "engine": "google_web"
            }"#,
        ))
        .unwrap();

    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);

    let body = response.into_body().collect().await.unwrap().to_bytes();
    let resp: TranslateBatchResponse = serde_json::from_slice(&body).unwrap();
    assert_eq!(resp.translations, vec!["谷歌独立译文"]);
    match &resp.items[0] {
        BatchItemResult::Success { engine, .. } => {
            assert_eq!(engine, "google_web");
        }
        BatchItemResult::Failed { message, .. } => panic!("缓存未命中: {message}"),
    }
}

fn translate_app(
    cache: Arc<TranslationCache>,
    pool: Arc<crate::engine_pool::EnginePool>,
) -> Router {
    let state = ServerState::new(
        Arc::new(RwLock::new("valid-token".to_string())),
        pool,
        cache,
        Arc::new(RwLock::new(Glossary::new())),
        Arc::new(crate::cache_controller::CacheController::new(true)),
    );
    Router::new()
        .route(
            "/translate",
            post(translate_batch_handler).layer(middleware::from_fn_with_state(
                state.clone(),
                auth_middleware,
            )),
        )
        .with_state(state)
}

fn post_translate(body: String) -> Request<Body> {
    local_builder()
        .method("POST")
        .uri("/translate")
        .header(header::AUTHORIZATION, "Bearer valid-token")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap()
}

#[tokio::test]
async fn test_health_exposes_batch_limits_matching_core_constants() {
    let cache = Arc::new(TranslationCache::in_memory().unwrap());
    let pool = Arc::new(crate::engine_pool::EnginePool::with_default_engine(
        Arc::new(crate::engine_pool::testing::StubEngine),
    ));
    let token = Arc::new(RwLock::new("test-token".to_string()));
    let app = create_router(
        token,
        cache,
        pool,
        Arc::new(RwLock::new(Glossary::new())),
        Arc::new(crate::cache_controller::CacheController::new(true)),
    );

    let res = app
        .oneshot(local_builder().uri("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let body = res.into_body().collect().await.unwrap().to_bytes();
    // StatusResponse 含 &'static str 字段，无法从切片反序列化
    let status: serde_json::Value = serde_json::from_slice(&body).unwrap();

    let max_items = status["max_batch_items"].as_u64().unwrap() as usize;
    let max_total = status["max_batch_total_chars"].as_u64().unwrap() as usize;
    let max_item = status["max_item_chars"].as_u64().unwrap() as usize;
    assert_eq!(max_items, transly_core::MAX_BATCH_ITEMS);
    assert_eq!(max_total, transly_core::MAX_BATCH_TOTAL_CHARS);
    assert_eq!(max_item, transly_core::MAX_ITEM_CHARS);
    assert!(max_items > 0 && max_total > 0);
}

#[tokio::test]
async fn test_batch_over_char_total_is_rejected_while_under_item_limit() {
    let cache = Arc::new(TranslationCache::in_memory().unwrap());
    let pool = Arc::new(crate::engine_pool::EnginePool::with_default_engine(
        Arc::new(crate::engine_pool::testing::StubEngine),
    ));
    let app = translate_app(cache, pool);

    let per_item = (transly_core::MAX_BATCH_TOTAL_CHARS / 4) + 1;
    let items: Vec<_> = (0..4)
        .map(|i| serde_json::json!({ "id": format!("n{i}"), "text": "a".repeat(per_item) }))
        .collect();
    assert!(
        items.len() < transly_core::MAX_BATCH_ITEMS,
        "项数必须未超限"
    );

    let payload = serde_json::json!({ "items": items, "target_lang": "zh-CN" });
    let res = app
        .clone()
        .oneshot(post_translate(payload.to_string()))
        .await
        .unwrap();
    assert_eq!(
        res.status(),
        StatusCode::PAYLOAD_TOO_LARGE,
        "字符总量超限必须拒绝，否则引擎侧会生成超长请求"
    );

    let small: Vec<_> = (0..4)
        .map(|i| serde_json::json!({ "id": format!("n{i}"), "text": "a".repeat(10) }))
        .collect();
    let payload = serde_json::json!({ "items": small, "target_lang": "zh-CN" });
    let res = app
        .oneshot(post_translate(payload.to_string()))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK, "总量在上限内必须放行");
}

#[tokio::test]
async fn test_batch_item_count_over_limit_is_rejected() {
    let cache = Arc::new(TranslationCache::in_memory().unwrap());
    let pool = Arc::new(crate::engine_pool::EnginePool::with_default_engine(
        Arc::new(crate::engine_pool::testing::StubEngine),
    ));
    let app = translate_app(cache, pool);

    let items: Vec<_> = (0..=transly_core::MAX_BATCH_ITEMS)
        .map(|i| serde_json::json!({ "id": format!("n{i}"), "text": "hi" }))
        .collect();
    let payload = serde_json::json!({ "items": items, "target_lang": "zh-CN" });
    let res = app
        .oneshot(post_translate(payload.to_string()))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_pairing_session_lifecycle() {
    let pairing_mgr = Arc::new(pairing::PairingManager::new());
    let (session_id, expires_in) = match pairing_mgr
        .create_session("client-1".to_string(), Some("Chrome".to_string()))
        .await
    {
        pairing::CreateSessionOutcome::Created(id, ttl) => (id, ttl),
        other => panic!("首次配对必须成功创建会话，实际 {other:?}"),
    };
    assert_eq!(expires_in, pairing::PAIRING_SESSION_TTL_SECS);

    let poll_res = pairing_mgr
        .poll_session(&session_id, "client-1", "real-token-123")
        .await;
    assert_eq!(poll_res, pairing::PairingPollResult::Pending);

    let approved = pairing_mgr.approve(&session_id).await;
    assert!(approved);

    let poll_res2 = pairing_mgr
        .poll_session(&session_id, "client-1", "real-token-123")
        .await;
    assert_eq!(
        poll_res2,
        pairing::PairingPollResult::Approved {
            token: "real-token-123".to_string()
        }
    );

    let poll_res3 = pairing_mgr
        .poll_session(&session_id, "client-1", "real-token-123")
        .await;
    assert_eq!(poll_res3, pairing::PairingPollResult::Expired);
}

#[tokio::test]
async fn test_pairing_reject_and_client_mismatch() {
    let pairing_mgr = Arc::new(pairing::PairingManager::new());
    let session_id = match pairing_mgr
        .create_session("client-1".to_string(), None)
        .await
    {
        pairing::CreateSessionOutcome::Created(id, _) => id,
        other => panic!("配对必须成功创建会话，实际 {other:?}"),
    };

    let poll_mismatch = pairing_mgr
        .poll_session(&session_id, "evil-client", "real-token")
        .await;
    assert_eq!(poll_mismatch, pairing::PairingPollResult::Expired);

    let session_id2 = match pairing_mgr
        .create_session("client-2".to_string(), None)
        .await
    {
        pairing::CreateSessionOutcome::Created(id, _) => id,
        other => panic!("配对必须成功创建会话，实际 {other:?}"),
    };
    let rejected = pairing_mgr.reject(&session_id2).await;
    assert!(rejected);

    let poll_reject = pairing_mgr
        .poll_session(&session_id2, "client-2", "real-token")
        .await;
    assert_eq!(poll_reject, pairing::PairingPollResult::Rejected);
}

/// 会话表满时必须拒绝新请求，绝不可淘汰他人仍在等待的有效会话：
/// `/pair/request` 位于鉴权之外，任何本机进程都能泛洪，淘汰最早的会话即可对正常扩展构成配对拒绝服务。
#[tokio::test]
async fn test_pairing_manager_rejects_new_session_instead_of_evicting_existing() {
    let pairing_mgr = Arc::new(pairing::PairingManager::new());
    let mut created = Vec::new();

    let victim = match pairing_mgr
        .create_session("legit-extension".to_string(), None)
        .await
    {
        pairing::CreateSessionOutcome::Created(id, _) => id,
        other => panic!("正常扩展必须能创建会话，实际 {other:?}"),
    };

    // 攻击者用不同 client_id 持续灌会话表，不等待限流窗口：容量的硬上界不依赖限流节奏。
    for i in 0..(pairing::MAX_PENDING_SESSIONS * 4) {
        if let pairing::CreateSessionOutcome::Created(sid, _) = pairing_mgr
            .create_session(format!("attacker-{i}"), None)
            .await
        {
            created.push(sid);
        }
    }

    assert!(
        created.len() <= pairing::MAX_PENDING_SESSIONS,
        "接受的新会话数不得超过容量上限，实际 {}",
        created.len()
    );

    let res = pairing_mgr
        .poll_session(&victim, "legit-extension", "token")
        .await;
    assert_eq!(
        res,
        pairing::PairingPollResult::Pending,
        "正常扩展的等待会话绝不能被泛洪请求挤掉"
    );
}

/// 随机 client_id 也必须在全局层面被限流：仅按 client_id 节流可被“每次换新 ID”绕过，
/// 少量并发请求即可占满会话表，让正常扩展在 TTL 内无法配对。
#[tokio::test]
async fn test_pairing_manager_global_throttle_blocks_random_client_id_flood() {
    let pairing_mgr = Arc::new(pairing::PairingManager::new());

    let mut created = 0;
    for i in 0..pairing::MAX_PENDING_SESSIONS {
        if matches!(
            pairing_mgr
                .create_session(format!("attacker-{i}"), None)
                .await,
            pairing::CreateSessionOutcome::Created(_, _)
        ) {
            created += 1;
        }
    }

    assert_eq!(
        created,
        pairing::PAIRING_GLOBAL_BURST,
        "同一窗口内只允许突发 {} 个新会话，其余必须被全局限流拦下",
        pairing::PAIRING_GLOBAL_BURST
    );
}

/// 全局限流的长期稳态容纳量必须严格小于会话表容量。
///
/// 稳态下同时在世的会话数趋近于 `burst / window × TTL`。若该值 ≥ `MAX_PENDING_SESSIONS`，
/// 攻击者按窗口节奏持续请求即可占满全部槽位，让正常扩展在 TTL 内始终收到 429。
#[test]
fn test_pairing_global_throttle_steady_state_below_capacity() {
    use pairing::{
        MAX_PENDING_SESSIONS, PAIRING_GLOBAL_BURST, PAIRING_GLOBAL_WINDOW_SECS,
        PAIRING_SESSION_TTL_SECS,
    };

    let steady_state_upper_bound =
        PAIRING_GLOBAL_BURST as u64 * PAIRING_SESSION_TTL_SECS / PAIRING_GLOBAL_WINDOW_SECS;

    assert!(
        steady_state_upper_bound < MAX_PENDING_SESSIONS as u64,
        "全局限流的稳态容纳量（{steady_state_upper_bound} = burst {PAIRING_GLOBAL_BURST} \
         / window {PAIRING_GLOBAL_WINDOW_SECS}s × TTL {PAIRING_SESSION_TTL_SECS}s）\
         必须严格小于会话表容量 {MAX_PENDING_SESSIONS}，否则攻击者跨窗口持续请求即可占满\
         全部槽位，令正常扩展在 TTL 内无法配对。请调大 window 或调小 burst。"
    );
}

/// 同一 client_id 在节流窗口内重复请求必须被拒绝，避免配对弹窗轰炸。
#[tokio::test]
async fn test_pairing_manager_throttles_repeated_requests_from_same_client() {
    let pairing_mgr = Arc::new(pairing::PairingManager::new());

    assert!(matches!(
        pairing_mgr
            .create_session("flooder".to_string(), None)
            .await,
        pairing::CreateSessionOutcome::Created(_, _)
    ));

    assert_eq!(
        pairing_mgr
            .create_session("flooder".to_string(), None)
            .await,
        pairing::CreateSessionOutcome::Throttled,
        "同一 client_id 的密集重复请求必须被节流"
    );
}

/// 同一 client_id 重复请求应复用既有会话，而不是让扩展把自己的会话作废。
#[tokio::test]
async fn test_pairing_manager_reuses_existing_session_for_same_client() {
    let pairing_mgr = Arc::new(pairing::PairingManager::new());

    let first = match pairing_mgr
        .create_session("client-x".to_string(), None)
        .await
    {
        pairing::CreateSessionOutcome::Created(id, _) => id,
        other => panic!("首次创建应成功，实际 {other:?}"),
    };

    tokio::time::sleep(std::time::Duration::from_secs(
        pairing::PAIRING_MIN_REQUEST_INTERVAL_SECS + 1,
    ))
    .await;

    let second = match pairing_mgr
        .create_session("client-x".to_string(), None)
        .await
    {
        pairing::CreateSessionOutcome::Created(id, _) => id,
        other => panic!("复用请求应返回会话，实际 {other:?}"),
    };

    assert_eq!(first, second, "同一 client_id 必须复用既有未决会话");
}

#[tokio::test]
async fn test_pair_request_rejects_oversized_browser_hint() {
    let cache = TranslationCache::in_memory().unwrap();
    let pool = Arc::new(crate::engine_pool::EnginePool::with_default_engine(
        Arc::new(crate::engine_pool::testing::StubEngine),
    ));
    let app = create_router(
        Arc::new(RwLock::new("token".to_string())),
        Arc::new(cache),
        pool,
        Arc::new(RwLock::new(Glossary::new())),
        Arc::new(crate::cache_controller::CacheController::new(true)),
    );
    let body = serde_json::json!({
        "client_id": "client",
        "browser_hint": "x".repeat(pairing::MAX_BROWSER_HINT_CHARS + 1)
    });
    let req = local_builder()
        .method("POST")
        .uri("/pair/request")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = app.oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn test_pairing_throttle_table_has_hard_cap() {
    let mgr = pairing::PairingManager::new();
    for i in 0..(pairing::MAX_CLIENT_THROTTLE_ENTRIES * 3) {
        let _ = mgr.create_session(format!("flood-client-{i}"), None).await;
    }
    assert!(
        mgr.throttle_table_len().await <= pairing::MAX_CLIENT_THROTTLE_ENTRIES,
        "节流表必须受硬上限约束，实际 {} 条",
        mgr.throttle_table_len().await
    );
}

#[tokio::test]
async fn test_pairing_http_endpoints_roundtrip() {
    let cache = TranslationCache::in_memory().unwrap();
    let pool = Arc::new(crate::engine_pool::EnginePool::with_default_engine(
        Arc::new(crate::engine_pool::testing::StubEngine),
    ));
    let glossary = Arc::new(RwLock::new(Glossary::new()));
    let cache_controller = Arc::new(crate::cache_controller::CacheController::new(true));
    let token = Arc::new(RwLock::new("secret-pairing-token".to_string()));
    let pairing_manager = Arc::new(pairing::PairingManager::new());

    let app = create_router_with_pairing(
        token,
        Arc::new(cache),
        pool,
        glossary,
        cache_controller,
        pairing_manager.clone(),
        None,
    );

    let req_body = serde_json::json!({
        "client_id": "test-ext-1",
        "browser_hint": "Chrome"
    });
    let req = local_builder()
        .method("POST")
        .uri("/pair/request")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, OFFICIAL_CHROME_ORIGIN)
        .body(Body::from(req_body.to_string()))
        .unwrap();

    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let data: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let session_id = data["session_id"].as_str().unwrap().to_string();
    assert!(!session_id.is_empty());

    let poll_body = serde_json::json!({
        "session_id": session_id,
        "client_id": "test-ext-1"
    });
    let poll_req = local_builder()
        .method("POST")
        .uri("/pair/poll")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, OFFICIAL_CHROME_ORIGIN)
        .body(Body::from(poll_body.to_string()))
        .unwrap();
    let poll_res = app.clone().oneshot(poll_req).await.unwrap();
    assert_eq!(poll_res.status(), StatusCode::OK);
    let poll_bytes = poll_res.into_body().collect().await.unwrap().to_bytes();
    let poll_data: serde_json::Value = serde_json::from_slice(&poll_bytes).unwrap();
    assert_eq!(poll_data["status"], "pending");

    assert!(pairing_manager.approve(&session_id).await);

    let poll_req2 = local_builder()
        .method("POST")
        .uri("/pair/poll")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, OFFICIAL_CHROME_ORIGIN)
        .body(Body::from(poll_body.to_string()))
        .unwrap();
    let poll_res2 = app.clone().oneshot(poll_req2).await.unwrap();
    assert_eq!(poll_res2.status(), StatusCode::OK);
    let poll_bytes2 = poll_res2.into_body().collect().await.unwrap().to_bytes();
    let poll_data2: serde_json::Value = serde_json::from_slice(&poll_bytes2).unwrap();
    assert_eq!(poll_data2["status"], "approved");
    assert_eq!(poll_data2["token"], "secret-pairing-token");
}

#[tokio::test]
async fn test_e2e_extension_batch_translate_and_fallback_flow() {
    let cache = Arc::new(TranslationCache::in_memory().unwrap());
    let pool = Arc::new(crate::engine_pool::EnginePool::with_default_engine(
        Arc::new(crate::engine_pool::testing::StubEngine),
    ));
    let mut glossary_instance = Glossary::new();
    glossary_instance.insert_with_options("agent", "智能体", false);
    let glossary = Arc::new(RwLock::new(glossary_instance));
    let glossary_for_test = glossary.clone();
    let cache_controller = Arc::new(crate::cache_controller::CacheController::new(true));
    let token = Arc::new(RwLock::new("e2e-session-token".to_string()));

    let app = create_router(token, cache.clone(), pool, glossary, cache_controller);

    let batch_req_body = serde_json::json!({
        "items": [
            { "id": "node_1", "text": "Hello world with Agent" },
            { "id": "node_2", "text": "Another paragraph for testing" }
        ],
        "source_lang": "auto",
        "target_lang": "zh-CN",
        "engine": "google_web"
    });

    let req = local_builder()
        .method("POST")
        .uri("/translate")
        .header(header::AUTHORIZATION, "Bearer e2e-session-token")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, OFFICIAL_CHROME_ORIGIN)
        .body(Body::from(batch_req_body.to_string()))
        .unwrap();

    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let resp: TranslateBatchResponse = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(resp.items.len(), 2);

    if let BatchItemResult::Success { ref text, .. } = resp.items[0] {
        assert!(text.contains("智能体"), "术语替换应生效: {text}");
    } else {
        panic!("第一项应为成功结果");
    }

    let cached_1 = cache
        .get("Hello world with 智能体", "auto", "zh-CN", "google_web")
        .unwrap();
    let cached_2 = cache
        .get(
            "Another paragraph for testing",
            "auto",
            "zh-CN",
            "google_web",
        )
        .unwrap();
    assert!(cached_1.is_some(), "第一项应已被写入缓存");
    assert!(cached_2.is_some(), "第二项应已被写入缓存");

    let req2 = local_builder()
        .method("POST")
        .uri("/translate")
        .header(header::AUTHORIZATION, "Bearer e2e-session-token")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, OFFICIAL_CHROME_ORIGIN)
        .body(Body::from(batch_req_body.to_string()))
        .unwrap();

    let res2 = app.clone().oneshot(req2).await.unwrap();
    assert_eq!(res2.status(), StatusCode::OK);
    let bytes2 = res2.into_body().collect().await.unwrap().to_bytes();
    let resp2: TranslateBatchResponse = serde_json::from_slice(&bytes2).unwrap();
    assert_eq!(resp2.items.len(), 2);
    {
        let mut g = glossary_for_test.write().await;
        g.insert_with_options("World", "宇宙", false);
    }
    let req3 = local_builder()
        .method("POST")
        .uri("/translate")
        .header(header::AUTHORIZATION, "Bearer e2e-session-token")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, OFFICIAL_CHROME_ORIGIN)
        .body(Body::from(batch_req_body.to_string()))
        .unwrap();
    let res3 = app.clone().oneshot(req3).await.unwrap();
    assert_eq!(res3.status(), StatusCode::OK);
    let bytes3 = res3.into_body().collect().await.unwrap().to_bytes();
    let resp3: TranslateBatchResponse = serde_json::from_slice(&bytes3).unwrap();
    if let BatchItemResult::Success { ref text, .. } = resp3.items[0] {
        assert!(
            text.contains("宇宙") && text.contains("智能体"),
            "新增源语言术语后，不得被旧的未替换缓存屏蔽: {text}"
        );
    } else {
        panic!("第一项应为成功结果");
    }
}

#[tokio::test]
async fn test_real_tcp_server_e2e_lifecycle() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let cache = Arc::new(TranslationCache::in_memory().unwrap());
    let pool = Arc::new(crate::engine_pool::EnginePool::with_default_engine(
        Arc::new(crate::engine_pool::testing::StubEngine),
    ));
    let mut glossary_instance = Glossary::new();
    glossary_instance.insert_with_options("pipeline", "流水线", false);
    let glossary = Arc::new(RwLock::new(glossary_instance));
    let cache_controller = Arc::new(crate::cache_controller::CacheController::new(true));
    let token = Arc::new(RwLock::new("real-tcp-secret-token".to_string()));
    let pairing_manager = Arc::new(pairing::PairingManager::new());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("绑定测试 TCP 回环端口失败");
    let port = listener.local_addr().unwrap().port();

    let app = create_router_with_pairing(
        token.clone(),
        cache.clone(),
        pool,
        glossary,
        cache_controller,
        pairing_manager.clone(),
        None,
    );

    let server_handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let send_raw = |req: String| async move {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .expect("TCP 连接服务端失败");
        stream
            .write_all(req.as_bytes())
            .await
            .expect("写入请求失败");
        let mut response = Vec::new();
        stream
            .read_to_end(&mut response)
            .await
            .expect("读取响应失败");
        let resp_str = String::from_utf8_lossy(&response).to_string();
        let status = resp_str
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        (status, resp_str)
    };

    let req_health =
        format!("GET /health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    let (status, body) = send_raw(req_health).await;
    assert_eq!(status, 200, "/health 必须返回 200: {body}");
    assert!(body.contains(r#""status":"ok""#), "必须包含 status:ok");
    assert!(
        body.contains("max_batch_items"),
        "必须公开批量上限供客户端切批"
    );

    let req_rebinding = format!(
        "GET /health HTTP/1.1\r\nHost: attacker-domain.com:{port}\r\nConnection: close\r\n\r\n"
    );
    let (status_rebinding, _) = send_raw(req_rebinding).await;
    assert_eq!(
        status_rebinding, 403,
        "非回环 Host 必须在真实 TCP 连接中被 403 拒绝"
    );

    let pair_body = r#"{"client_id":"playwright-ext","browser_hint":"Edge"}"#;
    let req_pair = format!(
        "POST /pair/request HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        pair_body.len(),
        pair_body
    );
    let (pair_status, pair_resp) = send_raw(req_pair).await;
    assert_eq!(pair_status, 200, "配对申请必须返回 200: {pair_resp}");
    let session_id_start = pair_resp
        .find(r#""session_id":""#)
        .expect("响应需包含 session_id")
        + 14;
    let session_id_end = pair_resp[session_id_start..].find('"').unwrap() + session_id_start;
    let session_id = &pair_resp[session_id_start..session_id_end];

    let poll_body = format!(r#"{{"session_id":"{session_id}","client_id":"playwright-ext"}}"#);
    let req_poll_pending = format!(
        "POST /pair/poll HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        poll_body.len(),
        poll_body
    );
    let (poll_pending_status, poll_pending_resp) = send_raw(req_poll_pending).await;
    assert_eq!(poll_pending_status, 200);
    assert!(poll_pending_resp.contains(r#""status":"pending""#));

    let approve_ok = pairing_manager.approve(session_id).await;
    assert!(approve_ok, "服务端批准配对会话应成功");

    let req_poll_approved = format!(
        "POST /pair/poll HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        poll_body.len(),
        poll_body
    );
    let (poll_appr_status, poll_appr_resp) = send_raw(req_poll_approved).await;
    assert_eq!(poll_appr_status, 200);
    assert!(poll_appr_resp.contains(r#""status":"approved""#));
    assert!(
        poll_appr_resp.contains("real-tcp-secret-token"),
        "必须返回对应服务端 Token"
    );

    let trans_body = r#"{"items":[{"id":"1","text":"Test Pipeline"}],"target_lang":"zh-CN"}"#;
    let req_unauth = format!(
        "POST /translate HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer wrong-token\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        trans_body.len(),
        trans_body
    );
    let (unauth_status, _) = send_raw(req_unauth).await;
    assert_eq!(unauth_status, 401, "错误 Token 必须返回 401 Unauthorized");

    let req_auth = format!(
        "POST /translate HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer real-tcp-secret-token\r\nOrigin: {OFFICIAL_CHROME_ORIGIN}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        trans_body.len(),
        trans_body
    );
    let (auth_status, auth_resp) = send_raw(req_auth).await;
    assert_eq!(auth_status, 200, "授权请求必须返回 200: {auth_resp}");
    assert!(
        auth_resp.contains("流水线"),
        "术语库必须生效且在译文中体现: {auth_resp}"
    );
    assert!(
        auth_resp.contains(r#""status":"success""#),
        "响应必须包含成功状态项"
    );

    server_handle.abort();
}
