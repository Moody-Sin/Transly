use super::ParsedDocument;

#[derive(Debug, Clone)]
enum TxtSegment {
    Delim(String),
    Text(usize),
}

pub fn parse_txt(content: &str) -> ParsedDocument {
    if content.is_empty() {
        return (Vec::new(), Box::new(|_| String::new()));
    }

    let mut segments = Vec::new();
    let mut chunks = Vec::new();

    let mut chars = content.char_indices().peekable();
    let mut last_idx = 0;

    while let Some(&(idx, ch)) = chars.peek() {
        if ch == '\r' || ch == '\n' {
            let start = idx;
            let mut end = idx;
            while let Some(&(i, c)) = chars.peek() {
                if c == '\r' || c == '\n' || c == ' ' || c == '\t' {
                    chars.next();
                    end = i + c.len_utf8();
                } else {
                    break;
                }
            }
            let delim_slice = &content[start..end];
            if delim_slice.contains('\n') || delim_slice.contains('\r') {
                segments.push(TxtSegment::Delim(delim_slice.to_string()));
                last_idx = end;
            }
        } else {
            let start = last_idx;
            let mut end = last_idx;
            while let Some(&(i, c)) = chars.peek() {
                if c == '\r' || c == '\n' {
                    let mut lookahead = chars.clone();
                    lookahead.next();
                    if let Some(&(_, next_c)) = lookahead.peek() {
                        if c == '\r' && next_c == '\n' {
                            lookahead.next();
                        }
                    }
                    let is_paragraph_end = if let Some(&(_, after_eol)) = lookahead.peek() {
                        after_eol == '\r' || after_eol == '\n'
                    } else {
                        true
                    };

                    if is_paragraph_end {
                        end = i;
                        break;
                    } else {
                        chars.next();
                        end = i + c.len_utf8();
                    }
                } else {
                    chars.next();
                    end = i + c.len_utf8();
                }
            }

            let text_slice = &content[start..end];
            let mut chunk_start = 0;
            for (offset, _) in text_slice
                .char_indices()
                .step_by(crate::MAX_ITEM_CHARS)
                .skip(1)
            {
                segments.push(TxtSegment::Text(chunks.len()));
                chunks.push(text_slice[chunk_start..offset].to_string());
                chunk_start = offset;
            }
            if !text_slice.is_empty() {
                segments.push(TxtSegment::Text(chunks.len()));
                chunks.push(text_slice[chunk_start..].to_string());
                last_idx = end;
            }
        }
    }

    let content_len = content.len();
    let reconstructor = Box::new(move |translated: Vec<String>| {
        let mut out = String::with_capacity(content_len);
        for seg in segments {
            match seg {
                TxtSegment::Delim(d) => out.push_str(&d),
                TxtSegment::Text(idx) => {
                    if let Some(t) = translated.get(idx) {
                        out.push_str(t);
                    }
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
    fn splits_oversized_paragraph_at_unicode_boundaries() {
        let text = "字".repeat(crate::MAX_ITEM_CHARS + 1);
        let (chunks, reconstruct) = parse_txt(&text);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[1], "字");
        assert_eq!(reconstruct(chunks), text);
    }

    #[test]
    fn test_parse_txt_empty() {
        let (chunks, recon) = parse_txt("");
        assert!(chunks.is_empty());
        assert_eq!(recon(vec![]), "");
    }

    #[test]
    fn test_parse_txt_basic_paragraphs() {
        let content = "Hello world.\nThis is line 2.\n\nSecond paragraph.\n\nThird paragraph.";
        let (chunks, recon) = parse_txt(content);
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks[0], "Hello world.\nThis is line 2.");
        assert_eq!(chunks[1], "Second paragraph.");
        assert_eq!(chunks[2], "Third paragraph.");

        let translated = vec![
            "你好世界。\n这是第二行。".to_string(),
            "第二段。".to_string(),
            "第三段。".to_string(),
        ];
        let out = recon(translated);
        assert_eq!(out, "你好世界。\n这是第二行。\n\n第二段。\n\n第三段。");
    }

    #[test]
    fn test_parse_txt_preserves_crlf_and_trailing_newlines() {
        let content = "\r\nParagraph 1\r\n\r\nParagraph 2\r\n\r\n";
        let (chunks, recon) = parse_txt(content);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0], "Paragraph 1");
        assert_eq!(chunks[1], "Paragraph 2");

        let translated = vec!["段落 1".to_string(), "段落 2".to_string()];
        let out = recon(translated);
        assert_eq!(out, "\r\n段落 1\r\n\r\n段落 2\r\n\r\n");
    }
}
