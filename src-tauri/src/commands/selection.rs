use crate::commands::{FloatRequest, PendingFloatRequests, TranslationDependencies};
use std::sync::Arc;
use transly_core::TranslationRequest;

pub const DEFAULT_SHORTCUT: &str = "Alt+Shift+D";
pub const DEFAULT_REPLACE_SHORTCUT: &str = "Alt+Shift+R";

#[cfg(target_os = "macos")]
#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

#[cfg(target_os = "macos")]
pub fn is_accessibility_trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

static CLIPBOARD_SIMULATION_MUTEX: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn should_restore_clipboard(current: Option<&str>, simulated: Option<&str>) -> bool {
    match (current, simulated) {
        (Some(cur), Some(sim)) => cur == sim,
        _ => false,
    }
}

pub struct SelectionContext {
    pub sel_flag: Arc<std::sync::atomic::AtomicUsize>,
    pub counter: Arc<std::sync::atomic::AtomicU64>,
}

struct SelFlagGuard(Arc<std::sync::atomic::AtomicUsize>);
impl SelFlagGuard {
    fn acquire(flag: &Arc<std::sync::atomic::AtomicUsize>) -> Self {
        flag.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Self(Arc::clone(flag))
    }
}
impl Drop for SelFlagGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct ReplacementFailedPayload {
    pub engine: String,
    pub message: String,
}

pub fn trigger_selection_replacement(
    handle: tauri::AppHandle,
    sel_flag: Arc<std::sync::atomic::AtomicUsize>,
    deps: Arc<TranslationDependencies>,
) {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings as EnigoSettings};
    use tauri::{Emitter, Manager};
    use tauri_plugin_clipboard_manager::ClipboardExt;

    tauri::async_runtime::spawn(async move {
        // 抑制标志必须覆盖异步翻译全流程，防止并发划词提前复位导致剪贴板监听器误触发
        let _sel_guard = SelFlagGuard::acquire(&sel_flag);

        let (detected_text, old_clipboard) = {
            let _guard = CLIPBOARD_SIMULATION_MUTEX.lock().await;

            let old_clipboard = handle.clipboard().read_text().ok();

            if let Ok(mut enigo) = Enigo::new(&EnigoSettings::default()) {
                #[cfg(target_os = "macos")]
                let modifier = Key::Meta;
                #[cfg(not(target_os = "macos"))]
                let modifier = Key::Control;

                let _ = enigo.key(modifier, Direction::Press);
                let _ = enigo.key(Key::Unicode('c'), Direction::Click);
                let _ = enigo.key(modifier, Direction::Release);
            }

            let clipboard_reader = {
                let h = handle.clone();
                move || h.clipboard().read_text().ok()
            };
            let detected = crate::clipboard_gate::poll_clipboard_change(
                old_clipboard.as_deref(),
                clipboard_reader,
                std::time::Duration::from_millis(15),
                std::time::Duration::from_millis(300),
                crate::clipboard_gate::UnchangedFallback::Abort,
            )
            .await;
            (detected, old_clipboard)
        };

        let Some(text) = detected_text else {
            #[cfg(target_os = "macos")]
            if !is_accessibility_trusted() {
                let msg = "macOS 系统尚未授予 Transly「辅助功能」权限，无法模拟按键读取选区。请前往「系统设置 -> 隐私与安全性 -> 辅助功能」允许 Transly。";
                eprintln!("[Selection Warning] {msg}");
                let _ = handle.emit(
                    "transly://replacement-failed",
                    ReplacementFailedPayload {
                        engine: "system".to_string(),
                        message: msg.to_string(),
                    },
                );
            }
            return;
        };
        let clean = text.trim();
        if clean.is_empty() || clean.chars().count() > transly_core::MAX_ITEM_CHARS {
            return;
        }

        let (cache_enabled, start_gen) = deps.cache_controller.snapshot();

        let (preferred_engine, configured_target_lang) = {
            let cache_ref = deps.cache.clone();
            tokio::task::spawn_blocking(move || {
                let eng = cache_ref
                    .get_setting("preferred_replace_engine")
                    .ok()
                    .flatten()
                    .or_else(|| crate::secrets::get_secret("preferred_replace_engine").ok())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "google".to_string());
                let lang = cache_ref
                    .get_setting("preferred_target_lang")
                    .ok()
                    .flatten()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "zh-CN".to_string());
                (eng, lang)
            })
            .await
            .unwrap_or_else(|_| ("google".to_string(), "zh-CN".to_string()))
        };
        let target_lang = transly_core::resolve_smart_target_lang(clean, &configured_target_lang);

        let active_engine = deps.pool.get_engine(&preferred_engine).await;

        let preserved = transly_core::stash_code_blocks(clean);
        let glossary_applied_source = {
            let g = deps.glossary.read().await;
            if g.is_empty() {
                preserved.text.clone()
            } else {
                g.apply(&preserved.text)
            }
        };
        let effective_source =
            transly_core::restore_code_blocks(&glossary_applied_source, &preserved.stash);

        let mut final_text = None;
        if cache_enabled {
            let cache_ref = deps.cache.clone();
            let eng_id = active_engine.id().to_string();
            let t = effective_source.clone();
            let tl = target_lang.clone();
            let hit = tokio::task::spawn_blocking(move || {
                cache_ref.get(&t, "auto", &tl, &eng_id).unwrap_or(None)
            })
            .await
            .unwrap_or(None);

            if let Some(cached_text) = hit {
                let g = deps.glossary.read().await;
                final_text = Some(g.apply_to_translation_preserving_code(&cached_text));
            }
        }

        let final_text = match final_text {
            Some(cached) => cached,
            None => {
                let req = TranslationRequest {
                    text: glossary_applied_source,
                    source_lang: "auto".to_string(),
                    target_lang: target_lang.clone(),
                };

                match active_engine.translate(&req).await {
                    Ok(res) => {
                        let restored =
                            transly_core::restore_code_blocks(&res.text, &preserved.stash);
                        let cache_target_engine = res.engine.clone();
                        let owned_text = effective_source;
                        let owned_restored = restored.clone();
                        let owned_target = target_lang.clone();
                        let cache_arc = Arc::clone(&deps.cache);
                        let controller = Arc::clone(&deps.cache_controller);
                        crate::cache_controller::write_cache_offloaded(
                            controller,
                            start_gen,
                            move || {
                                cache_arc.set(
                                    &owned_text,
                                    &owned_restored,
                                    "auto",
                                    &owned_target,
                                    &cache_target_engine,
                                )
                            },
                        )
                        .await;
                        let g = deps.glossary.read().await;
                        g.apply_to_translation_preserving_code(&restored)
                    }
                    Err(e) => {
                        eprintln!("[Selection Replacement Warning] 划词原地替换翻译失败: {e}");
                        let _ = handle.emit(
                            "transly://replacement-failed",
                            ReplacementFailedPayload {
                                engine: active_engine.id().to_string(),
                                message: e.to_string(),
                            },
                        );
                        if let Some(float_win) = handle.get_webview_window("float") {
                            place_float_near_cursor(&float_win);
                            let _ = float_win.show();
                        }
                        let _guard = CLIPBOARD_SIMULATION_MUTEX.lock().await;
                        let current = handle.clipboard().read_text().ok();
                        if current.as_deref() == Some(clean) {
                            if let Some(old) = old_clipboard {
                                let _ = handle.clipboard().write_text(old);
                            }
                        }
                        return;
                    }
                }
            }
        };

        {
            let _guard = CLIPBOARD_SIMULATION_MUTEX.lock().await;

            // 安全防线：若翻译等待期间用户外部复制了新内容，放弃覆盖剪贴板与模拟粘贴
            let pre_write_current = handle.clipboard().read_text().ok();
            let is_unmodified =
                pre_write_current.as_deref() == Some(clean) || pre_write_current == old_clipboard;

            if !is_unmodified {
                eprintln!("[Selection Replacement Warning] 翻译等待期间用户复制了新内容，放弃原地粘贴与剪贴板覆盖");
                return;
            }

            if handle.clipboard().write_text(&final_text).is_ok() {
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
                if let Ok(mut enigo) = Enigo::new(&EnigoSettings::default()) {
                    #[cfg(target_os = "macos")]
                    let modifier = Key::Meta;
                    #[cfg(not(target_os = "macos"))]
                    let modifier = Key::Control;

                    let _ = enigo.key(modifier, Direction::Press);
                    let _ = enigo.key(Key::Unicode('v'), Direction::Click);
                    let _ = enigo.key(modifier, Direction::Release);
                }
                // 异步应用（如 VSCode/Slack）需要足够窗口时间消费粘贴事件
                tokio::time::sleep(std::time::Duration::from_millis(350)).await;
            }

            let current = handle.clipboard().read_text().ok();
            if current.as_deref() == Some(final_text.as_str()) {
                if let Some(old) = old_clipboard {
                    if let Err(e) = handle.clipboard().write_text(old) {
                        eprintln!("[Clipboard Warning] 原地替换后恢复原剪贴板失败: {e}");
                    }
                }
            }
        }
    });
}

pub fn place_float_near_cursor(win: &tauri::WebviewWindow) {
    let (Ok(cursor), Ok(size)) = (win.cursor_position(), win.outer_size()) else {
        return;
    };
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten());

    let (min_x, min_y, max_x, max_y) = match monitor {
        Some(m) => {
            let pos = m.position();
            let monitor_size = m.size();
            (
                pos.x as f64,
                pos.y as f64,
                pos.x as f64 + monitor_size.width as f64,
                pos.y as f64 + monitor_size.height as f64,
            )
        }
        None => (0.0, 0.0, f64::MAX, f64::MAX),
    };

    let width = size.width as f64;
    let height = size.height as f64;
    let x = (cursor.x - width / 2.0).clamp(min_x, (max_x - width).max(min_x));
    let y = (cursor.y + 20.0).clamp(min_y, (max_y - height).max(min_y));
    let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
}

pub fn trigger_selection_translation(
    handle: tauri::AppHandle,
    sel_flag: Arc<std::sync::atomic::AtomicUsize>,
    counter: Arc<std::sync::atomic::AtomicU64>,
    pending_slot: Arc<PendingFloatRequests>,
) {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings as EnigoSettings};
    use std::sync::atomic::Ordering;
    use tauri::{Emitter, Manager};
    use tauri_plugin_clipboard_manager::ClipboardExt;

    tauri::async_runtime::spawn(async move {
        let _sel_guard = SelFlagGuard::acquire(&sel_flag);

        let _guard = CLIPBOARD_SIMULATION_MUTEX.lock().await;

        let old_clipboard = handle.clipboard().read_text().ok();

        if let Ok(mut enigo) = Enigo::new(&EnigoSettings::default()) {
            #[cfg(target_os = "macos")]
            let modifier = Key::Meta;
            #[cfg(not(target_os = "macos"))]
            let modifier = Key::Control;

            let _ = enigo.key(modifier, Direction::Press);
            let _ = enigo.key(Key::Unicode('c'), Direction::Click);
            let _ = enigo.key(modifier, Direction::Release);
        }

        let clipboard_reader = {
            let h = handle.clone();
            move || h.clipboard().read_text().ok()
        };
        let detected_text = crate::clipboard_gate::poll_clipboard_change(
            old_clipboard.as_deref(),
            clipboard_reader,
            std::time::Duration::from_millis(15),
            std::time::Duration::from_millis(180),
            crate::clipboard_gate::UnchangedFallback::ReturnLastSeen,
        )
        .await;

        let simulated_text = detected_text.clone();

        if let Some(text) = detected_text {
            if !text.trim().is_empty() {
                let rid = counter.fetch_add(1, Ordering::SeqCst);
                let req = FloatRequest {
                    text,
                    source: "selection",
                    request_id: rid,
                };
                // 先入队再广播，防止浮窗 webview 尚未就绪时丢失事件
                if pending_slot.push(req.clone()) {
                    eprintln!("浮窗请求队列已满，丢弃最旧请求");
                }
                if let Some(float_win) = handle.get_webview_window("float") {
                    place_float_near_cursor(&float_win);
                    let _ = float_win.show();
                    let _ = float_win.set_focus();
                    let _ = float_win.emit_to("float", "float-translate", req);
                }
            }
        } else {
            #[cfg(target_os = "macos")]
            if !is_accessibility_trusted() {
                eprintln!("[Selection Warning] macOS 系统尚未授予 Transly「辅助功能」权限，无法模拟按键读取选区");
            }
        }

        if let Some(old_clipboard) = old_clipboard {
            let current = handle.clipboard().read_text().ok();
            if should_restore_clipboard(current.as_deref(), simulated_text.as_deref()) {
                if let Err(e) = handle.clipboard().write_text(old_clipboard) {
                    eprintln!(
                        "[Clipboard Warning] 划词后恢复原剪贴板失败（可能被外部锁占用）: {e}"
                    );
                }
            } else {
                eprintln!("[Selection Warning] 划词等待期间用户复制了新内容，放弃恢复剪贴板");
            }
        }
    });
}

#[cfg(test)]
mod clipboard_restore_tests {
    use super::should_restore_clipboard;

    #[test]
    fn test_restore_only_when_clipboard_still_holds_simulated_text() {
        assert!(should_restore_clipboard(Some("selected"), Some("selected")));
        assert!(!should_restore_clipboard(
            Some("user-new-copy"),
            Some("selected")
        ));
        assert!(!should_restore_clipboard(None, Some("selected")));
        assert!(!should_restore_clipboard(Some("x"), None));
    }
}
