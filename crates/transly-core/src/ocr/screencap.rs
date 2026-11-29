use serde::{Deserialize, Serialize};

use super::OcrErrorKind;

/// XWayland 兼容层下存在 `WAYLAND_DISPLAY` 但实际渲染在 X11，而 ssh/容器/tmux 环境常不设置 `XDG_SESSION_TYPE`，故优先采信 `XDG_SESSION_TYPE`。
pub fn detect_wayland_session(
    xdg_session_type: Option<&str>,
    wayland_display: Option<&str>,
) -> bool {
    match xdg_session_type {
        Some(t) if !t.trim().is_empty() => t.trim().eq_ignore_ascii_case("wayland"),
        _ => wayland_display
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false),
    }
}

pub fn map_capture_error(raw: &str) -> OcrErrorKind {
    let lower = raw.to_lowercase();

    if lower.contains("permission")
        || lower.contains("not authorized")
        || lower.contains("denied")
        || lower.contains("tcc")
        || lower.contains("screen recording")
    {
        return OcrErrorKind::PermissionDenied;
    }

    if lower.contains("not found")
        || lower.contains("no such file")
        || lower.contains("not installed")
        || lower.contains("missing")
    {
        return OcrErrorKind::ToolMissing;
    }

    if lower.contains("display")
        || lower.contains("connection")
        || lower.contains("wayland")
        || lower.contains("x server")
    {
        return OcrErrorKind::UnsupportedPlatform;
    }

    OcrErrorKind::CaptureFailed
}

/// 允许 ±1px 驱动取整误差，同时拦截 macOS Retina 双重缩放等单位错配。
pub const CAPTURE_SIZE_TOLERANCE: u32 = 1;

pub fn is_capture_size_consistent(
    image_w: u32,
    image_h: u32,
    monitor_w: u32,
    monitor_h: u32,
) -> bool {
    image_w.abs_diff(monitor_w) <= CAPTURE_SIZE_TOLERANCE
        && image_h.abs_diff(monitor_h) <= CAPTURE_SIZE_TOLERANCE
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ScreenshotSessionDto {
    pub session_id: String,
    pub image_url: String,
    pub image_width: u32,
    pub image_height: u32,
    pub generation: u32,
    pub target_lang: String,
    pub engine: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_wayland_session_uses_authoritative_field() {
        assert!(detect_wayland_session(Some("wayland"), None));
        assert!(detect_wayland_session(Some("wayland"), Some("wayland-0")));
        assert!(detect_wayland_session(Some("  Wayland  "), None));

        assert!(
            !detect_wayland_session(Some("x11"), Some("wayland-0")),
            "X11 会话被误判为 Wayland（XWayland 下会无谓禁用功能）"
        );
        assert!(!detect_wayland_session(Some("tty"), None));
    }

    #[test]
    fn test_detect_wayland_session_falls_back_when_field_missing() {
        assert!(detect_wayland_session(None, Some("wayland-0")));
        assert!(detect_wayland_session(Some(""), Some("wayland-1")));
        assert!(detect_wayland_session(Some("   "), Some("wayland-0")));

        assert!(!detect_wayland_session(None, None));
        assert!(!detect_wayland_session(None, Some("")));
        assert!(!detect_wayland_session(Some(""), Some("   ")));
    }

    #[test]
    fn test_map_capture_error_permission() {
        for msg in [
            "screen recording permission not granted",
            "TCC denied",
            "not authorized to capture display",
            "Permission denied",
        ] {
            assert_eq!(
                map_capture_error(msg),
                OcrErrorKind::PermissionDenied,
                "{msg:?} 未按权限映射"
            );
        }
    }

    #[test]
    fn test_map_capture_error_never_returns_internal() {
        for msg in [
            "Failed to copy data",
            "some unknown failure",
            "",
            "GDI BitBlt failed with code 6",
            "XCB GetImage failed",
        ] {
            assert_ne!(
                map_capture_error(msg),
                OcrErrorKind::Internal,
                "{msg:?} 被归成 Internal"
            );
        }
    }

    #[test]
    fn test_map_capture_error_tool_missing() {
        assert_eq!(
            map_capture_error("tesseract: command not found"),
            OcrErrorKind::ToolMissing
        );
        assert_eq!(
            map_capture_error("No such file or directory"),
            OcrErrorKind::ToolMissing
        );
    }

    #[test]
    fn test_map_capture_error_display_connection() {
        assert_eq!(
            map_capture_error("Unable to open X display"),
            OcrErrorKind::UnsupportedPlatform
        );
        assert_eq!(
            map_capture_error("wayland session detected"),
            OcrErrorKind::UnsupportedPlatform
        );
    }

    #[test]
    fn test_map_capture_error_default_is_capture_failed() {
        assert_eq!(
            map_capture_error("BitBlt returned zero"),
            OcrErrorKind::CaptureFailed
        );
    }

    #[test]
    fn test_is_capture_size_consistent_tolerance() {
        assert!(is_capture_size_consistent(1920, 1080, 1920, 1080));
        assert!(is_capture_size_consistent(1921, 1079, 1920, 1080));
        assert!(is_capture_size_consistent(1919, 1081, 1920, 1080));
        assert!(!is_capture_size_consistent(1922, 1080, 1920, 1080));
        assert!(!is_capture_size_consistent(1920, 1082, 1920, 1080));
        assert!(!is_capture_size_consistent(1918, 1078, 1920, 1080));

        assert!(!is_capture_size_consistent(3840, 2160, 7680, 4320));
        assert!(!is_capture_size_consistent(7680, 4320, 3840, 2160));

        assert!(!is_capture_size_consistent(1920, 2160, 1920, 1080));
    }

    #[test]
    fn test_screenshot_session_dto_serialization() {
        let dto = ScreenshotSessionDto {
            session_id: "abc123".to_string(),
            image_url: "translyshot://localhost/abc123/base.png".to_string(),
            image_width: 3840,
            image_height: 2160,
            generation: 1,
            target_lang: "zh-CN".to_string(),
            engine: "google".to_string(),
        };
        let json = serde_json::to_string(&dto).unwrap();
        assert!(json.contains(r#""session_id":"abc123""#));
        assert!(json.contains(r#""image_width":3840"#));
        assert!(json.contains("image_url"));
        assert!(json.contains("target_lang"));
    }
}
