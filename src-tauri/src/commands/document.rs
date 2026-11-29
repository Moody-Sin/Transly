use std::sync::Arc;
use tauri::Emitter;
use transly_core::document::{
    translate_document_content_with_progress, DocumentFormat, DocumentProgressCallback,
};
use transly_core::engine::BatchPipelineDeps;
use transly_core::Error;

use super::{StreamTaskRegistry, TranslateErrorDto, TranslationDependencies};

pub const MAX_DOCUMENT_CONTENT_CHARS: usize = 1_000_000;

#[derive(serde::Serialize, serde::Deserialize, specta::Type)]
pub struct DocumentTranslateOutcomeDto {
    pub translated_content: String,
    pub total_chunks: u32,
    pub translated_chunks: u32,
    pub cache_hits: u32,
    pub engine: String,
}

#[derive(Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct DocumentProgressPayload {
    pub task_id: u32,
    pub completed_chunks: u32,
    pub total_chunks: u32,
    pub cache_hits: u32,
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
#[specta::specta]
pub async fn translate_document(
    task_id: u32,
    content: String,
    format: DocumentFormat,
    source_lang: Option<String>,
    target_lang: String,
    engine_name: Option<String>,
    window: tauri::Window,
    deps: tauri::State<'_, Arc<TranslationDependencies>>,
) -> Result<DocumentTranslateOutcomeDto, TranslateErrorDto> {
    if content.chars().count() > MAX_DOCUMENT_CONTENT_CHARS {
        return Err(TranslateErrorDto::from_error(&Error::Input(
            "文档内容超过长度上限".to_string(),
        )));
    }
    let sl = source_lang.unwrap_or_else(|| "auto".to_string());

    transly_core::validate_language_pair(&sl, &target_lang)
        .map_err(|e| TranslateErrorDto::from_error(&e))?;

    if let Some(ref eng) = engine_name {
        if !transly_core::validate_engine_id(eng) {
            return Err(TranslateErrorDto::from_error(&Error::Input(format!(
                "不支持或未知的翻译引擎: {eng}"
            ))));
        }
    }

    let registry_key = ("document", window.label().to_string(), task_id);
    let (cancel_rx, _cleaner) = deps.stream_registry.register(registry_key);

    let win_clone = window.clone();
    let on_progress: DocumentProgressCallback = Box::new(move |done, total, hits| {
        let _ = win_clone.emit_to(
            win_clone.label(),
            "document-translate-progress",
            DocumentProgressPayload {
                task_id,
                completed_chunks: done,
                total_chunks: total,
                cache_hits: hits,
            },
        );
    });

    let cancel_signal = async move {
        match cancel_rx.await {
            Ok(()) => {}
            Err(_) => std::future::pending::<()>().await,
        }
    };

    let outcome = tokio::select! {
        biased;
        _ = cancel_signal => {
            return Err(TranslateErrorDto::from_error(&Error::Internal(
                "文档翻译任务已被主动取消".to_string(),
            )));
        }
        result = async {
    let engine = if let Some(ref name) = engine_name {
        deps.pool.get_engine(name).await
    } else {
        deps.pool.default_engine()
    };

    let glossary = deps.glossary.read().await.clone();
    let (cache_enabled, generation) = deps.cache_controller.snapshot();

    let cache_writer = crate::cache_controller::batch_cache_writer(
            deps.cache_controller.clone(), deps.cache.clone(), generation,
        );
    let pipeline_deps = BatchPipelineDeps {
        engine: engine.as_ref(),
        cache: deps.cache.as_ref(),
        glossary: &glossary,
        cache_enabled,
        cache_writer: Some(&cache_writer),
    };

            translate_document_content_with_progress(
                pipeline_deps, &content, format, &sl, &target_lang, Some(on_progress), None,
            ).await
        } => result.map_err(|e| TranslateErrorDto::from_error(&e))?,
    };

    Ok(DocumentTranslateOutcomeDto {
        translated_content: outcome.translated_content,
        total_chunks: outcome.total_chunks,
        translated_chunks: outcome.translated_chunks,
        cache_hits: outcome.cache_hits,
        engine: outcome.engine,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_document_task(
    task_id: u32,
    window: tauri::Window,
    registry: tauri::State<'_, Arc<StreamTaskRegistry>>,
) -> Result<(), String> {
    registry.cancel(&("document", window.label().to_string(), task_id));
    Ok(())
}
