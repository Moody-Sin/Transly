pub mod html;
pub mod json;
pub mod md;
pub mod srt;
pub mod txt;

pub use html::parse_html;
pub use json::parse_json;
pub use md::parse_md;
pub use srt::parse_srt;
pub use txt::parse_txt;

pub type DocumentReconstructor = Box<dyn FnOnce(Vec<String>) -> String + Send + Sync>;
pub type ParsedDocument = (Vec<String>, DocumentReconstructor);

use crate::engine::{plan_batch_ranges, translate_batch_with_cache, BatchPipelineDeps};
use crate::{Result, TranslationRequest};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum DocumentFormat {
    Txt,
    Md,
    Srt,
    Json,
    Html,
}

impl std::str::FromStr for DocumentFormat {
    type Err = crate::Error;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        match s.trim().to_lowercase().as_str() {
            "txt" | "text" => Ok(Self::Txt),
            "md" | "markdown" => Ok(Self::Md),
            "srt" => Ok(Self::Srt),
            "json" => Ok(Self::Json),
            "html" | "htm" => Ok(Self::Html),
            other => Err(crate::Error::Input(format!("不支持的文档格式: {other}"))),
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct DocumentTranslateOutcome {
    pub translated_content: String,
    pub total_chunks: u32,
    pub translated_chunks: u32,
    pub cache_hits: u32,
    pub engine: String,
}

pub type DocumentProgressCallback<'a> = Box<dyn FnMut(u32, u32, u32) + Send + 'a>;

pub async fn translate_document_content(
    deps: BatchPipelineDeps<'_>,
    content: &str,
    format: DocumentFormat,
    source_lang: &str,
    target_lang: &str,
) -> Result<DocumentTranslateOutcome> {
    translate_document_content_with_progress(
        deps,
        content,
        format,
        source_lang,
        target_lang,
        None,
        None,
    )
    .await
}

pub async fn translate_document_content_with_progress<'a>(
    deps: BatchPipelineDeps<'_>,
    content: &str,
    format: DocumentFormat,
    source_lang: &str,
    target_lang: &str,
    mut on_progress: Option<DocumentProgressCallback<'a>>,
    mut cancel_rx: Option<&mut tokio::sync::oneshot::Receiver<()>>,
) -> Result<DocumentTranslateOutcome> {
    if content.is_empty() {
        return Ok(DocumentTranslateOutcome {
            translated_content: String::new(),
            total_chunks: 0,
            translated_chunks: 0,
            cache_hits: 0,
            engine: deps.engine.id().to_string(),
        });
    }

    let (chunks, reconstructor) = match format {
        DocumentFormat::Txt => parse_txt(content),
        DocumentFormat::Md => parse_md(content),
        DocumentFormat::Srt => parse_srt(content),
        DocumentFormat::Json => parse_json(content),
        DocumentFormat::Html => parse_html(content),
    };

    if chunks.is_empty() {
        return Ok(DocumentTranslateOutcome {
            translated_content: reconstructor(Vec::new()),
            total_chunks: 0,
            translated_chunks: 0,
            cache_hits: 0,
            engine: deps.engine.id().to_string(),
        });
    }

    let mut translatable_indices = Vec::new();
    let mut reqs = Vec::new();

    for (idx, chunk) in chunks.iter().enumerate() {
        let skip_placeholder =
            format == DocumentFormat::Md && crate::preserve::is_placeholder_only(chunk);
        if !chunk.trim().is_empty() && !skip_placeholder {
            translatable_indices.push(idx);
            reqs.push(TranslationRequest {
                text: chunk.clone(),
                source_lang: source_lang.to_string(),
                target_lang: target_lang.to_string(),
            });
        }
    }

    // 分母口径为「实际送翻译的块数」：独立代码块/公式占位块、空字符串叶子等不送翻译的块不计入，
    // 否则完成度百分比与「已翻译 N / M 块」在全部成功时仍达不到 100%。
    let total_chunks = reqs.len() as u32;
    if reqs.is_empty() {
        return Ok(DocumentTranslateOutcome {
            translated_content: reconstructor(chunks),
            total_chunks: 0,
            translated_chunks: 0,
            cache_hits: 0,
            engine: deps.engine.id().to_string(),
        });
    }

    let ranges = plan_batch_ranges(reqs.iter().map(|r| r.text.as_str()));
    let mut translated_results = Vec::with_capacity(reqs.len());
    let mut total_cache_hits = 0u32;
    let mut successful_chunks = 0u32;
    let mut first_error = None;

    for (start, end) in ranges {
        if let Some(ref mut rx) = cancel_rx {
            match rx.try_recv() {
                Ok(()) => {
                    return Err(crate::Error::Internal(
                        "文档翻译任务已被主动取消".to_string(),
                    ));
                }
                Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {}
                Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {}
            }
        }

        let batch_reqs = &reqs[start..end];
        let sub_deps = BatchPipelineDeps {
            engine: deps.engine,
            cache: deps.cache,
            glossary: deps.glossary,
            cache_enabled: deps.cache_enabled,
            cache_writer: deps.cache_writer,
        };

        let outcome = translate_batch_with_cache(sub_deps, batch_reqs).await;
        total_cache_hits += outcome.cache_hits as u32;

        for (i, res) in outcome.results.into_iter().enumerate() {
            match res {
                Ok(resp) => {
                    successful_chunks += 1;
                    translated_results.push(resp.text);
                }
                Err(error) => {
                    first_error.get_or_insert(error);
                    translated_results.push(batch_reqs[i].text.clone());
                }
            }
        }

        if let Some(ref mut cb) = on_progress {
            cb(successful_chunks, total_chunks, total_cache_hits);
        }
    }

    if successful_chunks == 0 {
        if let Some(error) = first_error {
            return Err(error);
        }
    }

    let mut final_chunks = chunks;
    for (trans_idx, &orig_idx) in translatable_indices.iter().enumerate() {
        if let Some(translated_text) = translated_results.get(trans_idx) {
            final_chunks[orig_idx] = translated_text.clone();
        }
    }

    let translated_content = reconstructor(final_chunks);

    Ok(DocumentTranslateOutcome {
        translated_content,
        total_chunks,
        translated_chunks: successful_chunks,
        cache_hits: total_cache_hits,
        engine: deps.engine.id().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn returns_error_when_every_chunk_fails() {
        let cache = TranslationCache::in_memory().unwrap();
        let glossary = Glossary::new();
        let content = serde_json::json!({ "text": "字".repeat(crate::MAX_ITEM_CHARS + 1) });
        let result = translate_document_content(
            BatchPipelineDeps {
                engine: &MockEchoEngine,
                cache: &cache,
                glossary: &glossary,
                cache_enabled: false,
                cache_writer: None,
            },
            &content.to_string(),
            DocumentFormat::Json,
            "en",
            "zh-CN",
        )
        .await;
        assert!(matches!(result, Err(crate::Error::Input(_))));
    }
    use crate::engine::TranslateEngine;
    use crate::{Glossary, TranslationCache, TranslationResponse};
    use async_trait::async_trait;

    struct MockEchoEngine;

    #[async_trait]
    impl TranslateEngine for MockEchoEngine {
        fn id(&self) -> &str {
            "mock"
        }

        fn name(&self) -> &str {
            "Mock"
        }

        async fn translate(&self, req: &TranslationRequest) -> Result<TranslationResponse> {
            Ok(TranslationResponse {
                text: format!("[translated: {}]", req.text),
                detected_source_lang: None,
                engine: "mock".to_string(),
            })
        }
    }

    #[tokio::test]
    async fn test_translate_document_txt() {
        let cache = TranslationCache::in_memory().unwrap();
        let glossary = Glossary::new();
        let engine = MockEchoEngine;

        let deps = BatchPipelineDeps {
            engine: &engine,
            cache: &cache,
            glossary: &glossary,
            cache_enabled: true,
            cache_writer: None,
        };

        let content = "Hello world.\n\nSecond line.";
        let outcome = translate_document_content(deps, content, DocumentFormat::Txt, "en", "zh-CN")
            .await
            .unwrap();

        assert_eq!(outcome.total_chunks, 2);
        assert_eq!(outcome.translated_chunks, 2);
        assert_eq!(
            outcome.translated_content,
            "[translated: Hello world.]\n\n[translated: Second line.]"
        );
    }

    #[tokio::test]
    async fn test_translate_document_srt() {
        let cache = TranslationCache::in_memory().unwrap();
        let glossary = Glossary::new();
        let engine = MockEchoEngine;

        let deps = BatchPipelineDeps {
            engine: &engine,
            cache: &cache,
            glossary: &glossary,
            cache_enabled: true,
            cache_writer: None,
        };

        let content = "\
1
00:00:01,000 --> 00:00:04,000
First subtitle line.

2
00:00:05,000 --> 00:00:08,000
Second subtitle line.
";
        let outcome = translate_document_content(deps, content, DocumentFormat::Srt, "en", "zh-CN")
            .await
            .unwrap();

        assert_eq!(outcome.total_chunks, 2);
        assert_eq!(outcome.translated_chunks, 2);
        assert!(outcome
            .translated_content
            .contains("00:00:01,000 --> 00:00:04,000\n[translated: First subtitle line.]"));
        assert!(outcome
            .translated_content
            .contains("00:00:05,000 --> 00:00:08,000\n[translated: Second subtitle line.]"));
    }

    #[tokio::test]
    async fn test_translate_document_with_progress_callback() {
        let cache = TranslationCache::in_memory().unwrap();
        let glossary = Glossary::new();
        let engine = MockEchoEngine;

        let deps = BatchPipelineDeps {
            engine: &engine,
            cache: &cache,
            glossary: &glossary,
            cache_enabled: true,
            cache_writer: None,
        };

        let mut progress_snapshots = Vec::new();
        let on_progress: DocumentProgressCallback = Box::new(|done, total, hits| {
            progress_snapshots.push((done, total, hits));
        });

        let content = "Line 1\n\nLine 2";
        let outcome = translate_document_content_with_progress(
            deps,
            content,
            DocumentFormat::Txt,
            "en",
            "zh-CN",
            Some(on_progress),
            None,
        )
        .await
        .unwrap();

        assert_eq!(outcome.translated_chunks, 2);
        assert!(!progress_snapshots.is_empty());
        let (last_done, last_total, _) = *progress_snapshots.last().unwrap();
        assert_eq!(last_done, 2);
        assert_eq!(last_total, 2);
    }

    #[tokio::test]
    async fn test_markdown_code_fence_not_counted_in_total_chunks() {
        let cache = TranslationCache::in_memory().unwrap();
        let glossary = Glossary::new();
        let engine = MockEchoEngine;

        let deps = BatchPipelineDeps {
            engine: &engine,
            cache: &cache,
            glossary: &glossary,
            cache_enabled: true,
            cache_writer: None,
        };

        let content = "Paragraph one.\n\n```rust\nfn main() {}\n```\n\nParagraph two.";
        let outcome = translate_document_content(deps, content, DocumentFormat::Md, "en", "zh-CN")
            .await
            .unwrap();

        assert_eq!(
            outcome.total_chunks, 2,
            "独立代码块不送翻译，不得计入完成度分母"
        );
        assert_eq!(outcome.translated_chunks, 2);
        assert_eq!(
            outcome.translated_chunks, outcome.total_chunks,
            "全部可翻译块成功后完成度必须是 100%"
        );
        assert!(
            outcome
                .translated_content
                .contains("```rust\nfn main() {}\n```"),
            "代码块必须原样保留，实际: {}",
            outcome.translated_content
        );
    }

    #[tokio::test]
    async fn test_json_empty_string_not_counted_in_total_chunks() {
        let cache = TranslationCache::in_memory().unwrap();
        let glossary = Glossary::new();
        let engine = MockEchoEngine;

        let deps = BatchPipelineDeps {
            engine: &engine,
            cache: &cache,
            glossary: &glossary,
            cache_enabled: true,
            cache_writer: None,
        };

        let content = r#"{"title":"Welcome","subtitle":"","note":"Second"}"#;
        let outcome =
            translate_document_content(deps, content, DocumentFormat::Json, "en", "zh-CN")
                .await
                .unwrap();

        assert_eq!(
            outcome.total_chunks, 2,
            "空字符串叶子不送翻译，不得计入完成度分母"
        );
        assert_eq!(outcome.translated_chunks, 2);
        assert_eq!(outcome.translated_chunks, outcome.total_chunks);
    }

    #[tokio::test]
    async fn test_document_without_translatable_chunks_reports_zero() {
        let cache = TranslationCache::in_memory().unwrap();
        let glossary = Glossary::new();
        let engine = MockEchoEngine;

        let deps = BatchPipelineDeps {
            engine: &engine,
            cache: &cache,
            glossary: &glossary,
            cache_enabled: true,
            cache_writer: None,
        };

        let content = "```rust\nfn main() {}\n```";
        let outcome = translate_document_content(deps, content, DocumentFormat::Md, "en", "zh-CN")
            .await
            .unwrap();

        assert_eq!(outcome.total_chunks, 0);
        assert_eq!(outcome.translated_chunks, 0);
    }

    #[tokio::test]
    async fn test_translate_document_with_cancel_signal() {
        let cache = TranslationCache::in_memory().unwrap();
        let glossary = Glossary::new();
        let engine = MockEchoEngine;

        let deps = BatchPipelineDeps {
            engine: &engine,
            cache: &cache,
            glossary: &glossary,
            cache_enabled: true,
            cache_writer: None,
        };

        let (cancel_tx, mut cancel_rx) = tokio::sync::oneshot::channel::<()>();
        let _ = cancel_tx.send(());

        let content = "Line 1\n\nLine 2";
        let err = translate_document_content_with_progress(
            deps,
            content,
            DocumentFormat::Txt,
            "en",
            "zh-CN",
            None,
            Some(&mut cancel_rx),
        )
        .await
        .unwrap_err();

        assert!(err.to_string().contains("主动取消"));
    }
}
