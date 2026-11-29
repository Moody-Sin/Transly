use super::*;

#[tauri::command]
#[specta::specta]
pub async fn get_shortcut(
    cache: tauri::State<'_, Arc<TranslationCache>>,
) -> Result<String, String> {
    let cache_ref = cache.inner().clone();
    Ok(tokio::task::spawn_blocking(move || {
        cache_ref
            .get_setting("custom_shortcut")
            .ok()
            .flatten()
            .or_else(|| crate::secrets::get_secret("custom_shortcut").ok())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_SHORTCUT.to_string())
    })
    .await
    .unwrap_or_else(|_| DEFAULT_SHORTCUT.to_string()))
}

static SHORTCUT_UPDATE_MUTEX: std::sync::LazyLock<tokio::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| tokio::sync::Mutex::new(()));

pub(crate) struct ShortcutSpec {
    pub setting_key: &'static str,
    pub default_shortcut: &'static str,
    pub register_err_prefix: &'static str,
}

pub(crate) async fn update_global_shortcut<F, S>(
    app: &tauri::AppHandle,
    cache: &Arc<TranslationCache>,
    spec: ShortcutSpec,
    shortcut: &str,
    register_cb: F,
    on_status: S,
) -> Result<(), String>
where
    F: Fn() + Send + Sync + Clone + 'static,
    S: FnOnce(Result<(), String>),
{
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

    let clean = shortcut.trim();
    if clean.is_empty() {
        return Err("快捷键不能为空".to_string());
    }

    let _serial = SHORTCUT_UPDATE_MUTEX.lock().await;

    let cache_read = cache.clone();
    let setting_key = spec.setting_key;
    let default_shortcut = spec.default_shortcut;
    let old_shortcut = tokio::task::spawn_blocking(move || {
        cache_read
            .get_setting(setting_key)
            .ok()
            .flatten()
            .or_else(|| crate::secrets::get_secret(setting_key).ok())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| default_shortcut.to_string())
    })
    .await
    .unwrap_or_else(|_| default_shortcut.to_string());

    // 仅注销本功能先前的快捷键，避免抢占其他功能的注册
    let _ = app.global_shortcut().unregister(old_shortcut.as_str());

    let register = |accel: &str| {
        let cb = register_cb.clone();
        app.global_shortcut()
            .on_shortcut(accel, move |_app, _shortcut, event| {
                if event.state() == ShortcutState::Pressed {
                    cb();
                }
            })
    };

    if let Err(e) = register(clean) {
        if old_shortcut != clean {
            let _ = register(old_shortcut.as_str());
        }
        let err_msg = format!("{}: {e}", spec.register_err_prefix);
        on_status(Err(err_msg.clone()));
        return Err(err_msg);
    }

    let to_save = clean.to_string();
    let cache_write = cache.clone();
    let persist_res = tokio::task::spawn_blocking(move || {
        let _ = crate::secrets::delete_secret(setting_key);
        cache_write.set_setting(setting_key, &to_save)
    })
    .await
    .map_err(|e| format!("快捷键调度异常: {e}"))?;

    if let Err(e) = persist_res {
        let _ = app.global_shortcut().unregister(clean);
        if old_shortcut != clean {
            let _ = register(old_shortcut.as_str());
        }
        let err_msg = format!("保存快捷键失败（已回滚到原快捷键）: {e}");
        on_status(Err(err_msg.clone()));
        return Err(err_msg);
    }

    on_status(Ok(()));
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn set_shortcut(
    shortcut: String,
    app: tauri::AppHandle,
    selection_ctx: tauri::State<'_, Arc<SelectionContext>>,
    pending_slot: tauri::State<'_, Arc<PendingFloatRequests>>,
    shortcut_slot: tauri::State<'_, Arc<ShortcutStatusSlot>>,
    cache: tauri::State<'_, Arc<TranslationCache>>,
) -> Result<(), String> {
    let app_h = app.clone();
    let sel_flag = selection_ctx.sel_flag.clone();
    let counter = selection_ctx.counter.clone();
    let slot = pending_slot.inner().clone();
    let status = shortcut_slot.inner().clone();

    update_global_shortcut(
        &app,
        cache.inner(),
        ShortcutSpec {
            setting_key: "custom_shortcut",
            default_shortcut: DEFAULT_SHORTCUT,
            register_err_prefix: "快捷键注册失败，可能按键格式不合法或被系统占用",
        },
        &shortcut,
        move || {
            trigger_selection_translation(
                app_h.clone(),
                sel_flag.clone(),
                counter.clone(),
                slot.clone(),
            );
        },
        move |res| match res {
            Ok(()) => status.set_translate_ok(),
            Err(e) => status.set_translate_failed(e),
        },
    )
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_replace_shortcut(
    cache: tauri::State<'_, Arc<TranslationCache>>,
) -> Result<String, String> {
    let cache_ref = cache.inner().clone();
    Ok(tokio::task::spawn_blocking(move || {
        cache_ref
            .get_setting("custom_replace_shortcut")
            .ok()
            .flatten()
            .or_else(|| crate::secrets::get_secret("custom_replace_shortcut").ok())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_REPLACE_SHORTCUT.to_string())
    })
    .await
    .unwrap_or_else(|_| DEFAULT_REPLACE_SHORTCUT.to_string()))
}

#[tauri::command]
#[specta::specta]
pub async fn set_replace_shortcut(
    shortcut: String,
    app: tauri::AppHandle,
    selection_ctx: tauri::State<'_, Arc<SelectionContext>>,
    deps: tauri::State<'_, Arc<TranslationDependencies>>,
    shortcut_slot: tauri::State<'_, Arc<ShortcutStatusSlot>>,
) -> Result<(), String> {
    let app_h = app.clone();
    let sel_flag = selection_ctx.sel_flag.clone();
    let deps_ref = deps.inner().clone();
    let status = shortcut_slot.inner().clone();

    update_global_shortcut(
        &app,
        &deps.cache,
        ShortcutSpec {
            setting_key: "custom_replace_shortcut",
            default_shortcut: DEFAULT_REPLACE_SHORTCUT,
            register_err_prefix: "划词替换快捷键注册失败，可能按键格式不合法或被系统占用",
        },
        &shortcut,
        move || {
            trigger_selection_replacement(app_h.clone(), sel_flag.clone(), deps_ref.clone());
        },
        move |res| match res {
            Ok(()) => status.set_replace_ok(),
            Err(e) => status.set_replace_failed(e),
        },
    )
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn detect_text_language(text: String) -> Result<Option<String>, String> {
    Ok(transly_core::detect_language(&text).map(|s| s.to_string()))
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct ShortcutStatusDto {
    pub ok: bool,
    pub reason: Option<String>,
    pub translate_error: Option<String>,
    pub replace_error: Option<String>,
    pub screenshot_error: Option<String>,
}

/// 独立 newtype：Tauri 按 TypeId 存 state，分别维护各快捷键状态以避免相互覆盖。
#[derive(Debug, Default)]
pub struct ShortcutStatusSlot {
    translate_error: std::sync::Mutex<Option<String>>,
    replace_error: std::sync::Mutex<Option<String>>,
    screenshot_error: std::sync::Mutex<Option<String>>,
}

impl ShortcutStatusSlot {
    pub fn set_translate_ok(&self) {
        if let Ok(mut slot) = self.translate_error.lock() {
            *slot = None;
        }
    }

    pub fn set_translate_failed(&self, reason: String) {
        if let Ok(mut slot) = self.translate_error.lock() {
            *slot = Some(reason);
        }
    }

    pub fn set_replace_ok(&self) {
        if let Ok(mut slot) = self.replace_error.lock() {
            *slot = None;
        }
    }

    pub fn set_replace_failed(&self, reason: String) {
        if let Ok(mut slot) = self.replace_error.lock() {
            *slot = Some(reason);
        }
    }

    pub fn set_screenshot_ok(&self) {
        if let Ok(mut slot) = self.screenshot_error.lock() {
            *slot = None;
        }
    }

    pub fn set_screenshot_failed(&self, reason: String) {
        if let Ok(mut slot) = self.screenshot_error.lock() {
            *slot = Some(reason);
        }
    }

    pub fn get(&self) -> ShortcutStatusDto {
        let t_err = self.translate_error.lock().ok().and_then(|g| g.clone());
        let r_err = self.replace_error.lock().ok().and_then(|g| g.clone());
        let s_err = self.screenshot_error.lock().ok().and_then(|g| g.clone());

        let errors: Vec<&String> = [&t_err, &r_err, &s_err].into_iter().flatten().collect();
        let reason = if errors.is_empty() {
            None
        } else {
            Some(
                errors
                    .iter()
                    .map(|e| e.as_str())
                    .collect::<Vec<_>>()
                    .join("; "),
            )
        };

        ShortcutStatusDto {
            ok: reason.is_none(),
            reason,
            translate_error: t_err,
            replace_error: r_err,
            screenshot_error: s_err,
        }
    }
}

#[tauri::command]
#[specta::specta]
pub fn get_shortcut_status(slot: tauri::State<'_, Arc<ShortcutStatusSlot>>) -> ShortcutStatusDto {
    slot.get()
}
