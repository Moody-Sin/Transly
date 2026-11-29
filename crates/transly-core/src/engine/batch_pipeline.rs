use crate::engine::{TranslateEngine, MAX_ITEM_CHARS};
use crate::{Glossary, Result, TranslationCache, TranslationRequest, TranslationResponse};

pub type BatchCacheRows = Vec<(String, String, String, String, String)>;
pub type BatchCacheWrite = std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>;
pub type BatchCacheWriter<'a> = dyn Fn(BatchCacheRows) -> BatchCacheWrite + Send + Sync + 'a;

pub struct BatchPipelineDeps<'a> {
    pub engine: &'a dyn TranslateEngine,
    pub cache: &'a TranslationCache,
    pub glossary: &'a Glossary,
    pub cache_enabled: bool,
    pub cache_writer: Option<&'a BatchCacheWriter<'a>>,
}

pub struct BatchPipelineOutcome {
    pub results: Vec<Result<TranslationResponse>>,
    pub cache_hits: usize,
}

pub async fn translate_batch_with_cache(
    deps: BatchPipelineDeps<'_>,
    requests: &[TranslationRequest],
) -> BatchPipelineOutcome {
    if requests.is_empty() {
        return BatchPipelineOutcome {
            results: Vec::new(),
            cache_hits: 0,
        };
    }

    let BatchPipelineDeps {
        engine,
        cache,
        glossary,
        cache_enabled,
        cache_writer,
    } = deps;

    let effective: Vec<String> = if glossary.is_empty() {
        requests.iter().map(|r| r.text.clone()).collect()
    } else {
        requests.iter().map(|r| glossary.apply(&r.text)).collect()
    };

    let mut results: Vec<Option<Result<TranslationResponse>>> =
        (0..requests.len()).map(|_| None).collect();
    for (idx, text) in effective.iter().enumerate() {
        if text.chars().count() > MAX_ITEM_CHARS {
            results[idx] = Some(Err(crate::Error::Input(format!(
                "翻译文本超长（{} 字符，上限 {MAX_ITEM_CHARS}）",
                text.chars().count()
            ))));
        }
    }

    let mut cache_hits = 0usize;
    if cache_enabled {
        let engine_id = engine.id();
        let keys: Vec<String> = effective
            .iter()
            .zip(requests.iter())
            .map(|(text, req)| {
                TranslationCache::generate_key(text, &req.source_lang, &req.target_lang, engine_id)
            })
            .collect();

        let hits = match cache.get_by_keys(&keys) {
            Ok(hits) => hits,
            Err(err) => {
                eprintln!(
                    "[transly] 批量缓存读取失败，按未命中继续（可能重复消耗 API 配额）: {err}"
                );
                std::collections::HashMap::new()
            }
        };
        for (idx, key) in keys.iter().enumerate() {
            if results[idx].is_some() {
                continue;
            }
            if let Some(cached) = hits.get(key) {
                results[idx] = Some(Ok(TranslationResponse {
                    text: cached.clone(),
                    detected_source_lang: None,
                    engine: engine_id.to_string(),
                }));
                cache_hits += 1;
            }
        }
    }

    let pending: Vec<(usize, &TranslationRequest, &str)> = requests
        .iter()
        .zip(effective.iter())
        .enumerate()
        .filter(|(idx, _)| results[*idx].is_none())
        .map(|(idx, (req, text))| (idx, req, text.as_str()))
        .collect();

    if !pending.is_empty() {
        let engine_reqs: Vec<TranslationRequest> = pending
            .iter()
            .map(|(_, req, text)| TranslationRequest {
                text: (*text).to_string(),
                source_lang: req.source_lang.clone(),
                target_lang: req.target_lang.clone(),
            })
            .collect();

        let engine_results = engine.translate_batch_tolerant(&engine_reqs).await;
        let mut cache_entries = Vec::new();
        for ((idx, req, text), res) in pending.iter().zip(engine_results) {
            match res {
                Ok(resp) => {
                    if cache_enabled {
                        cache_entries.push((
                            (*text).to_owned(),
                            resp.text.clone(),
                            req.source_lang.clone(),
                            req.target_lang.clone(),
                            resp.engine.clone(),
                        ));
                    }
                    results[*idx] = Some(Ok(resp));
                }
                Err(e) => results[*idx] = Some(Err(e)),
            }
        }

        if cache_enabled && !cache_entries.is_empty() {
            if let Some(write) = cache_writer {
                write(cache_entries).await;
            } else {
                if let Err(err) = cache.set_batch(cache_entries.iter().map(
                    |(text, translation, source, target, engine)| {
                        (
                            text.as_str(),
                            translation.as_str(),
                            source.as_str(),
                            target.as_str(),
                            engine.as_str(),
                        )
                    },
                )) {
                    eprintln!("[transly] 批量缓存写入失败（本次译文未落盘）: {err}");
                }
            }
        }
    }

    let final_results = results
        .into_iter()
        .enumerate()
        .map(|(idx, r)| {
            let Some(r) = r else {
                return Err(crate::Error::Internal(format!(
                    "第 {idx} 项既未命中缓存也未送引擎（逻辑漏洞）"
                )));
            };
            match r {
                Ok(mut resp) => {
                    if !glossary.is_empty() {
                        resp.text = glossary.apply_to_translation(&resp.text);
                    }
                    Ok(resp)
                }
                Err(e) => Err(e),
            }
        })
        .collect();

    BatchPipelineOutcome {
        results: final_results,
        cache_hits,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{TranslationRequest, TranslationResponse};
    use async_trait::async_trait;
    use std::sync::{Arc, Mutex};

    struct FakeEngine {
        id: String,
        received: Arc<Mutex<Vec<String>>>,
        fail_with: Option<String>,
    }

    #[async_trait]
    impl TranslateEngine for FakeEngine {
        fn id(&self) -> &str {
            &self.id
        }
        fn name(&self) -> &str {
            "Fake"
        }
        async fn translate(&self, req: &TranslationRequest) -> Result<TranslationResponse> {
            self.received.lock().unwrap().push(req.text.clone());
            if let Some(msg) = &self.fail_with {
                return Err(crate::Error::Engine {
                    engine: self.id.clone(),
                    message: msg.clone(),
                });
            }
            Ok(TranslationResponse {
                text: format!("[{}]", req.text),
                detected_source_lang: Some("auto".to_string()),
                engine: self.id.clone(),
            })
        }
        async fn translate_batch(
            &self,
            reqs: &[TranslationRequest],
        ) -> Result<Vec<TranslationResponse>> {
            let mut out = Vec::with_capacity(reqs.len());
            for r in reqs {
                out.push(self.translate(r).await?);
            }
            Ok(out)
        }
    }

    fn deps<'a>(
        engine: &'a dyn TranslateEngine,
        cache: &'a TranslationCache,
        glossary: &'a Glossary,
        cache_enabled: bool,
    ) -> BatchPipelineDeps<'a> {
        BatchPipelineDeps {
            engine,
            cache,
            glossary,
            cache_enabled,
            cache_writer: None,
        }
    }

    fn req(text: &str) -> TranslationRequest {
        TranslationRequest {
            text: text.to_string(),
            source_lang: "auto".to_string(),
            target_lang: "zh-CN".to_string(),
        }
    }

    #[tokio::test]
    async fn test_translates_and_returns_engine_text() {
        let cache = TranslationCache::in_memory().unwrap();
        let glossary = Glossary::default();
        let received = Arc::new(Mutex::new(Vec::new()));
        let engine = FakeEngine {
            id: "fake".into(),
            received: Arc::clone(&received),
            fail_with: None,
        };

        let out = translate_batch_with_cache(
            deps(&engine, &cache, &glossary, true),
            &[req("hello"), req("world")],
        )
        .await;

        assert_eq!(out.cache_hits, 0);
        assert_eq!(out.results.len(), 2);
        assert_eq!(out.results[0].as_ref().unwrap().text, "[hello]");
        assert_eq!(out.results[1].as_ref().unwrap().text, "[world]");
    }

    #[tokio::test]
    async fn test_cache_hit_avoids_engine_call() {
        let cache = TranslationCache::in_memory().unwrap();
        let glossary = Glossary::default();
        let received = Arc::new(Mutex::new(Vec::new()));
        let engine = FakeEngine {
            id: "fake".into(),
            received: Arc::clone(&received),
            fail_with: None,
        };

        let _ = translate_batch_with_cache(deps(&engine, &cache, &glossary, true), &[req("hello")])
            .await;
        assert_eq!(received.lock().unwrap().len(), 1);

        let out =
            translate_batch_with_cache(deps(&engine, &cache, &glossary, true), &[req("hello")])
                .await;
        assert_eq!(out.cache_hits, 1, "第二次应命中缓存");
        assert_eq!(received.lock().unwrap().len(), 1, "缓存命中仍调用了引擎");
        assert_eq!(out.results[0].as_ref().unwrap().text, "[hello]");
    }

    #[tokio::test]
    async fn test_cache_disabled_bypasses_cache() {
        let cache = TranslationCache::in_memory().unwrap();
        let glossary = Glossary::default();
        let received = Arc::new(Mutex::new(Vec::new()));
        let engine = FakeEngine {
            id: "fake".into(),
            received: Arc::clone(&received),
            fail_with: None,
        };

        let _ =
            translate_batch_with_cache(deps(&engine, &cache, &glossary, false), &[req("hello")])
                .await;
        let out =
            translate_batch_with_cache(deps(&engine, &cache, &glossary, false), &[req("hello")])
                .await;

        assert_eq!(out.cache_hits, 0);
        assert_eq!(
            received.lock().unwrap().len(),
            2,
            "关闭缓存后应每次都请求引擎"
        );
    }

    #[tokio::test]
    async fn test_cache_is_engine_scoped() {
        let cache = TranslationCache::in_memory().unwrap();
        let glossary = Glossary::default();
        let got_calls = Arc::new(Mutex::new(Vec::new()));
        let engine_a = FakeEngine {
            id: "engine_a".into(),
            received: Arc::clone(&got_calls),
            fail_with: None,
        };
        let _ =
            translate_batch_with_cache(deps(&engine_a, &cache, &glossary, true), &[req("hello")])
                .await;

        let engine_b = FakeEngine {
            id: "engine_b".into(),
            received: Arc::new(Mutex::new(Vec::new())),
            fail_with: None,
        };
        let out =
            translate_batch_with_cache(deps(&engine_b, &cache, &glossary, true), &[req("hello")])
                .await;
        assert_eq!(out.cache_hits, 0, "跨引擎命中了缓存");
        assert_eq!(out.results[0].as_ref().unwrap().engine, "engine_b");
    }

    #[tokio::test]
    async fn test_partial_failure_does_not_abort_batch() {
        let cache = TranslationCache::in_memory().unwrap();
        let glossary = Glossary::default();

        struct PartialFail;
        #[async_trait]
        impl TranslateEngine for PartialFail {
            fn id(&self) -> &str {
                "partial"
            }
            fn name(&self) -> &str {
                "Partial"
            }
            async fn translate(&self, req: &TranslationRequest) -> Result<TranslationResponse> {
                if req.text.contains("boom") {
                    return Err(crate::Error::Engine {
                        engine: "partial".into(),
                        message: "模拟失败".into(),
                    });
                }
                Ok(TranslationResponse {
                    text: format!("[{}]", req.text),
                    detected_source_lang: None,
                    engine: "partial".into(),
                })
            }
        }

        let out = translate_batch_with_cache(
            deps(&PartialFail, &cache, &glossary, true),
            &[req("good1"), req("boom"), req("good2")],
        )
        .await;

        assert_eq!(out.results.len(), 3, "结果必须等长");
        assert!(out.results[0].is_ok(), "失败项之前的不应受影响");
        assert!(out.results[1].is_err(), "失败项应为 Err");
        assert!(out.results[2].is_ok(), "失败项之后的不应被中断");
        assert_eq!(out.results[2].as_ref().unwrap().text, "[good2]");
    }

    #[tokio::test]
    async fn test_glossary_reverse_entry_does_not_rewrite_translation() {
        let cache = TranslationCache::in_memory().unwrap();
        let mut glossary = Glossary::default();
        glossary.insert("apple".to_string(), "苹果".to_string());
        glossary.insert("苹果".to_string(), "Apple".to_string());

        struct EchoEngine;
        #[async_trait]
        impl TranslateEngine for EchoEngine {
            fn id(&self) -> &str {
                "echo"
            }
            fn name(&self) -> &str {
                "Echo"
            }
            async fn translate(&self, req: &TranslationRequest) -> Result<TranslationResponse> {
                let out = if req.text.contains("apple") {
                    req.text.replace("apple", "苹果")
                } else {
                    req.text.clone()
                };
                Ok(TranslationResponse {
                    text: out,
                    detected_source_lang: None,
                    engine: "echo".into(),
                })
            }
        }

        let out = translate_batch_with_cache(
            deps(&EchoEngine, &cache, &glossary, true),
            &[req("I like apple")],
        )
        .await;

        let text = out.results[0].as_ref().unwrap().text.clone();
        assert!(
            !text.contains("Apple"),
            "译文被反向词条改写为 {text:?}（应保留『苹果』）"
        );
        assert!(text.contains("苹果"), "实际：{text:?}");
    }

    #[tokio::test]
    async fn test_cached_text_is_pre_translation_glossary() {
        let cache = TranslationCache::in_memory().unwrap();
        let mut glossary = Glossary::default();
        glossary.insert("cat".to_string(), "猫".to_string());
        glossary.insert("dog".to_string(), "狗".to_string());

        struct FixedEngine;
        #[async_trait]
        impl TranslateEngine for FixedEngine {
            fn id(&self) -> &str {
                "fixed"
            }
            fn name(&self) -> &str {
                "Fixed"
            }
            async fn translate(&self, _req: &TranslationRequest) -> Result<TranslationResponse> {
                Ok(TranslationResponse {
                    text: "the dog".to_string(),
                    detected_source_lang: None,
                    engine: "fixed".into(),
                })
            }
        }

        let out =
            translate_batch_with_cache(deps(&FixedEngine, &cache, &glossary, true), &[req("cat")])
                .await;

        assert_eq!(
            out.results[0].as_ref().unwrap().text,
            "the 狗",
            "译文端替换未生效，本测试失去意义"
        );

        let key = TranslationCache::generate_key("猫", "auto", "zh-CN", "fixed");
        let stored = cache.get_by_keys(&[key]).unwrap();
        let stored = stored.values().next().expect("缓存未写入");
        assert_eq!(
            stored, "the dog",
            "缓存存了被译文端替换过的文本：{stored:?}"
        );
    }

    #[tokio::test]
    async fn test_oversized_item_fails_without_engine_call() {
        let cache = TranslationCache::in_memory().unwrap();
        let glossary = Glossary::default();
        let received = Arc::new(Mutex::new(Vec::new()));
        let engine = FakeEngine {
            id: "fake".into(),
            received: Arc::clone(&received),
            fail_with: None,
        };

        let out = translate_batch_with_cache(
            deps(&engine, &cache, &glossary, true),
            &[req(&"字".repeat(MAX_ITEM_CHARS + 1))],
        )
        .await;

        assert!(out.results[0].is_err());
        assert!(received.lock().unwrap().is_empty(), "超长项不应送引擎");
    }

    #[tokio::test]
    async fn test_empty_requests() {
        let cache = TranslationCache::in_memory().unwrap();
        let glossary = Glossary::default();
        let engine = FakeEngine {
            id: "fake".into(),
            received: Arc::new(Mutex::new(Vec::new())),
            fail_with: None,
        };
        let out = translate_batch_with_cache(deps(&engine, &cache, &glossary, true), &[]).await;
        assert!(out.results.is_empty());
        assert_eq!(out.cache_hits, 0);
    }

    #[tokio::test]
    async fn test_results_preserve_order() {
        let cache = TranslationCache::in_memory().unwrap();
        let glossary = Glossary::default();
        let engine = FakeEngine {
            id: "fake".into(),
            received: Arc::new(Mutex::new(Vec::new())),
            fail_with: None,
        };
        let reqs: Vec<TranslationRequest> = (0..5).map(|i| req(&format!("item{i}"))).collect();
        let out = translate_batch_with_cache(deps(&engine, &cache, &glossary, true), &reqs).await;
        assert_eq!(out.results.len(), 5);
        for (i, r) in out.results.iter().enumerate() {
            assert_eq!(r.as_ref().unwrap().text, format!("[item{i}]"));
        }
    }
}
