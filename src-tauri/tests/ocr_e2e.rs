//! 仅在 Linux（tesseract）上运行；Windows/macOS 依赖系统 API 且 CI 未必预装语言包。

#![cfg(all(not(target_os = "windows"), not(target_os = "macos")))]

use image::{Rgba, RgbaImage};

fn draw_text(img: &mut RgbaImage, x: u32, y: u32, text: &str, scale: u32) {
    let glyph = |c: char| -> [&'static str; 9] {
        match c {
            'A' => [
                "0111110", "1000001", "1000001", "1111111", "1000001", "1000001", "1000001",
                "1000001", "1000001",
            ],
            'B' => [
                "1111110", "1000001", "1000001", "1111110", "1000001", "1000001", "1000001",
                "1000001", "1111110",
            ],
            'C' => [
                "0111111", "1000000", "1000000", "1000000", "1000000", "1000000", "1000000",
                "1000000", "0111111",
            ],
            'D' => [
                "1111110", "1000001", "1000001", "1000001", "1000001", "1000001", "1000001",
                "1000001", "1111110",
            ],
            'E' => [
                "1111111", "1000000", "1000000", "1000000", "1111110", "1000000", "1000000",
                "1000000", "1111111",
            ],
            'H' => [
                "1000001", "1000001", "1000001", "1000001", "1111111", "1000001", "1000001",
                "1000001", "1000001",
            ],
            'L' => [
                "1000000", "1000000", "1000000", "1000000", "1000000", "1000000", "1000000",
                "1000000", "1111111",
            ],
            'O' => [
                "0111110", "1000001", "1000001", "1000001", "1000001", "1000001", "1000001",
                "1000001", "0111110",
            ],
            'R' => [
                "1111110", "1000001", "1000001", "1000001", "1111110", "1000100", "1000010",
                "1000001", "1000001",
            ],
            'W' => [
                "1000001", "1000001", "1000001", "1001001", "1001001", "0101010", "0101010",
                "0010100", "0010100",
            ],
            _ => ["0000000"; 9],
        }
    };
    let black = Rgba([0, 0, 0, 255]);
    let mut cx = x;
    for ch in text.chars() {
        for (ry, row) in glyph(ch).iter().enumerate() {
            for (rx, bit) in row.chars().enumerate() {
                if bit != '1' {
                    continue;
                }
                for sy in 0..scale {
                    for sx in 0..scale {
                        let px = cx + rx as u32 * scale + sx;
                        let py = y + ry as u32 * scale + sy;
                        if px < img.width() && py < img.height() {
                            img.put_pixel(px, py, black);
                        }
                    }
                }
            }
        }
        cx += 9 * scale;
    }
}

#[test]
fn test_recognize_blocks_places_text_in_correct_quadrants() {
    let mut img = RgbaImage::from_pixel(1000, 600, Rgba([255, 255, 255, 255]));
    draw_text(&mut img, 40, 40, "HELLO", 3);
    draw_text(&mut img, 640, 440, "WORLD", 3);

    let blocks = src_tauri::ocr::recognize_blocks(&img, "en")
        .expect("OCR 应识别出文字（需本机装 tesseract + eng 语言包）");

    assert!(!blocks.is_empty(), "应至少识别出一个块");

    let upper = blocks
        .iter()
        .find(|b| b.text.to_uppercase().contains("HEL"))
        .unwrap_or_else(|| panic!("未识别到左上角文字，实际块: {blocks:?}"));
    assert!(
        upper.x < 0.4 && upper.y < 0.4,
        "左上角文字必须落在左上象限，实际 x={} y={}（坐标轴搞反或分母用错）",
        upper.x,
        upper.y
    );

    let lower = blocks
        .iter()
        .find(|b| b.text.to_uppercase().contains("WOR"))
        .unwrap_or_else(|| panic!("未识别到右下角文字，实际块: {blocks:?}"));
    assert!(
        lower.x > 0.5 && lower.y > 0.5,
        "右下角文字必须落在右下象限，实际 x={} y={}（y 未翻转或分母用错）",
        lower.x,
        lower.y
    );

    assert!(
        lower.x > upper.x && lower.y > upper.y,
        "右下块必须同时位于左上块的右侧与下方（实际 upper=({},{}), lower=({},{})）",
        upper.x,
        upper.y,
        lower.x,
        lower.y
    );
}

#[test]
fn test_recognize_blocks_splits_horizontal_columns() {
    let mut img = RgbaImage::from_pixel(1000, 300, Rgba([255, 255, 255, 255]));
    draw_text(&mut img, 40, 40, "HELLO", 3);
    draw_text(&mut img, 600, 40, "WORLD", 3);

    let blocks = src_tauri::ocr::recognize_blocks(&img, "en").expect("OCR 应识别出文字");

    assert_eq!(
        blocks.len(),
        2,
        "左右两栏应识别为 2 个独立块而非横向合并: {blocks:?}"
    );
    let left = blocks
        .iter()
        .find(|b| b.text.contains("HEL"))
        .expect("左栏块");
    let right = blocks
        .iter()
        .find(|b| b.text.contains("WOR"))
        .expect("右栏块");
    assert!(!left.text.contains("WOR"), "左栏不应包含右栏内容");
    assert!(!right.text.contains("HEL"), "右栏不应包含左栏内容");
    assert!(left.x < 0.3 && right.x > 0.5);
}

#[test]
fn test_recognize_in_region_maps_crop_coords_back_to_full_image() {
    use transly_core::NormRect;

    let mut img = RgbaImage::from_pixel(1000, 600, Rgba([255, 255, 255, 255]));
    draw_text(&mut img, 700, 480, "WORLD", 3);

    let region = NormRect::new(0.65, 0.75, 0.30, 0.20);

    let blocks =
        src_tauri::overlay::recognize_in_region(&img, region, "en").expect("选区内的文字应被识别");

    assert!(!blocks.is_empty(), "应识别出至少一个块");

    for b in &blocks {
        assert!(
            b.x >= 0.6 && b.y >= 0.7,
            "块必须被映射回整图右下角，实际 x={} y={}（漏了 map_from_subrect）",
            b.x,
            b.y
        );
        assert!(
            b.x <= region.x + region.w + 0.05 && b.y <= region.y + region.h + 0.05,
            "块不应大幅溢出选区，实际 x={} y={}",
            b.x,
            b.y
        );
    }
}
