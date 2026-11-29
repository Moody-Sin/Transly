//! Windows 屏幕捕获：使用 GDI `BitBlt`。
//!
//! 受保护窗口（DRM / `WDA_EXCLUDEFROMCAPTURE`）下 GDI 返回壁纸或纯色，WGC 返回零帧；均属 OS 层封锁。

use transly_core::{bgrx_to_rgba_in_place, MonitorRect, OcrErrorDto};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits,
    GetWindowDC, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};

struct ScreenDc(HDC);

impl Drop for ScreenDc {
    fn drop(&mut self) {
        unsafe {
            ReleaseDC(None, self.0);
        }
    }
}

struct MemDc(HDC);

impl Drop for MemDc {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.0);
        }
    }
}

struct GdiBitmap(HBITMAP);

impl Drop for GdiBitmap {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(HGDIOBJ(self.0 .0));
        }
    }
}

/// Windows GDI 要求删除位图前先将原对象选回 DC（`Drop` 先于字段析构执行）。
struct SelectedBitmap {
    dc: HDC,
    bitmap: GdiBitmap,
    previous: HGDIOBJ,
}

impl Drop for SelectedBitmap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
        }
    }
}

pub fn capture_monitor(monitor: &MonitorRect) -> Result<image::RgbaImage, OcrErrorDto> {
    let width = i32::try_from(monitor.width)
        .map_err(|_| OcrErrorDto::capture_failed("显示器宽度超出 GDI 可表示范围"))?;
    let height = i32::try_from(monitor.height)
        .map_err(|_| OcrErrorDto::capture_failed("显示器高度超出 GDI 可表示范围"))?;
    if width <= 0 || height <= 0 {
        return Err(OcrErrorDto::capture_failed("显示器尺寸为零，无法捕获"));
    }

    // SAFETY：所有 GDI 句柄均由 RAII guard 托管，像素缓冲区在 GetDIBits 返回前始终存活
    unsafe {
        // GetWindowDC(None) 返回虚拟桌面全屏 DC，副屏坐标可为负
        let screen = ScreenDc(GetWindowDC(None));
        if screen.0.is_invalid() {
            return Err(OcrErrorDto::capture_failed(
                "GDI GetWindowDC 未能取得屏幕设备上下文",
            ));
        }

        let mem = MemDc(CreateCompatibleDC(Some(screen.0)));
        if mem.0.is_invalid() {
            return Err(OcrErrorDto::capture_failed("GDI CreateCompatibleDC 失败"));
        }

        let hbitmap = CreateCompatibleBitmap(screen.0, width, height);
        if hbitmap.is_invalid() {
            return Err(OcrErrorDto::capture_failed(
                "GDI CreateCompatibleBitmap 失败（可能显存不足）",
            ));
        }
        let bitmap = GdiBitmap(hbitmap);
        let selected = SelectedBitmap {
            dc: mem.0,
            bitmap,
            previous: SelectObject(mem.0, HGDIOBJ(hbitmap.0)),
        };

        // hdcsrc 必须是 Some(screen.0)：传 None 会被当成 NULL 源 DC，拿不到屏幕内容
        BitBlt(
            mem.0,
            0,
            0,
            width,
            height,
            Some(screen.0),
            monitor.x,
            monitor.y,
            SRCCOPY,
        )
        .map_err(|e| OcrErrorDto::capture_failed(format!("GDI BitBlt 失败: {e}")))?;

        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // 负高度表示自上而下扫描存储（正值会导致图像上下颠倒）
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut buf = vec![0u8; width as usize * height as usize * 4];
        let copied = GetDIBits(
            mem.0,
            selected.bitmap.0,
            0,
            height as u32,
            Some(buf.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        if copied != height {
            return Err(OcrErrorDto::capture_failed(format!(
                "GDI GetDIBits 仅复制了 {copied}/{height} 行扫描线"
            )));
        }

        // GDI 屏幕捕获的 BGRA32 第 4 字节恒为 0，必须改写为不透明 alpha
        bgrx_to_rgba_in_place(&mut buf);

        image::RgbaImage::from_raw(width as u32, height as u32, buf)
            .ok_or_else(|| OcrErrorDto::capture_failed("构建冻结帧内存位图失败"))
    }
}
