use serde::{Deserialize, Serialize};

use super::geom::NormRect;

#[derive(Debug, Clone, PartialEq)]
pub struct PixelBox {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub text: String,
    pub confidence: Option<f32>,
}

impl PixelBox {
    pub fn new(x: u32, y: u32, w: u32, h: u32, text: impl Into<String>) -> Self {
        Self {
            x,
            y,
            w,
            h,
            text: text.into(),
            confidence: None,
        }
    }

    pub fn right(&self) -> u32 {
        self.x.saturating_add(self.w)
    }

    pub fn bottom(&self) -> u32 {
        self.y.saturating_add(self.h)
    }

    pub fn center_y(&self) -> u32 {
        self.y.saturating_add(self.h / 2)
    }

    fn merge_with(&self, other: &PixelBox) -> PixelBox {
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let x1 = self.right().max(other.right());
        let y1 = self.bottom().max(other.bottom());

        let mut text = String::with_capacity(self.text.len() + other.text.len() + 1);
        text.push_str(&self.text);
        if needs_space_between(&self.text, &other.text) {
            text.push(' ');
        }
        text.push_str(&other.text);

        PixelBox {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
            text,
            confidence: combine_confidence(self.confidence, other.confidence),
        }
    }
}

fn needs_space_between(left: &str, right: &str) -> bool {
    let Some(l) = left.chars().last() else {
        return false;
    };
    let Some(r) = right.chars().next() else {
        return false;
    };
    if l.is_whitespace() || r.is_whitespace() {
        return false;
    }
    !is_cjk(l) && !is_cjk(r)
}

fn is_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x3000..=0x303F
            | 0x3040..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xAC00..=0xD7AF
            | 0xF900..=0xFAFF
            | 0xFF00..=0xFFEF
    )
}

fn combine_confidence(a: Option<f32>, b: Option<f32>) -> Option<f32> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (Some(x), None) | (None, Some(x)) => Some(x),
        (None, None) => None,
    }
}

pub fn merge_words_into_lines(words: &[PixelBox], y_tolerance: u32) -> Vec<PixelBox> {
    if words.is_empty() {
        return Vec::new();
    }

    let mut sorted: Vec<&PixelBox> = words.iter().collect();
    sorted.sort_by_key(|w| (w.center_y(), w.x));

    let mut groups: Vec<Vec<&PixelBox>> = Vec::new();
    let mut group_y_bounds: Vec<(u32, u32)> = Vec::new();
    for word in sorted {
        let matched = group_y_bounds
            .last_mut()
            .is_some_and(|(min_y, max_bottom)| {
                let line_center_y = *min_y + (*max_bottom - *min_y) / 2;
                if word.center_y().abs_diff(line_center_y) <= y_tolerance {
                    *min_y = (*min_y).min(word.y);
                    *max_bottom = (*max_bottom).max(word.bottom());
                    true
                } else {
                    false
                }
            });
        if matched {
            if let Some(group) = groups.last_mut() {
                group.push(word);
            }
        } else {
            group_y_bounds.push((word.y, word.bottom()));
            groups.push(vec![word]);
        }
    }

    let mut lines: Vec<PixelBox> = Vec::new();
    for mut group in groups {
        group.sort_by_key(|w| w.x);
        let mut iter = group.into_iter();
        let Some(first) = iter.next() else { continue };
        let mut current_line = first.clone();
        for w in iter {
            let max_gap =
                ((current_line.h.max(w.h) as f32) * LINE_MERGE_MAX_X_GAP_RATIO).round() as u32;
            let gap = w.x.saturating_sub(current_line.right());
            if gap <= max_gap {
                current_line = current_line.merge_with(w);
            } else {
                lines.push(current_line);
                current_line = w.clone();
            }
        }
        lines.push(current_line);
    }

    lines.sort_by_key(|l| (l.y, l.x));
    lines
}

fn should_merge_lines(
    upper: &PixelBox,
    lower: &PixelBox,
    max_gap_px: u32,
    min_x_overlap: f32,
) -> bool {
    let gap = lower.y.saturating_sub(upper.bottom());
    if gap > max_gap_px {
        return false;
    }

    let overlap_start = upper.x.max(lower.x);
    let overlap_end = upper.right().min(lower.right());
    let overlap = overlap_end.saturating_sub(overlap_start) as f32;
    let narrower = upper.w.min(lower.w);
    if narrower == 0 {
        return false;
    }
    let ratio = overlap / narrower as f32;
    ratio >= min_x_overlap
}

pub fn merge_lines_into_paragraphs(
    lines: &[PixelBox],
    max_gap_px: u32,
    min_x_overlap: f32,
) -> Vec<PixelBox> {
    if lines.is_empty() {
        return Vec::new();
    }

    let mut paragraphs: Vec<PixelBox> = Vec::new();
    for line in lines {
        let target = paragraphs
            .iter_mut()
            .rev()
            .find(|p| should_merge_lines(p, line, max_gap_px, min_x_overlap));

        match target {
            Some(para) => *para = para.merge_with(line),
            None => paragraphs.push(line.clone()),
        }
    }

    paragraphs.sort_by_key(|p| (p.y, p.x));
    paragraphs
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct OcrBlockDto {
    pub index: u32,
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub line_count: u32,
    pub confidence: Option<f32>,
}

pub const MIN_BLOCK_CONFIDENCE: f32 = 0.5;

pub const LINE_MERGE_Y_TOLERANCE_RATIO: f32 = 0.6;

pub const LINE_MERGE_MAX_X_GAP_RATIO: f32 = 2.5;

pub const PARAGRAPH_MAX_GAP_RATIO: f32 = 1.5;

pub const PARAGRAPH_MIN_X_OVERLAP: f32 = 0.3;

pub fn words_to_blocks(words: &[PixelBox], img_w: u32, img_h: u32) -> Vec<OcrBlockDto> {
    if words.is_empty() || img_w == 0 || img_h == 0 {
        return Vec::new();
    }

    let mean_height = {
        let sum: u64 = words.iter().map(|w| u64::from(w.h)).sum();
        (sum / words.len() as u64).max(1) as u32
    };
    let y_tolerance = (mean_height as f32 * LINE_MERGE_Y_TOLERANCE_RATIO).round() as u32;
    let max_gap = (mean_height as f32 * PARAGRAPH_MAX_GAP_RATIO).round() as u32;

    let lines = merge_words_into_lines(words, y_tolerance);
    let paragraphs = merge_lines_into_paragraphs(&lines, max_gap, PARAGRAPH_MIN_X_OVERLAP);

    let blocks: Vec<OcrBlockDto> = paragraphs
        .into_iter()
        .map(|p| {
            let rect = NormRect::from_pixels_in(p.x, p.y, p.w, p.h, img_w, img_h);
            OcrBlockDto {
                index: 0,
                text: p.text,
                x: rect.x,
                y: rect.y,
                w: rect.w,
                h: rect.h,
                line_count: (p.h as f32 / mean_height as f32).round().max(1.0) as u32,
                confidence: p.confidence,
            }
        })
        .collect();

    filter_blocks(blocks)
}

pub fn filter_blocks(blocks: Vec<OcrBlockDto>) -> Vec<OcrBlockDto> {
    let mut out: Vec<OcrBlockDto> = blocks
        .into_iter()
        .filter(|b| {
            let trimmed = b.text.trim();
            if trimmed.chars().count() < 2
                && !trimmed.chars().any(|c| is_cjk(c) || c.is_alphabetic())
            {
                return false;
            }
            if !trimmed.chars().any(|c| c.is_alphabetic() || is_cjk(c)) {
                return false;
            }
            if let Some(conf) = b.confidence {
                if conf < MIN_BLOCK_CONFIDENCE {
                    return false;
                }
            }
            b.w > 0.0 && b.h > 0.0
        })
        .collect();

    for (i, b) in out.iter_mut().enumerate() {
        b.index = i as u32;
    }
    out
}

pub fn plan_block_batches(blocks: &[OcrBlockDto]) -> Vec<(usize, usize)> {
    crate::engine::plan_batch_ranges(blocks.iter().map(|b| b.text.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(x: u32, y: u32, t: &str) -> PixelBox {
        PixelBox::new(x, y, 40, 10, t)
    }

    #[test]
    fn test_merge_words_single_line() {
        let words = vec![word(0, 0, "Hello"), word(45, 1, "world")];
        let lines = merge_words_into_lines(&words, 5);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "Hello world");
        assert_eq!(lines[0].x, 0);
        assert_eq!(lines[0].right(), 85);
    }

    #[test]
    fn test_merge_words_clusters_by_geometry_not_input_order() {
        let words = vec![
            word(0, 100, "second"),
            word(0, 0, "first"),
            word(45, 100, "line"),
            word(45, 0, "line"),
        ];
        let lines = merge_words_into_lines(&words, 5);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "first line");
        assert_eq!(lines[1].text, "second line");
    }

    #[test]
    fn test_merge_words_y_tolerance_boundary() {
        let same = vec![word(0, 0, "a"), word(50, 10, "b")];
        assert_eq!(merge_words_into_lines(&same, 10).len(), 1);
        let diff = vec![word(0, 0, "a"), word(50, 11, "b")];
        assert_eq!(merge_words_into_lines(&diff, 10).len(), 2);
    }

    #[test]
    fn test_merge_words_space_insertion_by_script() {
        let cjk = merge_words_into_lines(&[word(0, 0, "中文"), word(45, 0, "翻译")], 5);
        assert_eq!(cjk[0].text, "中文翻译", "CJK 之间不应插入空格");

        let latin = merge_words_into_lines(&[word(0, 0, "hello"), word(45, 0, "world")], 5);
        assert_eq!(latin[0].text, "hello world");

        let mixed = merge_words_into_lines(&[word(0, 0, "中文"), word(45, 0, "English")], 5);
        assert_eq!(mixed[0].text, "中文English");
    }

    #[test]
    fn test_merge_words_confidence_takes_minimum() {
        let mut a = word(0, 0, "a");
        a.confidence = Some(0.9);
        let mut b = word(45, 0, "b");
        b.confidence = Some(0.6);
        let lines = merge_words_into_lines(&[a, b], 5);
        assert_eq!(lines[0].confidence, Some(0.6));

        let mut c = word(0, 0, "c");
        c.confidence = None;
        let mut d = word(45, 0, "d");
        d.confidence = Some(0.7);
        let lines2 = merge_words_into_lines(&[c, d], 5);
        assert_eq!(lines2[0].confidence, Some(0.7));
    }

    #[test]
    fn test_merge_words_empty() {
        assert!(merge_words_into_lines(&[], 5).is_empty());
    }

    #[test]
    fn test_merge_lines_does_not_merge_columns() {
        let lines = vec![
            PixelBox::new(0, 0, 100, 12, "left column line1"),
            PixelBox::new(300, 0, 100, 12, "right column line1"),
            PixelBox::new(0, 15, 100, 12, "left column line2"),
            PixelBox::new(300, 15, 100, 12, "right column line2"),
        ];
        let paras = merge_lines_into_paragraphs(&lines, 100, 0.5);
        let left = paras.iter().find(|p| p.text.contains("left column line1"));
        let right = paras.iter().find(|p| p.text.contains("right column line1"));
        assert!(left.is_some() && right.is_some());

        let left = left.unwrap();
        assert!(
            !left.text.contains("right column"),
            "左右两栏被误并为一段：{}",
            left.text
        );
        assert!(left.text.contains("left column line2"), "同栏的两行应合并");
    }

    #[test]
    fn test_merge_lines_respects_max_gap() {
        let lines = vec![
            PixelBox::new(0, 0, 100, 12, "para1"),
            PixelBox::new(0, 14, 100, 12, "same para"),
            PixelBox::new(0, 60, 100, 12, "para2"),
        ];
        let paras = merge_lines_into_paragraphs(&lines, 10, 0.5);
        assert_eq!(paras.len(), 2, "间距超限应新起一段");
        assert!(paras[0].text.contains("same para"));
        assert_eq!(paras[1].text, "para2");
    }

    #[test]
    fn test_merge_lines_overlap_ratio_boundary() {
        let lines = vec![
            PixelBox::new(0, 0, 100, 12, "upper"),
            PixelBox::new(0, 14, 50, 12, "lower"),
        ];
        assert_eq!(merge_lines_into_paragraphs(&lines, 10, 0.5).len(), 1);
        assert_eq!(merge_lines_into_paragraphs(&lines, 10, 1.01).len(), 2);

        let no_overlap = vec![
            PixelBox::new(0, 0, 100, 12, "upper"),
            PixelBox::new(200, 14, 100, 12, "lower"),
        ];
        assert_eq!(merge_lines_into_paragraphs(&no_overlap, 10, 0.1).len(), 2);
    }

    #[test]
    fn test_filter_blocks_drops_unusable() {
        let mk = |text: &str, conf: Option<f32>, w: f32| OcrBlockDto {
            index: 0,
            text: text.to_string(),
            x: 0.1,
            y: 0.1,
            w,
            h: 0.05,
            line_count: 1,
            confidence: conf,
        };

        let blocks = vec![
            mk("valid text", Some(0.9), 0.2),
            mk("   ", Some(0.9), 0.2),
            mk("a", Some(0.9), 0.2),
            mk("中", Some(0.9), 0.2),
            mk("12345", Some(0.9), 0.2),
            mk("--- ===", Some(0.9), 0.2),
            mk("low conf", Some(0.3), 0.2),
            mk("zero width", Some(0.9), 0.0),
            mk("无置信度", None, 0.2),
        ];
        let out = filter_blocks(blocks);
        assert_eq!(
            out.len(),
            4,
            "实际保留：{:?}",
            out.iter().map(|b| &b.text).collect::<Vec<_>>()
        );
        assert_eq!(out[0].text, "valid text");
        assert_eq!(out[1].text, "a");
        assert_eq!(out[2].text, "中");
        assert_eq!(out[3].text, "无置信度");
        assert_eq!(out[0].index, 0);
        assert_eq!(out[1].index, 1);
        assert_eq!(out[2].index, 2);
    }

    #[test]
    fn test_plan_block_batches_respects_both_limits() {
        let mk = |text: String| OcrBlockDto {
            index: 0,
            text,
            x: 0.0,
            y: 0.0,
            w: 0.1,
            h: 0.1,
            line_count: 1,
            confidence: None,
        };

        let many: Vec<OcrBlockDto> = (0..40).map(|_| mk("short".to_string())).collect();
        let ranges = plan_block_batches(&many);
        assert!(ranges.len() >= 2, "40 项超过 MAX_BATCH_ITEMS=30 却未切批");
        for (s, e) in &ranges {
            assert!(e - s <= crate::MAX_BATCH_ITEMS, "区间项数越界：{}", e - s);
        }
        assert_eq!(ranges.first().unwrap().0, 0);
        assert_eq!(ranges.last().unwrap().1, many.len());
        for w in ranges.windows(2) {
            assert_eq!(w[0].1, w[1].0, "区间不连续");
        }

        let long: Vec<OcrBlockDto> = (0..6).map(|_| mk("字".repeat(10_000))).collect();
        let ranges2 = plan_block_batches(&long);
        assert_eq!(
            ranges2,
            vec![(0, 5), (5, 6)],
            "字符量越界却未切批：{ranges2:?}"
        );
        for (s, e) in &ranges2 {
            let total: usize = long[*s..*e].iter().map(|b| b.text.chars().count()).sum();
            assert!(
                total <= crate::MAX_BATCH_TOTAL_CHARS,
                "区间字符量越界：{total}"
            );
        }

        let huge = vec![mk("字".repeat(60_000)), mk("short".to_string())];
        let ranges3 = plan_block_batches(&huge);
        assert_eq!(ranges3, vec![(0, 1), (1, 2)], "超限单项应独占区间");
    }

    #[test]
    fn test_plan_block_batches_empty() {
        assert!(plan_block_batches(&[]).is_empty());
    }

    #[test]
    fn test_is_cjk_coverage() {
        assert!(is_cjk('中'));
        assert!(is_cjk('あ'));
        assert!(is_cjk('한'));
        assert!(is_cjk('，'));
        assert!(!is_cjk('a'));
        assert!(!is_cjk('1'));
        assert!(!is_cjk(' '));
    }

    #[test]
    fn test_words_to_blocks_normalizes_into_correct_quadrants() {
        let words = vec![
            PixelBox::new(50, 40, 100, 20, "Hello"),
            PixelBox::new(800, 400, 150, 20, "世界"),
        ];
        let blocks = words_to_blocks(&words, 1000, 500);
        assert_eq!(blocks.len(), 2);

        let hello = blocks.iter().find(|b| b.text == "Hello").expect("Hello 块");
        assert!(
            hello.x < 0.3 && hello.y < 0.3,
            "Hello 应落在左上: {hello:?}"
        );

        let world = blocks.iter().find(|b| b.text == "世界").expect("世界 块");
        assert!(world.x > 0.6 && world.y > 0.6, "世界 应落在右下: {world:?}");

        assert!((world.x - 0.8).abs() < 1e-6, "x 应精确为 0.8: {}", world.x);
        assert!((world.y - 0.8).abs() < 1e-6, "y 应精确为 0.8: {}", world.y);
    }

    #[test]
    fn test_words_to_blocks_uses_downsampled_or_cropped_denominator() {
        let words = vec![PixelBox::new(320, 160, 40, 20, "cropped")];

        let in_full = words_to_blocks(&words, 1000, 500);
        let in_crop = words_to_blocks(&words, 400, 200);
        assert_eq!(in_full.len(), 1);
        assert_eq!(in_crop.len(), 1);

        assert!(
            (in_full[0].x - 0.32).abs() < 1e-6,
            "全图分母: {}",
            in_full[0].x
        );
        assert!(
            (in_crop[0].x - 0.8).abs() < 1e-6,
            "裁剪分母: {}",
            in_crop[0].x
        );
        assert!(
            (in_full[0].x - in_crop[0].x).abs() > 0.1,
            "两种分母必须给出不同结果，否则分母没起作用"
        );
    }

    #[test]
    fn test_words_to_blocks_merges_same_line_words() {
        let words = vec![
            PixelBox::new(10, 10, 60, 20, "Hello"),
            PixelBox::new(80, 12, 70, 20, "world"),
            PixelBox::new(160, 10, 40, 20, "again"),
        ];
        let blocks = words_to_blocks(&words, 1000, 500);
        assert_eq!(blocks.len(), 1, "同一行应合成 1 块: {blocks:?}");
        assert_eq!(blocks[0].text, "Hello world again");
    }

    #[test]
    fn test_words_to_blocks_merges_adjacent_lines_into_paragraph() {
        let words = vec![
            PixelBox::new(10, 10, 100, 20, "first"),
            PixelBox::new(10, 34, 120, 20, "second"),
        ];
        let blocks = words_to_blocks(&words, 1000, 500);
        assert_eq!(blocks.len(), 1, "相邻两行应并段: {blocks:?}");
        assert!(blocks[0].text.contains("first") && blocks[0].text.contains("second"));
    }

    #[test]
    fn test_words_to_blocks_degenerate_inputs() {
        assert!(words_to_blocks(&[], 1000, 500).is_empty());
        assert!(words_to_blocks(&[PixelBox::new(1, 1, 10, 10, "x")], 0, 0).is_empty());
    }

    #[test]
    fn test_words_to_blocks_filters_low_confidence() {
        let mut low = PixelBox::new(10, 10, 100, 20, "noise");
        low.confidence = Some(0.1);
        let mut high = PixelBox::new(10, 100, 100, 20, "valid");
        high.confidence = Some(0.9);

        let blocks = words_to_blocks(&[low, high], 1000, 500);
        assert_eq!(blocks.len(), 1, "低置信度块应被过滤: {blocks:?}");
        assert_eq!(blocks[0].text, "valid");
    }

    #[test]
    fn test_words_to_blocks_splits_multiple_columns() {
        let words = vec![
            PixelBox::new(10, 10, 40, 20, "left_a"),
            PixelBox::new(55, 10, 40, 20, "left_b"),
            PixelBox::new(300, 10, 40, 20, "right_a"),
            PixelBox::new(345, 10, 40, 20, "right_b"),
            PixelBox::new(10, 35, 40, 20, "left_c"),
            PixelBox::new(55, 35, 40, 20, "left_d"),
            PixelBox::new(300, 35, 40, 20, "right_c"),
            PixelBox::new(345, 35, 40, 20, "right_d"),
        ];
        let blocks = words_to_blocks(&words, 1000, 500);
        assert_eq!(
            blocks.len(),
            2,
            "左右两栏应聚合成 2 个独立段落块: {blocks:?}"
        );
        let left = blocks
            .iter()
            .find(|b| b.text.contains("left_a"))
            .expect("左栏块");
        let right = blocks
            .iter()
            .find(|b| b.text.contains("right_a"))
            .expect("右栏块");
        assert!(
            !left.text.contains("right"),
            "左栏不应包含右栏文本: {}",
            left.text
        );
        assert!(
            !right.text.contains("left"),
            "右栏不应包含左栏文本: {}",
            right.text
        );
        assert!(
            left.text.contains("left_c"),
            "左栏两行应合并: {}",
            left.text
        );
        assert!(
            right.text.contains("right_c"),
            "右栏两行应合并: {}",
            right.text
        );
    }

    #[test]
    fn test_words_to_blocks_preserves_single_cjk_characters() {
        let words = vec![
            PixelBox::new(10, 10, 30, 30, "门"),
            PixelBox::new(10, 100, 30, 30, "开"),
        ];
        let blocks = words_to_blocks(&words, 1000, 500);
        assert_eq!(blocks.len(), 2, "单字汉字均应保留成块: {blocks:?}");
        assert_eq!(blocks[0].text, "门");
        assert_eq!(blocks[1].text, "开");
    }

    #[test]
    fn test_words_to_blocks_reindexes_after_filter() {
        let mut noise = PixelBox::new(10, 10, 100, 20, "!");
        noise.confidence = Some(0.1);
        let words = vec![
            noise,
            PixelBox::new(10, 100, 100, 20, "alpha"),
            PixelBox::new(10, 200, 100, 20, "beta"),
        ];
        let blocks = words_to_blocks(&words, 1000, 500);
        for (i, b) in blocks.iter().enumerate() {
            assert_eq!(b.index, i as u32, "index 必须与下标一致: {blocks:?}");
        }
    }
}
