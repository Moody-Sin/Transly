use super::blocks::PixelBox;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OcrTsvError {
    Empty,
    MissingHeader,
}

impl std::fmt::Display for OcrTsvError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OcrTsvError::Empty => write!(f, "tesseract 未输出任何内容"),
            OcrTsvError::MissingHeader => write!(f, "tesseract 输出缺少 TSV 表头"),
        }
    }
}

impl std::error::Error for OcrTsvError {}

const COLUMN_COUNT: usize = 12;

/// tesseract 在不同版本/语言包下会输出额外诊断行且 `text` 列可能含 `\t`（必须用 `splitn(12, '\t')`）；`conf` 为 0–100（`-1` 无效）。
pub fn parse_tesseract_tsv(tsv: &str) -> Result<Vec<PixelBox>, OcrTsvError> {
    let mut lines = tsv.lines();

    let header = loop {
        match lines.next() {
            Some(l) if l.trim().is_empty() => continue,
            Some(l) => break l,
            None => return Err(OcrTsvError::Empty),
        }
    };
    if !is_tsv_header(header) {
        return Err(OcrTsvError::MissingHeader);
    }

    let mut words = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let mut cols = line.splitn(COLUMN_COUNT, '\t');

        let Some(level) = cols.next() else { continue };
        let Some(_page) = cols.next() else { continue };
        let Some(_block) = cols.next() else { continue };
        let Some(_par) = cols.next() else { continue };
        let Some(_line) = cols.next() else { continue };
        let Some(_word) = cols.next() else { continue };
        let Some(left) = cols.next() else { continue };
        let Some(top) = cols.next() else { continue };
        let Some(width) = cols.next() else { continue };
        let Some(height) = cols.next() else { continue };
        let Some(conf) = cols.next() else { continue };
        let text = cols.next().unwrap_or("");

        let Ok(level) = level.trim().parse::<u32>() else {
            continue;
        };
        if level != 5 {
            continue;
        }

        let Ok(conf) = conf.trim().parse::<f32>() else {
            continue;
        };
        if conf < 0.0 {
            continue;
        }
        let confidence = (conf / 100.0).clamp(0.0, 1.0);

        let (Ok(left), Ok(top), Ok(width), Ok(height)) = (
            left.trim().parse::<u32>(),
            top.trim().parse::<u32>(),
            width.trim().parse::<u32>(),
            height.trim().parse::<u32>(),
        ) else {
            continue;
        };

        if width == 0 || height == 0 {
            continue;
        }

        let text = text.trim_end_matches('\r');
        if text.trim().is_empty() {
            continue;
        }

        words.push(PixelBox {
            x: left,
            y: top,
            w: width,
            h: height,
            text: text.to_string(),
            confidence: Some(confidence),
        });
    }

    Ok(words)
}

fn is_tsv_header(line: &str) -> bool {
    let cols: Vec<&str> = line.split('\t').collect();
    if cols.len() < COLUMN_COUNT {
        return false;
    }
    let expected = [
        "level",
        "page_num",
        "block_num",
        "par_num",
        "line_num",
        "word_num",
        "left",
        "top",
        "width",
        "height",
        "conf",
    ];
    expected
        .iter()
        .zip(cols.iter())
        .all(|(e, a)| a.trim().eq_ignore_ascii_case(e))
}

pub fn tesseract_lang_arg(target_lang: &str) -> &'static str {
    let clean = target_lang.trim().to_lowercase();
    if clean.starts_with("ja") {
        return "jpn+eng";
    }
    if clean.starts_with("ko") {
        return "kor+eng";
    }
    if clean.starts_with("zh-tw") || clean.starts_with("zh-hant") {
        return "chi_tra+eng";
    }
    "chi_sim+eng"
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext";

    fn row(level: u32, left: u32, top: u32, w: u32, h: u32, conf: &str, text: &str) -> String {
        format!("{level}\t1\t1\t1\t1\t1\t{left}\t{top}\t{w}\t{h}\t{conf}\t{text}")
    }

    #[test]
    fn test_parse_basic() {
        let tsv = format!(
            "{HEADER}\n{}\n{}\n",
            row(5, 10, 20, 30, 15, "95.5", "Hello"),
            row(5, 50, 20, 40, 15, "88", "world"),
        );
        let words = parse_tesseract_tsv(&tsv).unwrap();
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].text, "Hello");
        assert_eq!(
            (words[0].x, words[0].y, words[0].w, words[0].h),
            (10, 20, 30, 15)
        );
        assert!((words[0].confidence.unwrap() - 0.955).abs() < 1e-5);
        assert!((words[1].confidence.unwrap() - 0.88).abs() < 1e-5);
    }

    #[test]
    fn test_parse_preserves_tabs_in_text_column() {
        let line = "5\t1\t1\t1\t1\t1\t10\t20\t30\t15\t90\tfoo\tbar";
        let tsv = format!("{HEADER}\n{line}\n");
        let words = parse_tesseract_tsv(&tsv).unwrap();
        assert_eq!(words.len(), 1, "含制表符的行被整行丢弃了");
        assert_eq!(
            words[0].text, "foo\tbar",
            "文本被截断为 {:?}（split('\\t') 的典型症状）",
            words[0].text
        );
    }

    #[test]
    fn test_parse_skips_non_word_levels() {
        let tsv = format!(
            "{HEADER}\n{}\n{}\n{}\n{}\n",
            row(1, 0, 0, 100, 100, "95", "page text"),
            row(2, 0, 0, 100, 100, "95", "block text"),
            row(4, 0, 0, 100, 100, "95", "line text"),
            row(5, 10, 20, 30, 15, "95", "word"),
        );
        let words = parse_tesseract_tsv(&tsv).unwrap();
        assert_eq!(words.len(), 1, "只应保留 level==5 的词");
        assert_eq!(words[0].text, "word");
    }

    #[test]
    fn test_parse_drops_negative_confidence() {
        let tsv = format!(
            "{HEADER}\n{}\n{}\n",
            row(5, 10, 20, 30, 15, "-1", "bogus"),
            row(5, 50, 20, 30, 15, "80", "real"),
        );
        let words = parse_tesseract_tsv(&tsv).unwrap();
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].text, "real");
    }

    #[test]
    fn test_parse_tolerates_malformed_rows() {
        let tsv = format!(
            "{HEADER}\n{}\n{}\n{}\n{}\n{}\n",
            row(5, 10, 20, 30, 15, "95", "good1"),
            "5\t1\t1\t1\t1\t1\tNOT_A_NUMBER\t20\t30\t15\t95\tbad",
            "5\t1\t1\t1\t1\t1\t10\t20\t30",
            "garbage line without tabs",
            row(5, 50, 20, 30, 15, "85", "good2"),
        );
        let words = parse_tesseract_tsv(&tsv).unwrap();
        assert_eq!(words.len(), 2, "异常行应被丢弃而非影响正常行");
        assert_eq!(words[0].text, "good1");
        assert_eq!(words[1].text, "good2");
    }

    #[test]
    fn test_parse_drops_zero_size_and_empty_text() {
        let tsv = format!(
            "{HEADER}\n{}\n{}\n{}\n",
            row(5, 10, 20, 0, 15, "95", "zerowidth"),
            row(5, 10, 20, 30, 0, "95", "zeroheight"),
            row(5, 10, 20, 30, 15, "95", "   "),
        );
        let words = parse_tesseract_tsv(&tsv).unwrap();
        assert!(words.is_empty());
    }

    #[test]
    fn test_parse_handles_crlf_and_blank_lines() {
        let tsv = format!(
            "{HEADER}\r\n\r\n{}\r\n",
            row(5, 10, 20, 30, 15, "95", "word")
        );
        let words = parse_tesseract_tsv(&tsv).unwrap();
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].text, "word", "尾部 \\r 应被剥除");
    }

    #[test]
    fn test_parse_empty_input() {
        assert_eq!(parse_tesseract_tsv(""), Err(OcrTsvError::Empty));
        assert_eq!(parse_tesseract_tsv("\n\n  \n"), Err(OcrTsvError::Empty));
    }

    #[test]
    fn test_parse_missing_header() {
        let tsv = format!("{}\n", row(5, 10, 20, 30, 15, "95", "word"));
        assert_eq!(parse_tesseract_tsv(&tsv), Err(OcrTsvError::MissingHeader));
    }

    #[test]
    fn test_parse_header_case_insensitive() {
        let header = "Level\tPage_Num\tBlock_Num\tPar_Num\tLine_Num\tWord_Num\tLeft\tTop\tWidth\tHeight\tConf\tText";
        let tsv = format!("{header}\n{}\n", row(5, 10, 20, 30, 15, "95", "word"));
        assert_eq!(parse_tesseract_tsv(&tsv).unwrap().len(), 1);
    }

    #[test]
    fn test_confidence_clamped_to_unit_range() {
        let tsv = format!("{HEADER}\n{}\n", row(5, 10, 20, 30, 15, "150", "over"));
        let words = parse_tesseract_tsv(&tsv).unwrap();
        assert_eq!(words[0].confidence, Some(1.0));
    }

    #[test]
    fn test_tesseract_lang_arg_never_returns_system() {
        for lang in [
            "zh-CN", "zh", "zh-TW", "ZH-cn", "en", "en-US", "ja", "ko", "system", "auto", "",
            "unknown",
        ] {
            let arg = tesseract_lang_arg(lang);
            assert_ne!(arg, "system", "语言 {lang:?} 被错误映射为 system");
            assert!(!arg.is_empty());
        }
    }

    #[test]
    fn test_tesseract_lang_arg_selects_traditional_chinese_pack() {
        assert_eq!(tesseract_lang_arg("zh-TW"), "chi_tra+eng");
        assert_eq!(tesseract_lang_arg("  zh-Hant  "), "chi_tra+eng");
    }

    #[test]
    fn test_tesseract_lang_arg_mappings() {
        assert_eq!(tesseract_lang_arg("zh-CN"), "chi_sim+eng");
        assert_eq!(tesseract_lang_arg("zh-Hant"), "chi_tra+eng");
        assert_eq!(tesseract_lang_arg("en"), "chi_sim+eng");
        assert_eq!(tesseract_lang_arg("en-US"), "chi_sim+eng");
        assert_eq!(tesseract_lang_arg("ja"), "jpn+eng");
        assert_eq!(tesseract_lang_arg("ko"), "kor+eng");
        assert_eq!(tesseract_lang_arg("fr"), "chi_sim+eng");
        assert_eq!(tesseract_lang_arg(""), "chi_sim+eng");
        assert_eq!(tesseract_lang_arg("  ZH-CN  "), "chi_sim+eng");
    }
}
