//! Linux OCR：通过 stdin/stdout 管道调用 `tesseract` 子进程（纯 Rust `ocrs` 不支持中日韩）。
//!
//! `tesseract` 的输出格式参数 `tsv` 必须置于所有选项之后，否则会被当作输入文件名且不报错。

use std::io::Write;
use std::process::{Command, Stdio};

use transly_core::{parse_tesseract_tsv, tesseract_lang_arg, OcrErrorDto, OcrErrorKind, PixelBox};

const INSTALL_HINT: &str =
    "请安装 tesseract 及其语言包：sudo apt-get install -y tesseract-ocr tesseract-ocr-chi-sim";

pub fn recognize_words(
    image: &image::RgbaImage,
    target_lang: &str,
) -> Result<Vec<PixelBox>, OcrErrorDto> {
    let mut png = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| OcrErrorDto::internal(format!("OCR 输入图编码 PNG 失败: {e}")))?;

    let mut child = Command::new("tesseract")
        .args(["-", "-", "-l", tesseract_lang_arg(target_lang), "tsv"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                OcrErrorDto::tool_missing("tesseract", INSTALL_HINT)
            } else {
                OcrErrorDto::new(
                    OcrErrorKind::ToolMissing,
                    format!("无法启动 tesseract 子进程: {e}"),
                )
            }
        })?;

    // 必须先写完并关闭 stdin 再等待输出，避免管道缓冲满导致父子进程互锁
    {
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| OcrErrorDto::internal("无法获取 tesseract stdin"))?;
        stdin
            .write_all(&png)
            .map_err(|e| OcrErrorDto::internal(format!("向 tesseract 写入图像失败: {e}")))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|e| OcrErrorDto::internal(format!("等待 tesseract 退出失败: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let code = output.status.code().unwrap_or(-1);
        if stderr.contains("Failed loading language") || stderr.contains("Could not initialize") {
            return Err(OcrErrorDto::no_language_pack());
        }
        return Err(OcrErrorDto::new(
            OcrErrorKind::ToolMissing,
            format!("tesseract 以退出码 {code} 失败: {}", stderr.trim()),
        ));
    }

    let tsv = String::from_utf8_lossy(&output.stdout);
    parse_tesseract_tsv(&tsv)
        .map_err(|e| OcrErrorDto::internal(format!("解析 tesseract TSV 失败: {e}")))
}
