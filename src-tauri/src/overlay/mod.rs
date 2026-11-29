//! 截图翻译覆盖窗的会话状态与生命周期。
//!
//! - 使用不透明全屏窗承载冻结帧，避免 X11 无合成器时透明窗黑屏，且保证截图与译文像素对齐。
//! - 4K 冻结帧通过自定义 URI 协议 `translyshot` 传递，避开 IPC base64/JSON 的内存峰值。

use std::sync::{Arc, Mutex, MutexGuard};

use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindowBuilder};
use transly_core::{
    find_monitor_for_point, is_capture_size_consistent, MonitorRect, NormRect, OcrBlockDto,
    OcrErrorDto, ScreenshotSessionDto,
};

pub const OVERLAY_LABEL_PREFIX: &str = "screenshot-";

const WATCHDOG_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Windows 11 实测下 `set_focus()` 回调早于窗口稳定获焦，约 52ms 内会收到一次假 `Focused(false)`，需宽限期防误关。
const FOCUS_GRACE: std::time::Duration = std::time::Duration::from_millis(1200);

const OVERLAY_CLOSE_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(3000);

/// Windows DWM 在 `hide()` 后仍会延迟数帧才撤下窗口像素，捕获前需等待合成器刷新。
const OVERLAY_SETTLE: std::time::Duration = std::time::Duration::from_millis(250);

const MIN_SELECTION_PX: u32 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    #[default]
    Idle,
    Selecting,
    Result,
}

#[derive(Default)]
struct SessionState {
    /// 须为 u32：tauri-specta 会将 u64 导成 BigInt 导致前端 JSON.stringify 报错。
    generation: u32,
    phase: Phase,
    focused_once: bool,
    created_at: Option<std::time::Instant>,
    session_id: String,
    image_url: String,
    png: Vec<u8>,
    image_width: u32,
    image_height: u32,
    window_label: String,
    target_lang: String,
    engine: String,
}

impl SessionState {
    /// 用 `Vec::new()` 替换以立即归还堆内存（`clear()` 保留容量）。
    fn release_frame(&mut self) {
        self.png = Vec::new();
        self.session_id.clear();
        self.image_url.clear();
        self.image_width = 0;
        self.image_height = 0;
    }
}

/// 独立 newtype：Tauri 按 `TypeId` 存 state。
#[derive(Default)]
pub struct ScreenshotSession(Mutex<SessionState>);

impl ScreenshotSession {
    fn lock(&self) -> MutexGuard<'_, SessionState> {
        // 仅保护纯数据状态，锁中毒后继续取回内部状态
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Windows/Android 的 WebView 只能走 `http://<scheme>.localhost/...`，其余平台走 `<scheme>://localhost/...`。
fn image_url(session_id: &str) -> String {
    if cfg!(any(target_os = "windows", target_os = "android")) {
        format!("http://translyshot.localhost/{session_id}/base.png")
    } else {
        format!("translyshot://localhost/{session_id}/base.png")
    }
}

fn close_existing_overlays(app: &AppHandle) -> Vec<tauri::WebviewWindow> {
    let stale: Vec<tauri::WebviewWindow> = app
        .webview_windows()
        .into_iter()
        .filter(|(label, _)| label.starts_with(OVERLAY_LABEL_PREFIX))
        .map(|(_, window)| window)
        .collect();
    for window in &stale {
        // Windows 上 WebviewWindow::destroy() 为异步，先 hide() 防止旧窗口残留在新截图中
        let _ = window.hide();
        let _ = window.destroy();
    }
    stale
}

async fn wait_for_windows_closed(stale: &[tauri::WebviewWindow]) {
    if stale.is_empty() {
        return;
    }
    let deadline = std::time::Instant::now() + OVERLAY_CLOSE_TIMEOUT;
    while std::time::Instant::now() < deadline {
        let still_open = stale.iter().any(|w| w.is_visible().unwrap_or(false));
        if !still_open {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    eprintln!(
        "[Screenshot] 旧覆盖窗未在 {OVERLAY_CLOSE_TIMEOUT:?} 内消失，本次冻结帧可能含残留窗口"
    );
}

pub async fn start(
    app: &AppHandle,
    target_lang: String,
    engine: String,
) -> Result<ScreenshotSessionDto, OcrErrorDto> {
    let stale = close_existing_overlays(app);
    wait_for_windows_closed(&stale).await;
    if !stale.is_empty() {
        tokio::time::sleep(OVERLAY_SETTLE).await;
    }

    let cursor = app
        .cursor_position()
        .map_err(|e| OcrErrorDto::capture_failed(format!("无法获取光标位置: {e}")))?;
    let monitors = app
        .available_monitors()
        .map_err(|e| OcrErrorDto::capture_failed(format!("无法枚举显示器: {e}")))?;
    if monitors.is_empty() {
        return Err(OcrErrorDto::capture_failed("未检测到任何显示器"));
    }

    let rects: Vec<MonitorRect> = monitors
        .iter()
        .map(|m| MonitorRect {
            x: m.position().x,
            y: m.position().y,
            width: m.size().width,
            height: m.size().height,
            scale_factor: m.scale_factor(),
        })
        .collect();

    // 不得用 tao 的 monitor_from_point：其入参单位与 cursor_position() 物理返回值不一致
    let cursor_point = (cursor.x.round() as i32, cursor.y.round() as i32);
    let primary_index = app.primary_monitor().ok().flatten().and_then(|p| {
        let (pp, ps) = (p.position(), p.size());
        rects.iter().position(|r| {
            r.x == pp.x && r.y == pp.y && r.width == ps.width && r.height == ps.height
        })
    });
    let index = find_monitor_for_point(cursor_point, &rects)
        .or(primary_index)
        .unwrap_or(0);
    let monitor = rects[index];

    let capture_rect = monitor;
    let image = tauri::async_runtime::spawn_blocking(move || {
        crate::screencap::capture_monitor(&capture_rect)
    })
    .await
    .map_err(|e| OcrErrorDto::capture_failed(format!("捕获任务异常终止: {e}")))??;

    // macOS Retina 下 tao 0.37.1 的 Monitor::size() 会对物理像素双重缩放，以捕获尺寸为准
    if !is_capture_size_consistent(image.width(), image.height(), monitor.width, monitor.height) {
        eprintln!(
            "[Screenshot] 捕获尺寸 {}x{} 与显示器上报 {}x{} 不一致，已以捕获尺寸为准（macOS Retina 下 tao 的 Monitor::size() 会被双重缩放）",
            image.width(),
            image.height(),
            monitor.width,
            monitor.height
        );
    }
    let (win_w, win_h) = (image.width(), image.height());

    let mut png = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| OcrErrorDto::capture_failed(format!("冻结帧编码 PNG 失败: {e}")))?;

    let session = app.state::<Arc<ScreenshotSession>>().inner().clone();
    let (generation, label, dto) = {
        let mut st = session.lock();
        st.generation = st.generation.wrapping_add(1);
        st.phase = Phase::Selecting;
        st.focused_once = false;
        st.created_at = Some(std::time::Instant::now());
        st.session_id = format!("{:016x}", rand::random::<u64>());
        st.image_url = image_url(&st.session_id);
        st.image_width = win_w;
        st.image_height = win_h;
        st.png = png;
        st.target_lang = target_lang;
        st.engine = engine;
        st.window_label = format!("{OVERLAY_LABEL_PREFIX}{}", st.generation);

        let dto = ScreenshotSessionDto {
            session_id: st.session_id.clone(),
            image_url: st.image_url.clone(),
            image_width: st.image_width,
            image_height: st.image_height,
            generation: st.generation,
            target_lang: st.target_lang.clone(),
            engine: st.engine.clone(),
        };
        (st.generation, st.window_label.clone(), dto)
    };

    let window = match WebviewWindowBuilder::new(
        app,
        &label,
        WebviewUrl::App(std::path::PathBuf::from("/#shot")),
    )
    .decorations(false)
    .resizable(false)
    .shadow(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .focused(true)
    .visible(false)
    .build()
    {
        Ok(window) => window,
        Err(e) => {
            session.lock().release_frame();
            return Err(OcrErrorDto::capture_failed(format!(
                "创建截图覆盖窗失败: {e}"
            )));
        }
    };

    // builder 的 position/inner_size 按逻辑像素折算 DPI，改用物理量 set_position/set_size
    let ready = (|| -> Result<(), String> {
        window
            .set_position(PhysicalPosition::new(monitor.x, monitor.y))
            .map_err(|e| format!("定位截图覆盖窗失败: {e}"))?;
        window
            .set_size(PhysicalSize::new(win_w, win_h))
            .map_err(|e| format!("设置截图覆盖窗尺寸失败: {e}"))?;
        window
            .show()
            .map_err(|e| format!("显示截图覆盖窗失败: {e}"))?;
        let _ = window.set_focus();
        Ok(())
    })();
    if let Err(message) = ready {
        let _ = window.destroy();
        session.lock().release_frame();
        return Err(OcrErrorDto::capture_failed(message));
    }

    let event_window = window.clone();
    window.on_window_event(move |event| handle_window_event(&event_window, event));

    let watchdog_app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(WATCHDOG_TIMEOUT).await;
        let session = watchdog_app
            .state::<Arc<ScreenshotSession>>()
            .inner()
            .clone();
        let still_waiting = {
            let st = session.lock();
            st.generation == generation && st.phase == Phase::Selecting
        };
        if still_waiting {
            cancel(&watchdog_app);
        }
    });

    Ok(dto)
}

pub fn current_generation(app: &AppHandle) -> Option<u32> {
    let session = app.state::<Arc<ScreenshotSession>>().inner().clone();
    let st = session.lock();
    if st.phase == Phase::Idle || st.session_id.is_empty() {
        None
    } else {
        Some(st.generation)
    }
}

pub fn read_session(app: &AppHandle) -> Result<ScreenshotSessionDto, OcrErrorDto> {
    let session = app.state::<Arc<ScreenshotSession>>().inner().clone();
    let st = session.lock();
    if st.phase == Phase::Idle || st.session_id.is_empty() {
        return Err(OcrErrorDto::no_image());
    }
    Ok(ScreenshotSessionDto {
        session_id: st.session_id.clone(),
        image_url: st.image_url.clone(),
        image_width: st.image_width,
        image_height: st.image_height,
        generation: st.generation,
        target_lang: st.target_lang.clone(),
        engine: st.engine.clone(),
    })
}

pub fn recognize_in_region(
    full: &image::RgbaImage,
    region: NormRect,
    target_lang: &str,
) -> Result<Vec<OcrBlockDto>, OcrErrorDto> {
    let clamped = region.clamped_unit();
    let (cx, cy, cw, ch) = clamped.to_pixels_in(full.width(), full.height());
    if cw == 0 || ch == 0 {
        return Err(OcrErrorDto::empty_text());
    }

    let crop = image::imageops::crop_imm(full, cx, cy, cw, ch).to_image();
    let blocks = crate::ocr::recognize_blocks(&crop, target_lang)?;

    Ok(blocks
        .into_iter()
        .map(|mut b| {
            let mapped = clamped.map_from_subrect(&NormRect::new(b.x, b.y, b.w, b.h));
            b.x = mapped.x;
            b.y = mapped.y;
            b.w = mapped.w;
            b.h = mapped.h;
            b
        })
        .collect())
}

pub fn recognize(
    app: &AppHandle,
    rect: NormRect,
    generation: u32,
    target_lang_override: Option<String>,
) -> Result<Vec<OcrBlockDto>, OcrErrorDto> {
    let session = app.state::<Arc<ScreenshotSession>>().inner().clone();

    let (png, target_lang) = {
        let mut st = session.lock();

        if st.phase == Phase::Idle || st.session_id.is_empty() {
            return Err(OcrErrorDto::no_image());
        }
        if st.generation != generation {
            return Err(OcrErrorDto::no_image());
        }

        if let Some(ref lang) = target_lang_override {
            let clean = lang.trim();
            if !clean.is_empty() && transly_core::validate_language_code(clean) {
                st.target_lang = clean.to_string();
            }
        }

        let clamped = rect.clamped_unit();
        if clamped.is_degenerate(st.image_width, st.image_height, MIN_SELECTION_PX) {
            return Ok(Vec::new());
        }

        st.phase = Phase::Result;
        (st.png.clone(), st.target_lang.clone())
    };

    let clamped = rect.clamped_unit();

    let full = image::load_from_memory(&png)
        .map_err(|e| OcrErrorDto::internal(format!("解码冻结帧失败: {e}")))?
        .to_rgba8();

    recognize_in_region(&full, clamped, &target_lang)
}

pub fn cancel(app: &AppHandle) {
    let session = app.state::<Arc<ScreenshotSession>>().inner().clone();
    let label = {
        let mut st = session.lock();
        st.phase = Phase::Idle;
        st.focused_once = false;
        st.created_at = None;
        st.release_frame();
        std::mem::take(&mut st.window_label)
    };
    if !label.is_empty() {
        if let Some(window) = app.get_webview_window(&label) {
            let _ = window.destroy();
        }
    }
}

pub fn frame_for_session(session: &ScreenshotSession, session_id: &str) -> Option<Vec<u8>> {
    let st = session.lock();
    if !session_id.is_empty() && st.session_id == session_id && !st.png.is_empty() {
        Some(st.png.clone())
    } else {
        None
    }
}

fn handle_window_event(window: &tauri::WebviewWindow, event: &tauri::WindowEvent) {
    match event {
        tauri::WindowEvent::Focused(true) => {
            let session = window.state::<Arc<ScreenshotSession>>().inner().clone();
            session.lock().focused_once = true;
        }
        tauri::WindowEvent::Focused(false) => {
            let session = window.state::<Arc<ScreenshotSession>>().inner().clone();
            let should_cancel = {
                let st = session.lock();
                let past_grace = st
                    .created_at
                    .map(|t| t.elapsed() >= FOCUS_GRACE)
                    .unwrap_or(true);
                st.phase == Phase::Selecting && st.focused_once && past_grace
            };
            if should_cancel {
                cancel(window.app_handle());
            }
        }
        tauri::WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            cancel(window.app_handle());
        }
        _ => {}
    }
}
