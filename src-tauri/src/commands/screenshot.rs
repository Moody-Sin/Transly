use std::sync::Arc;

use tauri::AppHandle;
use transly_core::{NormRect, OcrBlockDto, OcrErrorDto, ScreenshotSessionDto};

use crate::commands::TranslationDependencies;

pub const DEFAULT_SCREENSHOT_SHORTCUT: &str = "Alt+Shift+S";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct ScreenshotCapabilityDto {
    pub supported: bool,
    pub reason: Option<String>,
    pub ocr_available: bool,
}

#[tauri::command]
#[specta::specta]
pub async fn get_screenshot_capability() -> ScreenshotCapabilityDto {
    tauri::async_runtime::spawn_blocking(detect_capability)
        .await
        .unwrap_or_else(|_| ScreenshotCapabilityDto {
            supported: false,
            reason: Some("能力探测任务异常终止".to_string()),
            ocr_available: false,
        })
}

fn detect_capability() -> ScreenshotCapabilityDto {
    let wayland = transly_core::detect_wayland_session(
        std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
        std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
    );

    #[cfg(target_os = "linux")]
    {
        let ocr_available = tesseract_available();
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok();

        if wayland {
            ScreenshotCapabilityDto {
                supported: false,
                reason: Some(
                    OcrErrorDto::wayland_unsupported_with_desktop(desktop.as_deref()).message,
                ),
                ocr_available,
            }
        } else if !ocr_available {
            ScreenshotCapabilityDto {
                supported: false,
                reason: Some(
                    OcrErrorDto::tool_missing(
                        "tesseract",
                        "请执行 `sudo apt-get install -y tesseract-ocr tesseract-ocr-chi-sim` 进行安装后重试",
                    )
                    .message,
                ),
                ocr_available: false,
            }
        } else {
            ScreenshotCapabilityDto {
                supported: true,
                reason: None,
                ocr_available: true,
            }
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        // 屏幕录制权限只能在捕获时触发系统授权并确定结果，此处不预拦
        let _ = wayland;
        ScreenshotCapabilityDto {
            supported: true,
            reason: None,
            ocr_available: true,
        }
    }
}

/// 用 `--version` 而非 `which`，可同时检出已安装但不可执行的情况。
#[cfg(target_os = "linux")]
fn tesseract_available() -> bool {
    std::process::Command::new("tesseract")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub async fn load_screenshot_shortcut(deps: &Arc<TranslationDependencies>) -> String {
    let cache = deps.cache.clone();
    tokio::task::spawn_blocking(move || {
        cache
            .get_setting("custom_screenshot_shortcut")
            .ok()
            .flatten()
            .or_else(|| crate::secrets::get_secret("custom_screenshot_shortcut").ok())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_SCREENSHOT_SHORTCUT.to_string())
    })
    .await
    .unwrap_or_else(|_| DEFAULT_SCREENSHOT_SHORTCUT.to_string())
}

pub fn trigger_screenshot_translation(app: AppHandle, deps: Arc<TranslationDependencies>) {
    tauri::async_runtime::spawn(async move {
        let (target_lang, engine) = load_prefs(deps).await;
        if let Err(e) = crate::overlay::start(&app, target_lang, engine).await {
            eprintln!(
                "[Screenshot] 触发截图翻译失败: {} ({:?})",
                e.message, e.kind
            );
        }
    });
}

async fn load_prefs(deps: Arc<TranslationDependencies>) -> (String, String) {
    tokio::task::spawn_blocking(move || {
        let engine = deps
            .cache
            .get_setting("preferred_replace_engine")
            .ok()
            .flatten()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "google".to_string());
        let target_lang = deps
            .cache
            .get_setting("preferred_target_lang")
            .ok()
            .flatten()
            .filter(|s| {
                !s.trim().is_empty()
                    && transly_core::validate_language_code(s)
                    && !s.eq_ignore_ascii_case("auto")
            })
            .unwrap_or_else(|| "zh-CN".to_string());
        (target_lang, engine)
    })
    .await
    .unwrap_or_else(|_| ("zh-CN".to_string(), "google".to_string()))
}

#[tauri::command]
#[specta::specta]
pub async fn start_screenshot_translation(
    app: AppHandle,
    deps: tauri::State<'_, Arc<TranslationDependencies>>,
) -> Result<ScreenshotSessionDto, OcrErrorDto> {
    let (target_lang, engine) = load_prefs(deps.inner().clone()).await;
    crate::overlay::start(&app, target_lang, engine).await
}

/// 幂等读，兼容前端 React.StrictMode 挂载二次调用。
#[tauri::command]
#[specta::specta]
pub async fn get_screenshot_session(app: AppHandle) -> Result<ScreenshotSessionDto, OcrErrorDto> {
    crate::overlay::read_session(&app)
}

#[tauri::command]
#[specta::specta]
pub async fn recognize_screenshot_selection(
    app: AppHandle,
    rect: NormRect,
    generation: u32,
    target_lang: Option<String>,
) -> Result<Vec<OcrBlockDto>, OcrErrorDto> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::overlay::recognize(&app, rect, generation, target_lang)
    })
    .await
    .map_err(|e| OcrErrorDto::internal(format!("OCR 任务调度异常: {e}")))?
}

#[tauri::command]
#[specta::specta]
pub async fn get_screenshot_shortcut(
    deps: tauri::State<'_, Arc<TranslationDependencies>>,
) -> Result<String, String> {
    Ok(load_screenshot_shortcut(deps.inner()).await)
}

#[tauri::command]
#[specta::specta]
pub async fn set_screenshot_shortcut(
    shortcut: String,
    app: AppHandle,
    deps: tauri::State<'_, Arc<TranslationDependencies>>,
    shortcut_slot: tauri::State<'_, Arc<crate::commands::ShortcutStatusSlot>>,
) -> Result<(), String> {
    let app_h = app.clone();
    let deps_h = deps.inner().clone();
    let status = shortcut_slot.inner().clone();

    crate::commands::shortcuts::update_global_shortcut(
        &app,
        &deps.cache,
        crate::commands::shortcuts::ShortcutSpec {
            setting_key: "custom_screenshot_shortcut",
            default_shortcut: DEFAULT_SCREENSHOT_SHORTCUT,
            register_err_prefix: "快捷键注册失败，可能按键格式不合法或被系统占用",
        },
        &shortcut,
        move || {
            trigger_screenshot_translation(app_h.clone(), deps_h.clone());
        },
        move |res| match res {
            Ok(()) => status.set_screenshot_ok(),
            Err(e) => status.set_screenshot_failed(e),
        },
    )
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_screenshot_translation(app: AppHandle) -> Result<(), String> {
    crate::overlay::cancel(&app);
    Ok(())
}

/// 扁平结构：tauri-specta 禁用嵌套 Option 与 u64/i64。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct ScreenshotBlockResultDto {
    pub index: u32,
    pub text: String,
    pub failed: bool,
    pub error_kind: Option<transly_core::ErrorKind>,
    pub error_message: Option<String>,
    pub engine: String,
}

#[tauri::command]
#[specta::specta]
pub async fn translate_screenshot_blocks(
    texts: Vec<String>,
    target_lang: String,
    engine: Option<String>,
    generation: u32,
    app: AppHandle,
    deps: tauri::State<'_, Arc<TranslationDependencies>>,
) -> Result<Vec<ScreenshotBlockResultDto>, crate::commands::TranslateErrorDto> {
    use crate::commands::TranslateErrorDto;

    let session_gen = crate::overlay::current_generation(&app).ok_or_else(|| {
        TranslateErrorDto::from_error(&transly_core::Error::Input("截图会话已结束".into()))
    })?;
    if session_gen != generation {
        return Err(TranslateErrorDto::from_error(&transly_core::Error::Input(
            "截图会话已过期，请重新截图".into(),
        )));
    }

    if texts.is_empty() {
        return Ok(Vec::new());
    }
    transly_core::validate_language_pair("auto", &target_lang)
        .map_err(|e| TranslateErrorDto::from_error(&e))?;
    if texts.len() > transly_core::MAX_BATCH_ITEMS {
        return Err(TranslateErrorDto::from_error(&transly_core::Error::Input(
            format!(
                "批量项数超过上限 ({} > {})",
                texts.len(),
                transly_core::MAX_BATCH_ITEMS
            ),
        )));
    }
    let mut total_chars = 0usize;
    for item in &texts {
        let char_len = item.chars().count();
        if char_len > transly_core::MAX_ITEM_CHARS {
            return Err(TranslateErrorDto::from_error(&transly_core::Error::Input(
                format!(
                    "单条文本长度超过上限 ({char_len} > {})",
                    transly_core::MAX_ITEM_CHARS
                ),
            )));
        }
        total_chars = total_chars.saturating_add(char_len);
    }
    if total_chars > transly_core::MAX_BATCH_TOTAL_CHARS {
        return Err(TranslateErrorDto::from_error(&transly_core::Error::Input(
            format!(
                "批量总字符数超过上限 ({total_chars} > {})",
                transly_core::MAX_BATCH_TOTAL_CHARS
            ),
        )));
    }
    if let Some(ref eng) = engine {
        if !transly_core::validate_engine_id(eng) {
            return Err(TranslateErrorDto::from_error(&transly_core::Error::Input(
                format!("不支持或未知的翻译引擎: {eng}"),
            )));
        }
    }

    let deps_arc = deps.inner().clone();

    let active_engine = match engine {
        Some(ref name) => deps_arc.pool.get_engine(name).await,
        None => deps_arc.pool.default_engine(),
    };
    let engine_id = active_engine.id().to_string();

    let requests: Vec<transly_core::TranslationRequest> = texts
        .iter()
        .map(|t| transly_core::TranslationRequest {
            text: t.clone(),
            source_lang: "auto".to_string(),
            target_lang: target_lang.clone(),
        })
        .collect();

    let (cache_enabled, generation) = deps_arc.cache_controller.snapshot();
    let cache_writer = crate::cache_controller::batch_cache_writer(
        deps_arc.cache_controller.clone(),
        deps_arc.cache.clone(),
        generation,
    );
    let glossary = deps_arc.glossary.read().await.clone();

    let outcome = transly_core::translate_batch_with_cache(
        transly_core::BatchPipelineDeps {
            engine: active_engine.as_ref(),
            cache: &deps_arc.cache,
            glossary: &glossary,
            cache_enabled,
            cache_writer: Some(&cache_writer),
        },
        &requests,
    )
    .await;

    let results = outcome
        .results
        .into_iter()
        .enumerate()
        .map(|(idx, r)| match r {
            Ok(resp) => ScreenshotBlockResultDto {
                index: idx as u32,
                text: resp.text,
                failed: false,
                error_kind: None,
                error_message: None,
                engine: resp.engine,
            },
            Err(e) => {
                let dto = TranslateErrorDto::from_error(&e);
                ScreenshotBlockResultDto {
                    index: idx as u32,
                    text: String::new(),
                    failed: true,
                    error_kind: Some(dto.kind),
                    error_message: Some(dto.message),
                    engine: engine_id.clone(),
                }
            }
        })
        .collect::<Vec<_>>();

    Ok(results)
}

#[tauri::command]
#[specta::specta]
pub async fn push_screenshot_text_to_main(app: AppHandle, text: String) -> Result<(), String> {
    use tauri::{Emitter, Manager};

    #[derive(Clone, serde::Serialize)]
    struct Payload {
        text: String,
    }

    app.emit_to("main", "transly://screenshot-to-main", Payload { text })
        .map_err(|e| format!("发送文本到主窗口失败: {e}"))?;

    if let Some(main) = app.get_webview_window("main") {
        let _ = main.show();
        let _ = main.set_focus();
    }
    crate::overlay::cancel(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache_controller::CacheController;
    use crate::commands::StreamTaskRegistry;
    use crate::engine_pool::EnginePool;
    use std::sync::Arc;
    use tokio::sync::RwLock;
    use transly_core::{Glossary, TranslationCache};

    #[tokio::test]
    async fn test_load_prefs_respects_preferred_target_lang_and_rejects_auto() {
        let dir =
            std::env::temp_dir().join(format!("transly-shot-prefs-{}", rand::random::<u64>()));
        let cache = TranslationCache::open_default(&dir);
        let pool = Arc::new(EnginePool::with_cache(cache.clone()));
        let deps = Arc::new(TranslationDependencies {
            cache: cache.clone(),
            pool,
            glossary: Arc::new(RwLock::new(Glossary::new())),
            cache_controller: Arc::new(CacheController::new(true)),
            stream_registry: Arc::new(StreamTaskRegistry::default()),
        });

        let (lang, eng) = load_prefs(deps.clone()).await;
        assert_eq!(lang, "zh-CN");
        assert_eq!(eng, "google");

        cache.set_setting("preferred_target_lang", "ja").unwrap();
        let (lang, _) = load_prefs(deps.clone()).await;
        assert_eq!(lang, "ja");

        cache.set_setting("preferred_target_lang", "auto").unwrap();
        let (lang, _) = load_prefs(deps.clone()).await;
        assert_eq!(lang, "zh-CN");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
