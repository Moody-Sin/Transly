use super::*;

#[derive(serde::Serialize, serde::Deserialize, specta::Type)]
pub struct TranslateOutcomeDto {
    pub text: String,
    pub engine: String,
}

#[derive(serde::Serialize, serde::Deserialize, specta::Type)]
pub struct TranslateErrorDto {
    pub kind: ErrorKind,
    pub message: String,
    pub retryable: bool,
}

impl TranslateErrorDto {
    pub fn from_error(err: &Error) -> Self {
        let t = classify_error(err);
        Self {
            kind: t.kind,
            message: t.message,
            retryable: t.retryable,
        }
    }
}

struct PreparedTranslation {
    sl: String,
    active_engine: Arc<dyn transly_core::TranslateEngine>,
    cache_enabled: bool,
    start_gen: u64,
    preserved: transly_core::PreservedText,
    glossary_applied_source: String,
    effective_source: String,
}

fn apply_glossary_preserving_code(glossary: &Glossary, text: &str) -> String {
    glossary.apply_to_translation_preserving_code(text)
}

async fn prepare_translation_context(
    text: &str,
    source_lang: Option<String>,
    target_lang: &str,
    engine_name: Option<&str>,
    pool: &EnginePool,
    glossary: &RwLock<Glossary>,
    cache_controller: &crate::cache_controller::CacheController,
) -> Result<PreparedTranslation, TranslateErrorDto> {
    let sl = source_lang.unwrap_or_else(|| "auto".to_string());

    transly_core::validate_translation_input(text, &sl, target_lang)
        .map_err(|e| TranslateErrorDto::from_error(&e))?;

    if let Some(eng) = engine_name {
        if !transly_core::validate_engine_id(eng) {
            return Err(TranslateErrorDto::from_error(&Error::Input(format!(
                "不支持或未知的翻译引擎: {eng}"
            ))));
        }
    }

    let active_engine = if let Some(name) = engine_name {
        pool.get_engine(name).await
    } else {
        pool.default_engine()
    };

    let (cache_enabled, start_gen) = cache_controller.snapshot();

    let preserved = transly_core::stash_code_blocks(text);
    let glossary_applied_source = {
        let g = glossary.read().await;
        if g.is_empty() {
            preserved.text.clone()
        } else {
            g.apply(&preserved.text)
        }
    };
    let effective_source =
        transly_core::restore_code_blocks(&glossary_applied_source, &preserved.stash);

    Ok(PreparedTranslation {
        sl,
        active_engine,
        cache_enabled,
        start_gen,
        preserved,
        glossary_applied_source,
        effective_source,
    })
}

async fn lookup_cached_outcome(
    cache: &Arc<TranslationCache>,
    glossary: &RwLock<Glossary>,
    prep: &PreparedTranslation,
    target_lang: &str,
) -> Option<TranslateOutcomeDto> {
    if !prep.cache_enabled {
        return None;
    }
    let cache_ref = Arc::clone(cache);
    let engine_clone = Arc::clone(&prep.active_engine);
    let t = prep.effective_source.clone();
    let s = prep.sl.clone();
    let tl = target_lang.to_string();
    let cached_res = tokio::task::spawn_blocking(move || {
        transly_core::lookup_cache_with_fallback(&cache_ref, engine_clone.as_ref(), &t, &s, &tl)
    })
    .await
    .unwrap_or(None);

    let (cached_text, used_engine) = cached_res?;
    let g = glossary.read().await;
    Some(TranslateOutcomeDto {
        text: apply_glossary_preserving_code(&g, &cached_text),
        engine: used_engine,
    })
}

async fn finalize_translation_outcome(
    cache: &Arc<TranslationCache>,
    cache_controller: &Arc<crate::cache_controller::CacheController>,
    glossary: &RwLock<Glossary>,
    prep: &PreparedTranslation,
    target_lang: &str,
    res: transly_core::TranslationResponse,
) -> TranslateOutcomeDto {
    let restored = transly_core::restore_code_blocks(&res.text, &prep.preserved.stash);
    let cache_target_engine = res.engine.clone();
    let cache_arc = Arc::clone(cache);
    let controller = Arc::clone(cache_controller);
    let effective_source = prep.effective_source.clone();
    let sl = prep.sl.clone();
    let tl = target_lang.to_string();
    crate::cache_controller::write_cache_offloaded(controller, prep.start_gen, move || {
        cache_arc.set(&effective_source, &restored, &sl, &tl, &cache_target_engine)
    })
    .await;

    let g = glossary.read().await;
    let applied_body = if g.is_empty() {
        res.text
    } else {
        g.apply_to_translation(&res.text)
    };
    TranslateOutcomeDto {
        text: transly_core::restore_code_blocks(&applied_body, &prep.preserved.stash),
        engine: res.engine,
    }
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
#[specta::specta]
pub async fn translate(
    text: String,
    source_lang: Option<String>,
    target_lang: String,
    engine_name: Option<String>,
    cache: tauri::State<'_, Arc<TranslationCache>>,
    pool: tauri::State<'_, Arc<EnginePool>>,
    glossary: tauri::State<'_, Arc<RwLock<Glossary>>>,
    cache_controller: tauri::State<'_, Arc<crate::cache_controller::CacheController>>,
) -> Result<TranslateOutcomeDto, TranslateErrorDto> {
    let prep = prepare_translation_context(
        &text,
        source_lang,
        &target_lang,
        engine_name.as_deref(),
        pool.inner(),
        glossary.inner(),
        cache_controller.inner(),
    )
    .await?;

    if let Some(hit) =
        lookup_cached_outcome(cache.inner(), glossary.inner(), &prep, &target_lang).await
    {
        return Ok(hit);
    }

    let req = TranslationRequest {
        text: prep.glossary_applied_source.clone(),
        source_lang: prep.sl.clone(),
        target_lang: target_lang.clone(),
    };

    match prep.active_engine.translate(&req).await {
        Ok(res) => Ok(finalize_translation_outcome(
            cache.inner(),
            cache_controller.inner(),
            glossary.inner(),
            &prep,
            &target_lang,
            res,
        )
        .await),
        Err(e) => Err(TranslateErrorDto::from_error(&e)),
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct StreamChunkPayload {
    pub task_id: u32,
    pub chunk: String,
}

#[derive(Clone)]
pub struct TranslationDependencies {
    pub cache: Arc<TranslationCache>,
    pub pool: Arc<EnginePool>,
    pub glossary: Arc<RwLock<Glossary>>,
    pub cache_controller: Arc<crate::cache_controller::CacheController>,
    pub stream_registry: Arc<StreamTaskRegistry>,
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
#[specta::specta]
pub async fn translate_stream(
    task_id: u32,
    text: String,
    source_lang: Option<String>,
    target_lang: String,
    engine_name: Option<String>,
    window: tauri::Window,
    deps: tauri::State<'_, Arc<TranslationDependencies>>,
) -> Result<TranslateOutcomeDto, TranslateErrorDto> {
    use tauri::Emitter;

    let prep = prepare_translation_context(
        &text,
        source_lang,
        &target_lang,
        engine_name.as_deref(),
        &deps.pool,
        &deps.glossary,
        &deps.cache_controller,
    )
    .await?;

    // 命中缓存时直接由 IPC 返回，不发送流式事件，避免前端事件与 IPC resolve 竞态重复拼接
    if let Some(hit) = lookup_cached_outcome(&deps.cache, &deps.glossary, &prep, &target_lang).await
    {
        return Ok(hit);
    }

    let req = TranslationRequest {
        text: prep.glossary_applied_source.clone(),
        source_lang: prep.sl.clone(),
        target_lang: target_lang.clone(),
    };

    let win_clone = window.clone();
    let on_chunk: transly_core::engine::StreamCallback = Box::new(move |chunk_str| {
        let _ = win_clone.emit(
            "translate-stream-chunk",
            StreamChunkPayload {
                task_id,
                chunk: chunk_str.to_string(),
            },
        );
    });

    // 键需包含窗口标签：task_id 为各前端窗口独立递增的局部计数
    let registry_key = ("translation", window.label().to_string(), task_id);
    let (cancel_rx, _guard) = deps.stream_registry.register(registry_key);

    let stream_fut = prep.active_engine.translate_stream(&req, on_chunk);

    let cancel_signal = async move {
        match cancel_rx.await {
            Ok(()) => {}
            Err(_) => std::future::pending::<()>().await,
        }
    };

    let res = tokio::select! {
        outcome = stream_fut => outcome,
        _ = cancel_signal => {
            return Err(TranslateErrorDto::from_error(&Error::Internal(
                "流式任务已被前端主动取消".into(),
            )));
        }
    };

    match res {
        Ok(res) => Ok(finalize_translation_outcome(
            &deps.cache,
            &deps.cache_controller,
            &deps.glossary,
            &prep,
            &target_lang,
            res,
        )
        .await),
        Err(e) => Err(TranslateErrorDto::from_error(&e)),
    }
}

type StreamTaskKey = (&'static str, String, u32);
type StreamTaskSender = tokio::sync::oneshot::Sender<()>;

#[derive(Clone, Default)]
pub struct StreamTaskRegistry(
    pub Arc<std::sync::Mutex<std::collections::HashMap<StreamTaskKey, StreamTaskSender>>>,
);

pub struct StreamTaskGuard {
    registry: StreamTaskRegistry,
    key: StreamTaskKey,
}

impl Drop for StreamTaskGuard {
    fn drop(&mut self) {
        let mut map = self.registry.0.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(&self.key);
    }
}

impl StreamTaskRegistry {
    pub fn register(
        &self,
        key: StreamTaskKey,
    ) -> (tokio::sync::oneshot::Receiver<()>, StreamTaskGuard) {
        let (tx, rx) = tokio::sync::oneshot::channel();
        {
            let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
            map.insert(key.clone(), tx);
        }
        (
            rx,
            StreamTaskGuard {
                registry: self.clone(),
                key,
            },
        )
    }

    pub fn cancel(&self, key: &StreamTaskKey) {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tx) = map.remove(key) {
            let _ = tx.send(());
        }
    }
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_stream_task(
    task_id: u32,
    window: tauri::Window,
    registry: tauri::State<'_, Arc<StreamTaskRegistry>>,
) -> Result<(), String> {
    registry.cancel(&("translation", window.label().to_string(), task_id));
    Ok(())
}

#[derive(serde::Serialize, serde::Deserialize, specta::Type)]
pub struct EngineCapabilitiesDto {
    pub id: String,
    pub name: String,
    pub max_batch_size: u32,
    pub supports_batch: bool,
    pub requires_api_key: bool,
    pub supports_streaming: bool,
}

#[tauri::command]
#[specta::specta]
pub async fn get_engine_capabilities(
    engine: String,
    pool: tauri::State<'_, Arc<EnginePool>>,
) -> Result<EngineCapabilitiesDto, String> {
    if !transly_core::validate_engine_id(&engine) {
        return Err(format!("不支持或未知的翻译引擎: {engine}"));
    }
    let eng = pool.get_engine(&engine).await;
    let caps = eng.capabilities();
    Ok(EngineCapabilitiesDto {
        id: caps.id,
        name: caps.name,
        max_batch_size: caps.max_batch_size as u32,
        supports_batch: caps.supports_batch,
        requires_api_key: caps.requires_api_key,
        supports_streaming: caps.supports_streaming,
    })
}

#[cfg(test)]
mod tests {
    use super::apply_glossary_preserving_code;
    use transly_core::Glossary;

    #[test]
    fn test_apply_glossary_preserving_code_skips_inline_and_fenced_code() {
        let mut glossary = Glossary::new();
        glossary.insert_with_options("api", "接口", false);

        let text = "Call api via `api.fetch()`:\n```ts\nconst api = 1;\n```";
        let out = apply_glossary_preserving_code(&glossary, text);

        assert!(out.starts_with("Call 接口 via `api.fetch()`:"));
        assert!(out.contains("const api = 1;"));
    }
}
