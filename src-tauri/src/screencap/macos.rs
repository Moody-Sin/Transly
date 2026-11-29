//! macOS 屏幕捕获：使用 CoreGraphics `CGDisplayCreateImage`。
//!
//! 需先调用 `CGPreflightScreenCaptureAccess` 触发系统授权检查；
//! 授权后未重启或显示器休眠时 `CGDisplayCreateImage` 返回 `None`（非空白图）。

use objc2::rc::autoreleasepool;
// `CGDisplayCreateImage` 已标记 deprecated（Apple 建议改用 ScreenCaptureKit），保留以维持当前最小依赖
#[allow(deprecated)]
use objc2_core_graphics::{
    CGDataProvider, CGDirectDisplayID, CGDisplayBounds, CGDisplayCreateImage, CGDisplayPixelsHigh,
    CGDisplayPixelsWide, CGError, CGGetActiveDisplayList, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo, CGMainDisplayID, CGPreflightScreenCaptureAccess,
    CGRequestScreenCaptureAccess,
};
use transly_core::{bgrx_to_rgba_in_place, is_capture_size_consistent, MonitorRect, OcrErrorDto};

const MAX_DISPLAYS: usize = 32;

pub fn capture_monitor(monitor: &MonitorRect) -> Result<image::RgbaImage, OcrErrorDto> {
    if !CGPreflightScreenCaptureAccess() {
        // 预检失败即触发系统授权引导；用户拒绝后再次触发不会重复弹窗
        let _ = CGRequestScreenCaptureAccess();
        return Err(OcrErrorDto::permission_denied());
    }

    let display = resolve_display_id(monitor);

    // 后台线程必须包裹 autoreleasepool，防止 Objective-C 对象泄漏
    autoreleasepool(|_| {
        #[allow(deprecated)]
        let image = CGDisplayCreateImage(display).ok_or_else(OcrErrorDto::permission_denied)?;
        decode_image(&image)
    })
}

/// 按原点与像素尺寸匹配 `CGDirectDisplayID`，尺寸不符时回退仅匹配原点或主显示器。
fn resolve_display_id(monitor: &MonitorRect) -> CGDirectDisplayID {
    let mut displays = [0 as CGDirectDisplayID; MAX_DISPLAYS];
    let mut count: u32 = 0;
    // SAFETY：两个出参指针指向栈上有效内存，生命周期覆盖本次调用
    let err =
        unsafe { CGGetActiveDisplayList(displays.len() as u32, displays.as_mut_ptr(), &mut count) };
    if err != CGError::Success {
        return CGMainDisplayID();
    }

    let listed = (count as usize).min(MAX_DISPLAYS);
    let scale = if monitor.scale_factor > 0.0 {
        monitor.scale_factor
    } else {
        1.0
    };

    let mut origin_only = None;
    for &id in &displays[..listed] {
        // CGDisplayBounds 返回逻辑点坐标，乘 scale 得物理量以对齐 tao Monitor::position()
        let bounds = CGDisplayBounds(id);
        let origin_x = (bounds.origin.x * scale).round() as i32;
        let origin_y = (bounds.origin.y * scale).round() as i32;
        if origin_x != monitor.x || origin_y != monitor.y {
            continue;
        }

        // CGDisplayPixelsWide/High 已是物理像素，无需再乘 scale
        if is_capture_size_consistent(
            CGDisplayPixelsWide(id) as u32,
            CGDisplayPixelsHigh(id) as u32,
            monitor.width,
            monitor.height,
        ) {
            return id;
        }
        if origin_only.is_none() {
            origin_only = Some(id);
        }
    }

    origin_only.unwrap_or_else(|| CGMainDisplayID())
}

/// `objc2-core-graphics` 未暴露 `CGBitmapContextCreate`，通过 `CGDataProvider` 读取像素。
fn decode_image(image: &CGImage) -> Result<image::RgbaImage, OcrErrorDto> {
    let width = CGImage::width(Some(image));
    let height = CGImage::height(Some(image));
    if width == 0 || height == 0 {
        return Err(OcrErrorDto::capture_failed("CGImage 尺寸为零"));
    }

    let bits_per_pixel = CGImage::bits_per_pixel(Some(image));
    if bits_per_pixel != 32 {
        return Err(OcrErrorDto::capture_failed(format!(
            "不支持的 CGImage 位深 {bits_per_pixel}（本实现仅支持每像素 32 位）"
        )));
    }

    let row_bytes = width
        .checked_mul(4)
        .ok_or_else(|| OcrErrorDto::capture_failed("CGImage 尺寸溢出"))?;
    let stride = CGImage::bytes_per_row(Some(image));
    if stride < row_bytes {
        return Err(OcrErrorDto::capture_failed(format!(
            "CGImage 行跨距 {stride} 小于一行像素所需 {row_bytes}"
        )));
    }

    let provider = CGImage::data_provider(Some(image))
        .ok_or_else(|| OcrErrorDto::capture_failed("CGImage 没有可用的像素数据提供者"))?;
    let data = CGDataProvider::data(Some(&provider))
        .ok_or_else(|| OcrErrorDto::capture_failed("CGDataProviderCopyData 未返回数据"))?;

    let len = data.length() as usize;
    let ptr = data.byte_ptr();
    if ptr.is_null() || len == 0 {
        return Err(OcrErrorDto::capture_failed("CGImage 像素数据为空"));
    }

    let mut rgba = vec![0u8; row_bytes * height];
    // byte_ptr 仅在 data 存活期内有效，逐行拷贝同时去除 stride 对齐填充
    for y in 0..height {
        let src = y * stride;
        if src + row_bytes > len {
            return Err(OcrErrorDto::capture_failed(format!(
                "CGImage 像素数据长度不足（行 {y} 需要 {} 字节，实有 {len}）",
                src + row_bytes
            )));
        }
        let dst = y * row_bytes;
        // SAFETY：已校验 src + row_bytes <= len 且 ptr 在 data 存活期内有效，源与目标切片无重叠
        let row = unsafe { std::slice::from_raw_parts(ptr.add(src), row_bytes) };
        rgba[dst..dst + row_bytes].copy_from_slice(row);
    }

    let order = CGImage::byte_order_info(Some(image));
    let alpha = CGImage::alpha_info(Some(image));

    // 屏幕捕获常见为小端 BGRX（Little | *First）或大端 RGBA（Big/Default | *Last）；不识别的布局直接拒绝以防红蓝反色
    let little_endian_first = order == CGImageByteOrderInfo::Order32Little
        && (alpha == CGImageAlphaInfo::First
            || alpha == CGImageAlphaInfo::PremultipliedFirst
            || alpha == CGImageAlphaInfo::NoneSkipFirst);
    let big_endian_last = (order == CGImageByteOrderInfo::Order32Big
        || order == CGImageByteOrderInfo::OrderDefault)
        && (alpha == CGImageAlphaInfo::Last
            || alpha == CGImageAlphaInfo::PremultipliedLast
            || alpha == CGImageAlphaInfo::NoneSkipLast
            || alpha == CGImageAlphaInfo::None);

    if little_endian_first {
        bgrx_to_rgba_in_place(&mut rgba);
    } else if big_endian_last {
        // 补全不透明 alpha，避免预乘或填充 0 导致透明图
        for chunk in rgba.as_chunks_mut::<4>().0 {
            chunk[3] = 255;
        }
    } else {
        return Err(OcrErrorDto::capture_failed(format!(
            "不支持的 CGImage 像素布局（byte order {} / alpha info {}）",
            order.0, alpha.0
        )));
    }

    image::RgbaImage::from_raw(width as u32, height as u32, rgba)
        .ok_or_else(|| OcrErrorDto::capture_failed("构建冻结帧内存位图失败"))
}
