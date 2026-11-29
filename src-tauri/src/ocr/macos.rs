//! macOS OCR：使用 Vision (`VNRecognizeTextRequest`)。
//!
//! - Vision 的 `boundingBox()` 原点在左下且 y 向上，需翻转为左上原点。
//! - Vision 语言代码为 BCP-47（如 `zh-Hans`），不接受 Windows 的 `"system"`。
//! - 后台线程调用须包裹 `autoreleasepool`，避免 Objective-C 对象泄漏。

use objc2::rc::autoreleasepool;
use objc2::runtime::AnyObject;
use objc2::AllocAnyThread;
use objc2_foundation::{NSArray, NSDictionary, NSString};
use objc2_vision::{
    VNImageOption, VNImageRequestHandler, VNRecognizeTextRequest, VNRequest,
    VNRequestTextRecognitionLevel,
};
use transly_core::{is_within_ocr_pixel_budget, OcrErrorDto, PixelBox};

fn vision_languages(target_lang: &str) -> Vec<&'static str> {
    let clean = target_lang.trim().to_lowercase();
    if clean.starts_with("ja") {
        vec!["ja", "en-US"]
    } else if clean.starts_with("ko") {
        vec!["ko", "en-US"]
    } else {
        // 始终同时加载中英模型以支持中英混排或双向截图识别
        vec!["zh-Hans", "zh-Hant", "en-US"]
    }
}

pub fn recognize_words(
    image: &image::RgbaImage,
    target_lang: &str,
) -> Result<Vec<PixelBox>, OcrErrorDto> {
    let width = image.width();
    let height = image.height();
    if width == 0 || height == 0 {
        return Err(OcrErrorDto::no_image());
    }
    if !is_within_ocr_pixel_budget(width, height) {
        return Err(OcrErrorDto::too_large());
    }

    let rgba = image.as_raw().clone();
    let languages = vision_languages(target_lang);

    autoreleasepool(|_| recognize_inner(&rgba, width, height, &languages))
}

fn recognize_inner(
    rgba: &[u8],
    width: u32,
    height: u32,
    languages: &[&'static str],
) -> Result<Vec<PixelBox>, OcrErrorDto> {
    let cg_image = build_cg_image(rgba, width, height)?;

    let request = VNRecognizeTextRequest::new();
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    request.setUsesLanguageCorrection(true);

    let ns_languages: Vec<objc2::rc::Retained<NSString>> =
        languages.iter().map(|l| NSString::from_str(l)).collect();
    let lang_array = NSArray::from_retained_slice(&ns_languages);
    request.setRecognitionLanguages(&lang_array);

    let request_ref: &VNRequest = &request;
    let requests = NSArray::from_slice(&[request_ref]);

    let options: objc2::rc::Retained<NSDictionary<VNImageOption, AnyObject>> = NSDictionary::new();
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(
            VNImageRequestHandler::alloc(),
            &cg_image,
            &options,
        )
    };

    handler
        .performRequests_error(&requests)
        .map_err(|e| OcrErrorDto::internal(format!("Vision 识别请求失败: {e}")))?;

    let Some(results) = request.results() else {
        return Ok(Vec::new());
    };

    let mut words = Vec::new();
    for observation in results.iter() {
        let candidates = observation.topCandidates(1);
        let Some(best) = candidates.firstObject() else {
            continue;
        };
        let text = best.string().to_string();
        if text.trim().is_empty() {
            continue;
        }

        let bbox = unsafe { observation.boundingBox() };
        let nx = bbox.origin.x as f32;
        let ny = bbox.origin.y as f32;
        let nw = bbox.size.width as f32;
        let nh = bbox.size.height as f32;

        let y_top = 1.0 - ny - nh;
        words.push(PixelBox::new(
            (nx.max(0.0) * width as f32) as u32,
            (y_top.max(0.0) * height as f32) as u32,
            (nw.max(0.0) * width as f32) as u32,
            (nh.max(0.0) * height as f32) as u32,
            text,
        ));
    }

    Ok(words)
}

fn build_cg_image(
    rgba: &[u8],
    width: u32,
    height: u32,
) -> Result<objc2_core_foundation::CFRetained<objc2_core_graphics::CGImage>, OcrErrorDto> {
    use objc2_core_foundation::CFData;
    use objc2_core_graphics::{
        CGBitmapInfo, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo,
    };

    let data = CFData::from_bytes(rgba);
    let provider = CGDataProvider::with_cf_data(Some(&data))
        .ok_or_else(|| OcrErrorDto::internal("构造 CGDataProvider 失败"))?;

    let color_space = CGColorSpace::new_device_rgb()
        .ok_or_else(|| OcrErrorDto::internal("构造 CGColorSpace 失败"))?;

    // RGBA8 内存序（R,G,B,A）在小端 32 位下对应 ByteOrder32Big | AlphaLast
    let bitmap_info = CGBitmapInfo(CGImageByteOrderInfo::Order32Big.0 | CGImageAlphaInfo::Last.0);

    // SAFETY: data 与 provider 存活至 CGImage::new 返回。
    let image = unsafe {
        CGImage::new(
            width as usize,
            height as usize,
            8,
            32,
            width as usize * 4,
            Some(&color_space),
            bitmap_info,
            Some(&provider),
            std::ptr::null(),
            false,
            objc2_core_graphics::CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
    .ok_or_else(|| OcrErrorDto::internal("构造 CGImage 失败"))?;

    Ok(image)
}
