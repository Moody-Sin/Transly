use serde::{Deserialize, Serialize};

pub mod blocks;
pub mod geom;
pub mod screencap;
pub mod tsv;

pub use blocks::{
    filter_blocks, merge_lines_into_paragraphs, merge_words_into_lines, plan_block_batches,
    words_to_blocks, OcrBlockDto, PixelBox, LINE_MERGE_MAX_X_GAP_RATIO,
    LINE_MERGE_Y_TOLERANCE_RATIO, MIN_BLOCK_CONFIDENCE, PARAGRAPH_MAX_GAP_RATIO,
    PARAGRAPH_MIN_X_OVERLAP,
};
pub use geom::{find_monitor_for_point, MonitorRect, NormRect};
pub use screencap::{
    detect_wayland_session, is_capture_size_consistent, map_capture_error, ScreenshotSessionDto,
    CAPTURE_SIZE_TOLERANCE,
};
pub use tsv::{parse_tesseract_tsv, tesseract_lang_arg, OcrTsvError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum OcrErrorKind {
    NoImage,
    NoLanguagePack,
    EmptyText,
    UnsupportedPlatform,
    ToolMissing,
    CaptureFailed,
    PermissionDenied,
    TooLarge,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct OcrErrorDto {
    pub kind: OcrErrorKind,
    pub message: String,
}

impl OcrErrorDto {
    pub fn new(kind: OcrErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    pub fn no_image() -> Self {
        Self::new(OcrErrorKind::NoImage, "剪贴板中无有效图片数据")
    }

    pub fn empty_text() -> Self {
        Self::new(OcrErrorKind::EmptyText, "未能从图片中识别到有效文字")
    }

    pub fn no_language_pack() -> Self {
        Self::new(
            OcrErrorKind::NoLanguagePack,
            "系统未安装对应 OCR 语言包组件",
        )
    }

    pub fn unsupported_platform() -> Self {
        #[cfg(target_os = "linux")]
        let msg = "当前 Linux 会话不支持屏幕捕获（Wayland 下无法保证覆盖窗置顶），请改用『识别剪贴板图片』";
        #[cfg(not(target_os = "linux"))]
        let msg = "当前操作系统暂未支持平台原生 OCR";

        Self::new(OcrErrorKind::UnsupportedPlatform, msg)
    }

    pub fn wayland_unsupported() -> Self {
        Self::wayland_unsupported_with_desktop(None)
    }

    pub fn wayland_unsupported_with_desktop(desktop: Option<&str>) -> Self {
        let msg = match desktop.map(|s| s.trim()).filter(|s| !s.is_empty()) {
            Some(d) => format!(
                "当前运行于 Wayland 会话 ({d})，系统限制应用直接捕获屏幕画面与覆盖窗强制置顶。请登录 X11/Xorg 会话，或改用「识别剪贴板图片」"
            ),
            None => {
                "Wayland 会话下不支持框选截图（无法保证覆盖窗置顶）。请登录 X11 会话，或改用「识别剪贴板图片」".to_string()
            }
        };
        Self::new(OcrErrorKind::UnsupportedPlatform, msg)
    }

    pub fn tool_missing(tool: &str, hint: impl Into<String>) -> Self {
        Self::new(
            OcrErrorKind::ToolMissing,
            format!("未找到 {tool}，{}", hint.into()),
        )
    }

    pub fn capture_failed(msg: impl Into<String>) -> Self {
        Self::new(OcrErrorKind::CaptureFailed, msg)
    }

    /// macOS TCC 权限在进程存活期内不会重新生效，授权后须重启应用。
    pub fn permission_denied() -> Self {
        Self::new(
            OcrErrorKind::PermissionDenied,
            "未授予屏幕录制权限。请在「系统设置 → 隐私与安全性 → 屏幕录制」中允许 Transly，授权后需重启应用",
        )
    }

    pub fn too_large() -> Self {
        Self::new(OcrErrorKind::TooLarge, "所选区域过大，请缩小范围后重试")
    }

    pub fn internal(msg: impl Into<String>) -> Self {
        Self::new(OcrErrorKind::Internal, msg)
    }
}

pub fn build_candidate_languages(target_lang: &str) -> Vec<&'static str> {
    let clean = target_lang.trim().to_lowercase();
    let is_target_zh = clean == "zh"
        || clean == "zh-cn"
        || clean == "zh-hans"
        || clean == "zh-tw"
        || clean == "zh-hant";

    let mut list = Vec::with_capacity(6);
    if clean.starts_with("ja") {
        for cand in ["ja-JP", "zh-Hans-CN", "zh-CN", "system", "en-US"] {
            if !list.contains(&cand) {
                list.push(cand);
            }
        }
    } else if clean.starts_with("ko") {
        for cand in ["ko-KR", "zh-Hans-CN", "zh-CN", "system", "en-US"] {
            if !list.contains(&cand) {
                list.push(cand);
            }
        }
    } else if is_target_zh {
        for cand in ["en-US", "system", "zh-Hans-CN", "zh-CN"] {
            if !list.contains(&cand) {
                list.push(cand);
            }
        }
    } else {
        for cand in ["zh-Hans-CN", "zh-CN", "system", "en-US"] {
            if !list.contains(&cand) {
                list.push(cand);
            }
        }
    }
    list
}

pub fn rgba_to_bgra_in_place(buf: &mut [u8]) {
    for chunk in buf.as_chunks_mut::<4>().0 {
        chunk.swap(0, 2);
    }
}

/// Linux xcb `GetImage`、Windows GDI `GetDIBits`、macOS `CGDisplayCreateImage` 返回的均为低位在前 BGRX，第 4 字节为填充或非独立透明度，需重排并置为 255。
pub fn bgrx_to_rgba_in_place(buf: &mut [u8]) {
    for chunk in buf.as_chunks_mut::<4>().0 {
        chunk.swap(0, 2);
        chunk[3] = 255;
    }
}

/// 限制剪贴板位图最大像素数，防止恶意或超大位图在拷贝时耗尽内存。
pub const MAX_OCR_SOURCE_PIXELS: u64 = 40_000_000;

pub fn is_within_ocr_pixel_budget(w: u32, h: u32) -> bool {
    u64::from(w) * u64::from(h) <= MAX_OCR_SOURCE_PIXELS
}

pub fn clamp_dimensions(w: u32, h: u32, max_dim: u32) -> (u32, u32) {
    let max_side = w.max(h);
    if max_side <= max_dim || max_side == 0 {
        return (w, h);
    }
    let scale = max_dim as f64 / max_side as f64;
    let nw = ((w as f64 * scale).round() as u32).max(1);
    let nh = ((h as f64 * scale).round() as u32).max(1);
    (nw, nh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ocr_error_dto_serialization() {
        let err = OcrErrorDto {
            kind: OcrErrorKind::NoImage,
            message: "剪贴板中无有效图片".to_string(),
        };
        let json = serde_json::to_string(&err).unwrap();
        assert!(json.contains(r#""kind":"no_image""#));
        assert!(json.contains(r#""message":"剪贴板中无有效图片""#));
    }

    #[test]
    fn test_ocr_error_dto_constructors() {
        let empty_err = OcrErrorDto::empty_text();
        assert_eq!(empty_err.kind, OcrErrorKind::EmptyText);

        let no_pack_err = OcrErrorDto::no_language_pack();
        assert_eq!(no_pack_err.kind, OcrErrorKind::NoLanguagePack);

        let unsupp_err = OcrErrorDto::unsupported_platform();
        assert_eq!(unsupp_err.kind, OcrErrorKind::UnsupportedPlatform);
    }

    #[test]
    fn test_build_candidate_languages_zh_cn() {
        let candidates = build_candidate_languages("zh-CN");
        assert_eq!(candidates, vec!["en-US", "system", "zh-Hans-CN", "zh-CN"]);
    }

    #[test]
    fn test_build_candidate_languages_non_zh() {
        let candidates = build_candidate_languages("en");
        assert_eq!(candidates, vec!["zh-Hans-CN", "zh-CN", "system", "en-US"]);
    }

    #[test]
    fn test_build_candidate_languages_ja() {
        let candidates = build_candidate_languages("ja");
        assert_eq!(
            candidates,
            vec!["ja-JP", "zh-Hans-CN", "zh-CN", "system", "en-US"]
        );
    }

    #[test]
    fn test_build_candidate_languages_ko() {
        let candidates = build_candidate_languages("ko");
        assert_eq!(
            candidates,
            vec!["ko-KR", "zh-Hans-CN", "zh-CN", "system", "en-US"]
        );
    }

    #[test]
    fn test_rgba_to_bgra_in_place_swizzle() {
        let mut buf = vec![10, 20, 30, 255, 40, 50, 60, 200];
        rgba_to_bgra_in_place(&mut buf);
        assert_eq!(buf, vec![30, 20, 10, 255, 60, 50, 40, 200]);
    }

    #[test]
    fn test_bgrx_to_rgba_in_place_swizzle() {
        let mut buf = vec![10, 20, 30, 0, 40, 50, 60, 0];
        bgrx_to_rgba_in_place(&mut buf);
        assert_eq!(
            buf,
            vec![30, 20, 10, 255, 60, 50, 40, 255],
            "B/R 未交换或填充字节未改写为不透明 alpha"
        );
        let mut tail = vec![1, 2, 3, 0, 9, 9];
        bgrx_to_rgba_in_place(&mut tail);
        assert_eq!(tail, vec![3, 2, 1, 255, 9, 9]);
    }

    #[test]
    fn test_clamp_dimensions_under_limit() {
        assert_eq!(clamp_dimensions(800, 600, 2600), (800, 600));
    }

    #[test]
    fn test_clamp_dimensions_exceeding_limit() {
        let (nw, nh) = clamp_dimensions(5200, 2600, 2600);
        assert_eq!(nw, 2600);
        assert_eq!(nh, 1300);
    }

    #[test]
    fn test_ocr_pixel_budget_rejects_oversized_bitmap() {
        assert!(is_within_ocr_pixel_budget(800, 600));
        assert!(is_within_ocr_pixel_budget(4000, 4000));
        assert!(is_within_ocr_pixel_budget(6324, 6324));

        assert!(!is_within_ocr_pixel_budget(20_000, 20_000));
        assert!(!is_within_ocr_pixel_budget(100_000, 100_000));
        assert!(!is_within_ocr_pixel_budget(1, 50_000_000));
    }
}
