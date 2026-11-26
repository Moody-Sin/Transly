/// SubRip (.srt) 字幕解析与重构
///
/// 解析时把原文按**原始行模板**切片，只把字幕文本区间标记为可替换，
/// 其余行（注释、孤立行、序号、时间轴、空行、尾部换行）全部原样保留，
/// 确保翻译/还原后字幕文件布局与原文 1:1 一致。
use super::ParsedDocument;

/// 检测内容采用的主要换行符格式（CRLF 或 LF）
fn detect_eol(content: &str) -> &'static str {
    if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// 取行文本（去掉行尾 `\r`/`\n`）
fn line_text(line: &str) -> &str {
    line.trim_end_matches(['\r', '\n'])
}

/// 取行尾换行符（可能为空，代表文件末行无换行）
fn line_sep(line: &str) -> &str {
    &line[line_text(line).len()..]
}

/// 重构片段：Literal 原样输出，Translation 输出译文并补上末行原有换行符
enum Piece {
    Literal(String),
    Translation(usize, String),
}

/// 解析 SubRip (.srt) 字幕文件，提取字幕文本并返回重构闭包。
///
/// 算法原理与边界保护：
/// 1. 严格锁定序号行与时间轴行（`00:00:00,000 --> 00:00:00,000`），100% 原样保留；
/// 2. 提取每个字幕块中的多行文字，将其聚合成单个待翻译块（保留内部换行），送往翻译流水线；
/// 3. 重构时保持原序号、原时间轴、注释行、孤立行与尾部换行，仅回填翻译后的字幕文本；
/// 4. 自动保留文件原有的换行风格（CRLF / LF）。
pub fn parse_srt(content: &str) -> ParsedDocument {
    if content.trim().is_empty() {
        return (Vec::new(), Box::new(|_| String::new()));
    }

    let eol = detect_eol(content);
    // split_inclusive 保留行尾换行符，确保能 1:1 还原布局
    let raw_lines: Vec<&str> = content.split_inclusive('\n').collect();

    let mut pieces: Vec<Piece> = Vec::new();
    let mut chunks: Vec<String> = Vec::new();

    let mut i = 0;
    while i < raw_lines.len() {
        let cur = line_text(raw_lines[i]);

        // 空行原样保留
        if cur.trim().is_empty() {
            pieces.push(Piece::Literal(raw_lines[i].to_string()));
            i += 1;
            continue;
        }

        // 判定条目起始：下一行是时间轴
        let next_is_timecode =
            i + 1 < raw_lines.len() && line_text(raw_lines[i + 1]).contains("-->");

        if next_is_timecode {
            // 序号行 + 时间轴行原样保留
            pieces.push(Piece::Literal(raw_lines[i].to_string()));
            pieces.push(Piece::Literal(raw_lines[i + 1].to_string()));
            i += 2;

            // 收集文本行
            let mut text_lines: Vec<&str> = Vec::new();
            let mut last_sep = String::new();
            while i < raw_lines.len() && !line_text(raw_lines[i]).trim().is_empty() {
                // 兼容无空行分隔的异常 SRT：当前行像序号且下一行是时间轴则结束
                if i + 1 < raw_lines.len()
                    && line_text(raw_lines[i]).trim().parse::<u32>().is_ok()
                    && line_text(raw_lines[i + 1]).contains("-->")
                {
                    break;
                }
                text_lines.push(line_text(raw_lines[i]));
                last_sep = line_sep(raw_lines[i]).to_string();
                i += 1;
            }

            let idx = chunks.len();
            chunks.push(text_lines.join(eol));
            pieces.push(Piece::Translation(idx, last_sep));
        } else if cur.trim().contains("-->") {
            // 容错：个别字幕文件遗漏序号行，首行即时间轴
            pieces.push(Piece::Literal(raw_lines[i].to_string()));
            i += 1;

            let mut text_lines: Vec<&str> = Vec::new();
            let mut last_sep = String::new();
            while i < raw_lines.len() && !line_text(raw_lines[i]).trim().is_empty() {
                if i + 1 < raw_lines.len()
                    && (line_text(raw_lines[i]).trim().parse::<u32>().is_ok()
                        || line_text(raw_lines[i]).contains("-->"))
                    && line_text(raw_lines[i + 1]).contains("-->")
                {
                    break;
                }
                text_lines.push(line_text(raw_lines[i]));
                last_sep = line_sep(raw_lines[i]).to_string();
                i += 1;
            }

            let idx = chunks.len();
            chunks.push(text_lines.join(eol));
            pieces.push(Piece::Translation(idx, last_sep));
        } else {
            // 未知行（注释、孤立行等）原样保留
            pieces.push(Piece::Literal(raw_lines[i].to_string()));
            i += 1;
        }
    }

    let content_len = content.len();
    let fallback_chunks = chunks.clone();
    let reconstructor = Box::new(move |translated: Vec<String>| {
        let mut out = String::with_capacity(content_len);
        for piece in pieces {
            match piece {
                Piece::Literal(s) => out.push_str(&s),
                Piece::Translation(idx, sep) => {
                    let trans = translated
                        .get(idx)
                        .cloned()
                        .unwrap_or_else(|| fallback_chunks[idx].clone());
                    out.push_str(&trans);
                    out.push_str(&sep);
                }
            }
        }
        out
    });

    (chunks, reconstructor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_srt_empty() {
        let (chunks, recon) = parse_srt("");
        assert!(chunks.is_empty());
        assert_eq!(recon(vec![]), "");
    }

    #[test]
    fn test_parse_srt_standard_entries() {
        let content = "\
1
00:00:01,000 --> 00:00:04,000
Hello world!
This is line 2.

2
00:00:05,500 --> 00:00:08,200
Enjoy your movie!
";
        let (chunks, recon) = parse_srt(content);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0], "Hello world!\nThis is line 2.");
        assert_eq!(chunks[1], "Enjoy your movie!");

        let translated = vec![
            "你好，世界！\n这是第二行。".to_string(),
            "祝您观影愉快！".to_string(),
        ];
        let out = recon(translated);
        let expected = "\
1
00:00:01,000 --> 00:00:04,000
你好，世界！
这是第二行。

2
00:00:05,500 --> 00:00:08,200
祝您观影愉快！
";
        assert_eq!(out, expected);
    }

    #[test]
    fn test_parse_srt_preserves_unknown_lines_and_exact_layout() {
        let content = "NOTE keep this line\r\n\r\n1\r\n00:00:01,000 --> 00:00:02,000\r\nHello\r\n\r\nmalformed trailer\r\n";
        let (chunks, recon) = parse_srt(content);
        assert_eq!(chunks, vec!["Hello"]);
        let translated = recon(vec!["你好".into()]);
        assert_eq!(
            translated,
            "NOTE keep this line\r\n\r\n1\r\n00:00:01,000 --> 00:00:02,000\r\n你好\r\n\r\nmalformed trailer\r\n"
        );
        let (_, roundtrip) = parse_srt(content);
        assert_eq!(roundtrip(vec!["Hello".into()]), content);
    }

    #[test]
    fn test_parse_srt_crlf_preservation() {
        let content = "1\r\n00:00:01,000 --> 00:00:04,000\r\nSub text\r\n\r\n2\r\n00:00:05,000 --> 00:00:07,000\r\nAnother sub\r\n\r\n";
        let (chunks, recon) = parse_srt(content);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0], "Sub text");
        assert_eq!(chunks[1], "Another sub");

        let translated = vec!["字幕文本".to_string(), "另一条字幕".to_string()];
        let out = recon(translated);
        assert!(out.contains("00:00:01,000 --> 00:00:04,000\r\n字幕文本\r\n\r\n"));
        assert!(out.contains("00:00:05,000 --> 00:00:07,000\r\n另一条字幕\r\n\r\n"));
    }
}
