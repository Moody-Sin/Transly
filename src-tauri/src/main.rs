// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use src_tauri::{commands, engine_pool::EnginePool, secrets, server};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager, WindowEvent,
};
use tauri_plugin_clipboard_manager::ClipboardExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tokio::sync::RwLock;
use transly_core::{AppConfig, Glossary, TranslationCache};

use src_tauri::commands::place_float_near_cursor;

fn resolve_data_dir(identifier: &str) -> std::path::PathBuf {
    let (dir, is_portable) = src_tauri::storage::resolve_data_dir(identifier);
    let _ = std::fs::create_dir_all(&dir);
    if is_portable {
        println!("已启用单文件便携模式，数据隔离保存在: {dir:?}");
        return dir;
    }
    match src_tauri::storage::migrate_legacy_cache(&dir) {
        Ok(true) => println!("已将旧版缓存迁移至 {dir:?}"),
        Ok(false) => {}
        Err(e) => eprintln!("旧版缓存迁移失败（不影响启动）: {e}"),
    }
    match src_tauri::storage::migrate_roaming_cache(&dir) {
        Ok(true) => println!("已将漫游目录缓存迁移至本机目录 {dir:?}"),
        Ok(false) => {}
        Err(e) => eprintln!("漫游目录缓存迁移失败（不影响启动）: {e}"),
    }
    dir
}

fn main() {
    let context = tauri::generate_context!();

    let config = AppConfig::default();
    let server_port = std::env::var("TRANSLY_SERVER_PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(config.local_server_port);

    let cache = TranslationCache::open_default(resolve_data_dir(&context.config().identifier));

    src_tauri::storage::migrate_keyring_settings_to_db(&cache);

    let startup_cache = cache.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _ = startup_cache.cleanup_older_than_days(90);
        let _ = startup_cache.trim_to_max_items(100_000);
    });

    let mut initial_glossary = Glossary::new();
    if let Ok(terms) = cache.get_all_glossary_terms() {
        for (src, tgt, match_case) in terms {
            initial_glossary.insert_with_options(src, tgt, match_case);
        }
    }
    let glossary = Arc::new(RwLock::new(initial_glossary));

    let pool = Arc::new(EnginePool::with_cache(cache.clone()));
    let token = match secrets::get_or_create_server_token() {
        Ok(t) => Some(Arc::new(RwLock::new(t))),
        Err(e) => {
            eprintln!("系统安全凭据管理器不可用，已禁用本地扩展服务: {e}");
            #[cfg(target_os = "linux")]
            eprintln!(
                "💡 [Linux 提示] 若当前为 WSL 或无桌面会话，桌面端核心翻译仍可使用；若需启用扩展服务与凭据持久化，请安装并启动 Secret Service（如 gnome-keyring / kwallet）。"
            );
            None
        }
    };

    let builder = src_tauri::app_command_builder!();

    #[cfg(debug_assertions)]
    src_tauri::export_bindings().expect("Failed to export typescript bindings");
    let initial_monitor = cache
        .get_setting("clipboard_monitor_enabled")
        .ok()
        .flatten()
        .map(|v| v == "true")
        .unwrap_or(false);
    let clipboard_monitor_enabled = Arc::new(AtomicBool::new(initial_monitor));

    let monitor_flag = clipboard_monitor_enabled.clone();

    // Tauri 按 TypeId 存 state，不可与 clipboard_monitor_enabled 同类型重复 .manage()
    let selection_flag = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let request_counter = Arc::new(AtomicU64::new(0));

    let initial_cache_enabled = cache
        .get_setting("cache_enabled")
        .ok()
        .flatten()
        .map(|v| v != "false")
        .unwrap_or(true);
    let cache_controller = Arc::new(src_tauri::cache_controller::CacheController::new(
        initial_cache_enabled,
    ));

    let pairing_manager = Arc::new(src_tauri::server::pairing::PairingManager::new());

    // Tauri 按 TypeId 存 state，ScreenshotSession 为独立 newtype，且以 Arc 共享给自定义协议闭包
    let screenshot_session = Arc::new(src_tauri::overlay::ScreenshotSession::default());

    let server_token = token.clone();
    let clipboard_token = token.clone();
    let server_cache = cache.clone();
    let server_pool = pool.clone();
    let server_glossary = glossary.clone();
    let server_cache_controller = cache_controller.clone();
    let server_pairing_manager = pairing_manager.clone();

    let sel_flag_shared = selection_flag.clone();
    let counter_shared = request_counter.clone();

    let stream_task_registry = Arc::new(commands::StreamTaskRegistry::default());
    let shortcut_status_slot = Arc::new(commands::ShortcutStatusSlot::default());
    let translation_deps = Arc::new(commands::TranslationDependencies {
        cache: cache.clone(),
        pool: pool.clone(),
        glossary: glossary.clone(),
        cache_controller: cache_controller.clone(),
        stream_registry: stream_task_registry.clone(),
    });

    tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(cache.clone())
        .manage(pool)
        .manage(glossary)
        .manage(clipboard_monitor_enabled)
        .manage(cache_controller)
        .manage(pairing_manager)
        .manage(translation_deps)
        .manage(Arc::new(commands::FloatSticky::default()))
        .manage(stream_task_registry)
        .manage(Arc::clone(&shortcut_status_slot))
        .manage(Arc::new(commands::PendingFloatRequests::default()))
        .manage(Arc::new(commands::ServerStatusSlot::default()))
        .manage(Arc::new(commands::SelectionContext {
            sel_flag: sel_flag_shared,
            counter: counter_shared,
        }))
        .manage(token.unwrap_or_else(|| Arc::new(RwLock::new(String::new()))))
        .manage(Arc::clone(&screenshot_session))
        // 冻结帧走自定义协议以避开 IPC base64/JSON 开销；session_id 不匹配返回 404
        .register_uri_scheme_protocol("translyshot", {
            let shot_session = Arc::clone(&screenshot_session);
            move |_ctx, request| {
                let session_id = request
                    .uri()
                    .path()
                    .trim_start_matches('/')
                    .split('/')
                    .next()
                    .unwrap_or_default();
                match src_tauri::overlay::frame_for_session(&shot_session, session_id) {
                    Some(png) => tauri::http::Response::builder()
                        .status(200)
                        .header("Content-Type", "image/png")
                        .header("Cache-Control", "no-store")
                        .body(png)
                        .unwrap_or_else(|_| tauri::http::Response::new(Vec::new())),
                    None => tauri::http::Response::builder()
                        .status(404)
                        .body(Vec::new())
                        .unwrap_or_else(|_| tauri::http::Response::new(Vec::new())),
                }
            }
        })
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            let pending_slot = app
                .state::<Arc<commands::PendingFloatRequests>>()
                .inner()
                .clone();
            let status_slot = app
                .state::<Arc<commands::ServerStatusSlot>>()
                .inner()
                .clone();
            let app_handle_for_server = app.handle().clone();
            let pairing_notify_hook: src_tauri::server::PairingNotifyHook = Arc::new(
                move |session_id: &str, expires_in: u64, browser_hint: Option<&str>| {
                    #[derive(serde::Serialize, Clone)]
                    struct PairingRequestedPayload {
                        session_id: String,
                        expires_in: u64,
                        browser_hint: Option<String>,
                    }
                    let _ = app_handle_for_server.emit(
                        "transly://pairing-requested",
                        PairingRequestedPayload {
                            session_id: session_id.to_string(),
                            expires_in,
                            browser_hint: browser_hint.map(ToString::to_string),
                        },
                    );
                },
            );

            match server_token {
                Some(token_val) => {
                    tauri::async_runtime::spawn(async move {
                        let listening_slot = status_slot.clone();
                        let result = server::start_server(
                            server_port,
                            token_val,
                            server_cache,
                            server_pool,
                            server_glossary,
                            server_cache_controller,
                            server_pairing_manager,
                            Some(pairing_notify_hook),
                            move || listening_slot.set(commands::ServerStatus::Running),
                        )
                        .await;
                        if let Err(e) = result {
                            eprintln!("本地 HTTP 服务启动失败: {e}");
                            status_slot.set(commands::ServerStatus::Failed {
                                reason: format!("本地扩展服务未能启动（端口 {server_port}）：{e}"),
                            });
                        }
                    });
                }
                None => {
                    status_slot.set(commands::ServerStatus::Failed {
                        reason: "系统安全凭据管理器不可用，已禁用本地扩展服务".to_string(),
                    });
                }
            }

            let active_shortcut = cache
                .get_setting("custom_shortcut")
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| commands::DEFAULT_SHORTCUT.to_string());

            let active_replace_shortcut = cache
                .get_setting("custom_replace_shortcut")
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| commands::DEFAULT_REPLACE_SHORTCUT.to_string());

            let app_handle = app.handle().clone();
            let sel_flag = selection_flag.clone();
            let counter = request_counter.clone();
            let selection_slot = shortcut_status_slot.clone();
            let selection_accel = active_shortcut.clone();
            let selection_reg = app.global_shortcut().on_shortcut(
                active_shortcut.as_str(),
                move |_app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        commands::trigger_selection_translation(
                            app_handle.clone(),
                            sel_flag.clone(),
                            counter.clone(),
                            pending_slot.clone(),
                        );
                    }
                },
            );
            match selection_reg {
                Ok(()) => {
                    selection_slot.set_translate_ok();
                }
                Err(err) => {
                    eprintln!(
                        "[Shortcut Warning] 划词浮窗快捷键 {selection_accel} 注册失败：{err}"
                    );
                    selection_slot.set_translate_failed(format!("{selection_accel}: {err}"));
                }
            }

            let replace_app_handle = app.handle().clone();
            let replace_sel_flag = selection_flag.clone();
            let replace_deps = app
                .state::<Arc<commands::TranslationDependencies>>()
                .inner()
                .clone();
            let replace_accel = active_replace_shortcut.clone();
            let replace_slot = shortcut_status_slot.clone();
            let replace_reg = app.global_shortcut().on_shortcut(
                active_replace_shortcut.as_str(),
                move |_app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        commands::trigger_selection_replacement(
                            replace_app_handle.clone(),
                            replace_sel_flag.clone(),
                            replace_deps.clone(),
                        );
                    }
                },
            );
            match replace_reg {
                Ok(()) => {
                    replace_slot.set_replace_ok();
                }
                Err(err) => {
                    eprintln!(
                        "[Shortcut Warning] 划词原地替换快捷键 {replace_accel} 注册失败：{err}"
                    );
                    replace_slot.set_replace_failed(format!("{replace_accel}: {err}"));
                }
            }

            let active_screenshot_shortcut = cache
                .get_setting("custom_screenshot_shortcut")
                .ok()
                .flatten()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| commands::screenshot::DEFAULT_SCREENSHOT_SHORTCUT.to_string());

            let shot_accel = active_screenshot_shortcut.clone();
            let shot_slot = shortcut_status_slot.clone();
            let shot_deps = app
                .state::<Arc<commands::TranslationDependencies>>()
                .inner()
                .clone();
            let shot_reg = app.global_shortcut().on_shortcut(
                active_screenshot_shortcut.as_str(),
                move |_app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        commands::screenshot::trigger_screenshot_translation(
                            _app.clone(),
                            shot_deps.clone(),
                        );
                    }
                },
            );
            match shot_reg {
                Ok(()) => {
                    shot_slot.set_screenshot_ok();
                }
                Err(err) => {
                    eprintln!("[Shortcut Warning] 截图翻译快捷键 {shot_accel} 注册失败：{err}");
                    shot_slot.set_screenshot_failed(format!("{shot_accel}: {err}"));
                }
            }

            let clip_handle = app.handle().clone();
            let flag = monitor_flag.clone();
            let clip_sel_flag = selection_flag.clone();
            let clip_counter = request_counter.clone();
            let clip_token = clipboard_token.clone();
            let clip_pending = app
                .state::<Arc<commands::PendingFloatRequests>>()
                .inner()
                .clone();
            tauri::async_runtime::spawn(async move {
                let last_clipboard = std::sync::Mutex::new(String::new());
                loop {
                    if !flag.load(Ordering::Relaxed) {
                        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
                        continue;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                    if src_tauri::clipboard_gate::is_selection_in_progress(&clip_sel_flag) {
                        continue;
                    }
                    let Ok(curr) = clip_handle.clipboard().read_text() else {
                        continue;
                    };
                    let trimmed = curr.trim();
                    if trimmed.chars().count() < 2
                        || last_clipboard
                            .lock()
                            .map(|g| *g == trimmed)
                            .unwrap_or(false)
                    {
                        continue;
                    }
                    let token_snapshot = match &clip_token {
                        Some(token) => token.read().await.clone(),
                        None => String::new(),
                    };
                    if !src_tauri::clipboard_gate::should_emit_excluding(
                        &last_clipboard,
                        &curr,
                        Some(token_snapshot.as_str()),
                    ) {
                        continue;
                    }
                    let rid = clip_counter.fetch_add(1, Ordering::SeqCst);
                    let req = commands::FloatRequest {
                        text: curr.trim().to_string(),
                        source: "clipboard",
                        request_id: rid,
                    };
                    // 先入队再广播，防止浮窗 webview 尚未就绪时丢失事件
                    if clip_pending.push(req.clone()) {
                        eprintln!("浮窗请求队列已满，丢弃最旧请求");
                    }
                    if let Some(float_win) = clip_handle.get_webview_window("float") {
                        place_float_near_cursor(&float_win);
                        let _ = float_win.show();
                        let _ = float_win.set_focus();
                        let _ = float_win.emit_to("float", "float-translate", req);
                    }
                }
            });

            let is_en = cache
                .get_setting("transly_locale")
                .ok()
                .flatten()
                .map(|v| v.starts_with("en"))
                .unwrap_or(false);

            let (show_text, shot_text, quit_text, tooltip_text) = if is_en {
                (
                    "Show Main Window",
                    "Screenshot Translation",
                    "Quit Transly",
                    "Transly Desktop Translator",
                )
            } else {
                ("显示主窗口", "截图翻译", "退出 Transly", "Transly 桌面翻译")
            };

            let show_i = MenuItem::with_id(app, "show", show_text, true, None::<&str>)?;
            let shot_i = MenuItem::with_id(app, "screenshot", shot_text, true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", quit_text, true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &shot_i, &quit_i])?;

            let _tray = match TrayIconBuilder::new()
                .tooltip(tooltip_text)
                .icon(
                    app.default_window_icon()
                        .expect("Tauri 上下文必须内置默认窗口图标")
                        .clone(),
                )
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "screenshot" => {
                        // 必须延迟：此刻托盘菜单弹层仍在屏幕上，立即捕获会把菜单
                        // 连同高亮项一起截进冻结帧。200–250ms 足以等弹层收起。
                        let app_shot = app.clone();
                        let deps_shot = app
                            .state::<Arc<commands::TranslationDependencies>>()
                            .inner()
                            .clone();
                        tauri::async_runtime::spawn(async move {
                            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                            commands::screenshot::trigger_screenshot_translation(
                                app_shot, deps_shot,
                            );
                        });
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                })
                .build(app)
            {
                Ok(tray) => Some(tray),
                Err(err) => {
                    eprintln!("[Tray Warning] 系统托盘图标初始化失败: {err}");
                    #[cfg(target_os = "linux")]
                    eprintln!(
                        "💡 [Linux 提示] 若在 Linux 环境下缺少系统托盘库，主程序仍可使用主窗口；若需启用托盘图标，请安装 libayatana-appindicator3-1：sudo apt-get install -y libayatana-appindicator3-1"
                    );
                    None
                }
            };

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            } else if let WindowEvent::Focused(false) = event {
                let is_sticky = window
                    .state::<Arc<commands::FloatSticky>>()
                    .0
                    .load(Ordering::SeqCst);
                if window.label() == "float" && !is_sticky {
                    let _ = window.hide();
                }
            }
        })
        .run(context)
        .expect("error while running tauri application");
}
