use async_trait::async_trait;
use serde::{Deserialize, Serialize};

pub mod batch_pipeline;
pub mod deepl;
pub mod google;
pub mod offline;
pub mod openai;
pub use batch_pipeline::{
    translate_batch_with_cache, BatchCacheRows, BatchCacheWrite, BatchPipelineDeps,
    BatchPipelineOutcome,
};
pub use deepl::DeepLEngine;
pub use google::GoogleWebEngine;
pub use offline::{OfflineEngine, OfflineEngineStatusDto};
pub use openai::OpenAIEngine;

use crate::{error::ErrorKind, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationRequest {
    pub text: String,
    pub source_lang: String,
    pub target_lang: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationResponse {
    pub text: String,
    pub detected_source_lang: Option<String>,
    pub engine: String,
}

fn deserialize_string_or_integer<'de, D>(deserializer: D) -> std::result::Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct StringOrIntegerVisitor;

    impl<'de> serde::de::Visitor<'de> for StringOrIntegerVisitor {
        type Value = String;

        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("a string or integer identifier")
        }

        fn visit_str<E>(self, v: &str) -> std::result::Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            Ok(v.to_string())
        }

        fn visit_string<E>(self, v: String) -> std::result::Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            Ok(v)
        }

        fn visit_i64<E>(self, v: i64) -> std::result::Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            Ok(v.to_string())
        }

        fn visit_u64<E>(self, v: u64) -> std::result::Result<Self::Value, E>
        where
            E: serde::de::Error,
        {
            Ok(v.to_string())
        }
    }

    deserializer.deserialize_any(StringOrIntegerVisitor)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchItemRequest {
    #[serde(deserialize_with = "deserialize_string_or_integer")]
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum BatchItemResult {
    Success {
        id: String,
        text: String,
        detected_source_lang: Option<String>,
        engine: String,
    },
    Failed {
        id: String,
        error_kind: ErrorKind,
        message: String,
    },
}

impl BatchItemResult {
    pub fn id(&self) -> &str {
        match self {
            BatchItemResult::Success { id, .. } => id,
            BatchItemResult::Failed { id, .. } => id,
        }
    }
}

pub type StreamCallback = Box<dyn Fn(&str) + Send + Sync>;

pub(crate) fn build_timed_client_with_proxy(
    builder: reqwest::ClientBuilder,
    timeout: std::time::Duration,
    proxy_url: Option<&str>,
    no_proxy: bool,
) -> reqwest::Client {
    let mut builder = builder.timeout(timeout);

    if no_proxy {
        builder = builder.no_proxy();
    } else if let Some(p) = proxy_url {
        let trimmed = p.trim();
        if !trimmed.is_empty() {
            let normalized =
                crate::proxy::normalize_proxy_url(trimmed).unwrap_or_else(|| trimmed.to_string());
            match reqwest::Proxy::all(&normalized) {
                Ok(proxy) => {
                    builder = builder.proxy(proxy);
                }
                Err(err) => {
                    eprintln!(
                        "[transly] 配置代理地址 '{}' 失败: {err}。已退化为默认连接策略。",
                        crate::proxy::redact_proxy_url(&normalized)
                    );
                }
            }
        }
    }

    match builder.build() {
        Ok(client) => client,
        Err(err) => {
            eprintln!(
                "[transly] 构建带 {}s 超时的 HTTP 客户端失败：{err}。已退化为无超时客户端，翻译请求可能长时间挂起。",
                timeout.as_secs()
            );
            reqwest::Client::new()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineCapabilities {
    pub id: String,
    pub name: String,
    pub max_batch_size: usize,
    pub supports_batch: bool,
    pub requires_api_key: bool,
    #[serde(default)]
    pub supports_streaming: bool,
}

#[async_trait]
pub trait TranslateEngine: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;

    fn capabilities(&self) -> EngineCapabilities {
        EngineCapabilities {
            id: self.id().to_string(),
            name: self.name().to_string(),
            max_batch_size: 100,
            supports_batch: true,
            requires_api_key: false,
            supports_streaming: false,
        }
    }

    async fn translate(&self, req: &TranslationRequest) -> Result<TranslationResponse>;

    async fn translate_stream(
        &self,
        req: &TranslationRequest,
        on_chunk: StreamCallback,
    ) -> Result<TranslationResponse> {
        let res = self.translate(req).await?;
        on_chunk(&res.text);
        Ok(res)
    }

    async fn translate_batch(
        &self,
        requests: &[TranslationRequest],
    ) -> Result<Vec<TranslationResponse>> {
        let mut results = Vec::with_capacity(requests.len());
        for req in requests {
            results.push(self.translate(req).await?);
        }
        Ok(results)
    }

    async fn translate_batch_tolerant(
        &self,
        requests: &[TranslationRequest],
    ) -> Vec<Result<TranslationResponse>> {
        match self.translate_batch(requests).await {
            Ok(results) => results.into_iter().map(Ok).collect(),
            Err(err) => {
                if batch_error_is_fatal(&err) {
                    return requests
                        .iter()
                        .map(|_| Err(err.clone_for_batch()))
                        .collect();
                }
                let mut tolerant = Vec::with_capacity(requests.len());
                for req in requests {
                    tolerant.push(self.translate(req).await);
                }
                tolerant
            }
        }
    }
}

fn batch_error_is_fatal(err: &crate::Error) -> bool {
    match err {
        crate::Error::Engine { message, .. } => {
            if let Some(status) = crate::error::extract_http_status(message) {
                return status == 429 || (400..=499).contains(&status);
            }
            message.contains("连接")
                || message.contains("timeout")
                || message.contains("refused")
                || message.contains("网络")
        }
        crate::Error::MissingCredentials(_) => true,
        crate::Error::Input(_) => true,
        _ => false,
    }
}

pub const MAX_BATCH_ITEMS: usize = 30;

pub const MAX_BATCH_TOTAL_CHARS: usize = 50_000;

pub const MAX_ITEM_CHARS: usize = 10_000;

pub fn plan_batch_ranges<I, S>(texts: I) -> Vec<(usize, usize)>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let lens: Vec<usize> = texts
        .into_iter()
        .map(|t| t.as_ref().chars().count())
        .collect();

    let mut ranges = Vec::new();
    let mut start = 0usize;
    let mut acc = 0usize;

    for (idx, len) in lens.iter().enumerate() {
        if *len > MAX_ITEM_CHARS {
            if start < idx {
                ranges.push((start, idx));
            }
            ranges.push((idx, idx + 1));
            start = idx + 1;
            acc = 0;
            continue;
        }

        let count = idx - start;
        let over_chars = acc + len > MAX_BATCH_TOTAL_CHARS;
        let over_items = count >= MAX_BATCH_ITEMS;

        if count > 0 && (over_chars || over_items) {
            ranges.push((start, idx));
            start = idx;
            acc = 0;
        }
        acc += len;
    }

    if start < lens.len() {
        ranges.push((start, lens.len()));
    }
    ranges
}

pub fn is_transient_retryable_status(status_code: u16) -> bool {
    matches!(status_code, 429 | 500 | 502 | 503 | 504)
}

pub async fn send_with_retry<F, Fut>(
    max_retries: usize,
    base_delay: std::time::Duration,
    mut op: F,
) -> std::result::Result<reqwest::Response, reqwest::Error>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = std::result::Result<reqwest::Response, reqwest::Error>>,
{
    let mut attempt = 0;
    loop {
        match op().await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                if attempt < max_retries && is_transient_retryable_status(status) {
                    attempt += 1;
                    tokio::time::sleep(base_delay * (1 << (attempt - 1))).await;
                    continue;
                }
                return Ok(resp);
            }
            Err(err) => {
                let is_transient = err.is_timeout() || err.is_connect() || err.is_request();
                if attempt < max_retries && is_transient {
                    attempt += 1;
                    tokio::time::sleep(base_delay * (1 << (attempt - 1))).await;
                    continue;
                }
                return Err(err);
            }
        }
    }
}

pub fn lookup_cache_with_fallback(
    cache: &crate::TranslationCache,
    engine: &dyn TranslateEngine,
    text: &str,
    source_lang: &str,
    target_lang: &str,
) -> Option<(String, String)> {
    let engine_id = engine.id();
    if let Ok(Some(cached_text)) = cache.get(text, source_lang, target_lang, engine_id) {
        return Some((cached_text, engine_id.to_string()));
    }

    None
}

pub fn lookup_batch_with_fallback(
    cache: &crate::TranslationCache,
    engine: &dyn TranslateEngine,
    items: &[BatchItemRequest],
    source_lang: &str,
    target_lang: &str,
) -> Vec<Option<(String, String)>> {
    if items.is_empty() {
        return Vec::new();
    }

    let engine_id = engine.id();
    let primary_keys: Vec<String> = items
        .iter()
        .map(|item| {
            crate::cache::TranslationCache::generate_key(
                &item.text,
                source_lang,
                target_lang,
                engine_id,
            )
        })
        .collect();

    let primary_hits = cache.get_by_keys(&primary_keys).unwrap_or_default();

    let mut results = vec![None; items.len()];
    for (idx, key) in primary_keys.into_iter().enumerate() {
        if let Some(text) = primary_hits.get(&key) {
            results[idx] = Some((text.clone(), engine_id.to_string()));
        }
    }

    results
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranges_of(texts: &[String]) -> Vec<(usize, usize)> {
        plan_batch_ranges(texts.iter())
    }

    #[test]
    fn test_non_retryable_http_statuses_are_not_retried() {
        for status in [400, 401, 403, 404, 413] {
            assert!(!is_transient_retryable_status(status), "{status} 不应重试");
        }
    }

    #[test]
    fn test_is_transient_retryable_status() {
        assert!(is_transient_retryable_status(429));
        assert!(is_transient_retryable_status(500));
        assert!(is_transient_retryable_status(502));
        assert!(is_transient_retryable_status(503));
        assert!(is_transient_retryable_status(504));

        assert!(!is_transient_retryable_status(200));
        assert!(!is_transient_retryable_status(400));
        assert!(!is_transient_retryable_status(401));
        assert!(!is_transient_retryable_status(403));
        assert!(!is_transient_retryable_status(404));
    }

    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountingStubEngine {
        batch_calls: AtomicUsize,
        item_calls: AtomicUsize,
        fail_status: u16,
    }

    #[async_trait]
    impl TranslateEngine for CountingStubEngine {
        fn id(&self) -> &str {
            "stub"
        }
        fn name(&self) -> &str {
            "Stub"
        }
        async fn translate(&self, _req: &TranslationRequest) -> Result<TranslationResponse> {
            self.item_calls.fetch_add(1, Ordering::SeqCst);
            Ok(TranslationResponse {
                text: "x".into(),
                detected_source_lang: None,
                engine: "stub".into(),
            })
        }
        async fn translate_batch(
            &self,
            _requests: &[TranslationRequest],
        ) -> Result<Vec<TranslationResponse>> {
            self.batch_calls.fetch_add(1, Ordering::SeqCst);
            Err(crate::Error::Engine {
                engine: "stub".into(),
                message: format!("批量错误 (HTTP {})", self.fail_status),
            })
        }
    }

    #[tokio::test]
    async fn test_fatal_aggregate_failure_does_not_fan_out_to_per_item_requests() {
        for status in [429u16, 401, 413] {
            let engine = CountingStubEngine {
                batch_calls: AtomicUsize::new(0),
                item_calls: AtomicUsize::new(0),
                fail_status: status,
            };
            let reqs: Vec<TranslationRequest> = (0..5)
                .map(|i| TranslationRequest {
                    text: format!("t{i}"),
                    source_lang: "auto".into(),
                    target_lang: "zh-CN".into(),
                })
                .collect();
            let results = engine.translate_batch_tolerant(&reqs).await;
            assert_eq!(results.len(), 5);
            assert!(results.iter().all(|r| r.is_err()));
            assert_eq!(engine.batch_calls.load(Ordering::SeqCst), 1);
            assert_eq!(
                engine.item_calls.load(Ordering::SeqCst),
                0,
                "HTTP {status} 属致命错误，不得逐项放大请求"
            );
        }
    }

    #[test]
    fn test_plan_batch_ranges_splits_on_char_total() {
        let texts = vec!["a".repeat(2_000); 30];
        let ranges = ranges_of(&texts);
        assert!(ranges.len() > 1, "超出字符总量上限必须切成多批");
        for (start, end) in &ranges {
            let total: usize = texts[*start..*end].iter().map(|t| t.chars().count()).sum();
            assert!(
                total <= MAX_BATCH_TOTAL_CHARS,
                "每批字符总量不得超限，实际 {total}"
            );
            assert!(
                end - start <= MAX_BATCH_ITEMS,
                "每批项数不得超限，实际 {}",
                end - start
            );
        }
        assert_eq!(ranges.first().map(|r| r.0), Some(0));
        assert_eq!(ranges.last().map(|r| r.1), Some(texts.len()));
        for pair in ranges.windows(2) {
            assert_eq!(pair[0].1, pair[1].0, "区间必须连续");
        }
    }

    #[test]
    fn test_plan_batch_ranges_splits_on_item_count() {
        let texts = vec!["hi".to_string(); 100];
        let ranges = ranges_of(&texts);
        assert_eq!(ranges, vec![(0, 30), (30, 60), (60, 90), (90, 100)]);
    }

    #[test]
    fn test_plan_batch_ranges_single_oversized_item_isolated() {
        let texts = vec!["a".repeat(60_000), "b".to_string(), "c".to_string()];
        let ranges = ranges_of(&texts);
        assert_eq!(ranges[0], (0, 1), "超长项必须独占一批");
        assert_eq!(ranges[1], (1, 3), "其余项正常成批");
    }

    #[test]
    fn test_plan_batch_ranges_isolates_item_over_item_limit() {
        let mut texts = vec!["a".repeat(20_000)];
        texts.extend(std::iter::repeat_n("hi".to_string(), 5));

        let ranges = ranges_of(&texts);
        assert_eq!(
            ranges[0],
            (0, 1),
            "超单条上限的项必须独占，不得与正常项混批"
        );
        assert_eq!(ranges[1], (1, 6), "其余项正常成批");

        assert_eq!(ranges.first().map(|r| r.0), Some(0));
        assert_eq!(ranges.last().map(|r| r.1), Some(texts.len()));
        for pair in ranges.windows(2) {
            assert_eq!(pair[0].1, pair[1].0, "区间必须连续");
        }
    }

    #[test]
    fn test_plan_batch_ranges_adjacent_oversized_items_stay_separate() {
        let texts = vec!["a".repeat(20_000), "b".repeat(20_000), "c".to_string()];
        let ranges = ranges_of(&texts);
        assert_eq!(ranges, vec![(0, 1), (1, 2), (2, 3)]);
    }

    #[test]
    fn test_plan_batch_ranges_edge_cases() {
        assert!(ranges_of(&[]).is_empty(), "空输入不得产出区间");
        assert_eq!(ranges_of(&["x".to_string()]), vec![(0, 1)]);
        let exact = vec!["a".repeat(MAX_ITEM_CHARS); 5];
        assert_eq!(ranges_of(&exact), vec![(0, 5)]);
    }

    #[test]
    fn test_batch_item_contracts() {
        let success_item = BatchItemResult::Success {
            id: "node_1".to_string(),
            text: "测试译文".to_string(),
            detected_source_lang: Some("en".to_string()),
            engine: "google_web".to_string(),
        };

        let failed_item = BatchItemResult::Failed {
            id: "node_2".to_string(),
            error_kind: ErrorKind::Engine,
            message: "请求超时".to_string(),
        };

        let json_success = serde_json::to_string(&success_item).unwrap();
        assert!(json_success.contains(r#""status":"success""#));
        assert!(json_success.contains(r#""text":"测试译文""#));

        let json_failed = serde_json::to_string(&failed_item).unwrap();
        assert!(json_failed.contains(r#""status":"failed""#));
        assert!(json_failed.contains(r#""error_kind":"engine""#));
    }

    #[test]
    fn test_lookup_batch_with_fallback() {
        let cache = crate::TranslationCache::in_memory().unwrap();
        let google = GoogleWebEngine::new();

        cache
            .set("hi", "你好", "en", "zh-CN", "google_web")
            .unwrap();

        let items = vec![
            BatchItemRequest {
                id: "1".into(),
                text: "hi".into(),
            },
            BatchItemRequest {
                id: "2".into(),
                text: "not_cached".into(),
            },
        ];

        let hits = lookup_batch_with_fallback(&cache, &google, &items, "en", "zh-CN");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0], Some(("你好".into(), "google_web".into())));
        assert_eq!(hits[1], None);
    }

    #[test]
    fn test_lookup_cache_isolates_engines_without_fallback() {
        let cache = crate::TranslationCache::in_memory().unwrap();
        let google = GoogleWebEngine::new();
        let deepl = DeepLEngine::new("dummy-key");

        cache
            .set("hi", "你好", "en", "zh-CN", "google_web")
            .unwrap();

        let hit_google = lookup_cache_with_fallback(&cache, &google, "hi", "en", "zh-CN");
        assert_eq!(hit_google, Some(("你好".into(), "google_web".into())));

        let hit_deepl = lookup_cache_with_fallback(&cache, &deepl, "hi", "en", "zh-CN");
        assert_eq!(hit_deepl, None);

        let items = vec![BatchItemRequest {
            id: "1".into(),
            text: "hi".into(),
        }];
        let batch_deepl = lookup_batch_with_fallback(&cache, &deepl, &items, "en", "zh-CN");
        assert_eq!(batch_deepl, vec![None]);
    }

    #[test]
    fn test_batch_item_request_id_deserialization_compatibility() {
        let json_str = r#"{"id":"str-id-123","text":"hello"}"#;
        let item_str: BatchItemRequest = serde_json::from_str(json_str).unwrap();
        assert_eq!(item_str.id, "str-id-123");
        assert_eq!(item_str.text, "hello");

        let json_int = r#"{"id":42,"text":"world"}"#;
        let item_int: BatchItemRequest = serde_json::from_str(json_int).unwrap();
        assert_eq!(item_int.id, "42");
        assert_eq!(item_int.text, "world");

        let json_array = r#"[{"id":1,"text":"first"},{"id":"2","text":"second"}]"#;
        let items: Vec<BatchItemRequest> = serde_json::from_str(json_array).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "1");
        assert_eq!(items[1].id, "2");
    }
}
