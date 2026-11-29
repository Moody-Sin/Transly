use super::ParsedDocument;

fn detect_eol(content: &str) -> &'static str {
    if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

fn line_text(line: &str) -> &str {
    line.trim_end_matches(['\r', '\n'])
}

fn line_sep(line: &str) -> &str {
    &line[line_text(line).len()..]
}

enum Piece {
    Literal(String),
    Translation(usize, String),
}

pub fn parse_srt(content: &str) -> ParsedDocument {
    if content.trim().is_empty() {
        return (Vec::new(), Box::new(|_| String::new()));
    }

    let eol = detect_eol(content);
    let raw_lines: Vec<&str> = content.split_inclusive('\n').collect();

    let mut pieces: Vec<Piece> = Vec::new();
    let mut chunks: Vec<String> = Vec::new();

    let mut i = 0;
    while i < raw_lines.len() {
        let cur = line_text(raw_lines[i]);

        if cur.trim().is_empty() {
            pieces.push(Piece::Literal(raw_lines[i].to_string()));
            i += 1;
            continue;
        }

        let next_is_timecode =
            i + 1 < raw_lines.len() && line_text(raw_lines[i + 1]).contains("-->");

        if next_is_timecode {
            pieces.push(Piece::Literal(raw_lines[i].to_string()));
            pieces.push(Piece::Literal(raw_lines[i + 1].to_string()));
            i += 2;

            let mut text_lines: Vec<&str> = Vec::new();
            let mut last_sep = String::new();
            while i < raw_lines.len() && !line_text(raw_lines[i]).trim().is_empty() {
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
