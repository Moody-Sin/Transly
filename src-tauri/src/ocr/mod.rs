#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub use windows::recognize_words;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::recognize_words;

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod linux;
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub use linux::recognize_words;

use transly_core::{words_to_blocks, OcrBlockDto, OcrErrorDto};

pub fn recognize_blocks(
    image: &image::RgbaImage,
    target_lang: &str,
) -> Result<Vec<OcrBlockDto>, OcrErrorDto> {
    let words = recognize_words(image, target_lang)?;
    if words.is_empty() {
        return Err(OcrErrorDto::empty_text());
    }
    let blocks = words_to_blocks(&words, image.width(), image.height());
    if blocks.is_empty() {
        return Err(OcrErrorDto::empty_text());
    }
    Ok(blocks)
}

pub fn blocks_to_text(blocks: &[OcrBlockDto]) -> String {
    blocks
        .iter()
        .map(|b| b.text.trim())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// 平台剪贴板读取在主线程可能死锁且 OCR 阻塞，整体下沉到阻塞线程池。
pub async fn recognize_clipboard_image(
    app: &tauri::AppHandle,
    target_lang: &str,
) -> Result<String, OcrErrorDto> {
    use tauri_plugin_clipboard_manager::ClipboardExt;

    let app_handle = app.clone();
    let target_lang = target_lang.to_string();

    tauri::async_runtime::spawn_blocking(move || {
        let img = app_handle
            .clipboard()
            .read_image()
            .map_err(|_| OcrErrorDto::no_image())?;

        let width = img.width();
        let height = img.height();
        if width == 0 || height == 0 {
            return Err(OcrErrorDto::no_image());
        }

        // 须在拷贝像素前校验尺寸上限，防止超大剪贴板位图导致内存溢出
        if !transly_core::is_within_ocr_pixel_budget(width, height) {
            return Err(OcrErrorDto::too_large());
        }

        let rgba = image::RgbaImage::from_raw(width, height, img.rgba().to_vec())
            .ok_or_else(|| OcrErrorDto::internal("解析剪贴板图像像素矩阵失败"))?;

        let blocks = recognize_blocks(&rgba, &target_lang)?;
        Ok(blocks_to_text(&blocks))
    })
    .await
    .map_err(|e| OcrErrorDto::internal(format!("异步任务调度异常: {e}")))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(text: &str) -> OcrBlockDto {
        OcrBlockDto {
            index: 0,
            text: text.to_string(),
            x: 0.0,
            y: 0.0,
            w: 0.1,
            h: 0.1,
            line_count: 1,
            confidence: None,
        }
    }

    #[test]
    fn test_blocks_to_text_joins_in_order_and_skips_blank() {
        let blocks = vec![block("first"), block("   "), block("second")];
        assert_eq!(blocks_to_text(&blocks), "first\nsecond");
        assert_eq!(blocks_to_text(&[]), "");
    }
}
