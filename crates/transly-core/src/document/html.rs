//! HTML 网页文档解析与重构
//!
//! 提取 HTML 标签外部的正文文本节点进行翻译，
//! 严格保留所有标签名、属性（class/id/href）、注释以及 script/style 内容。

use super::ParsedDocument;

enum HtmlSegment {
    Raw(std::ops::Range<usize>),
    Text(std::ops::Range<usize>, usize),
}

fn decode_entities(text: &str) -> String {
    let mut parts = text.split('&');
    let mut decoded = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let entity = part.split_once(';').and_then(|(name, rest)| {
            let numbers =
                if let Some(hex) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                    (u32::from_str_radix(hex, 16).ok()?, 0)
                } else if let Some(decimal) = name.strip_prefix('#') {
                    (decimal.parse().ok()?, 0)
                } else {
                    *markup5ever::data::NAMED_ENTITIES.get(&part[..=name.len()])?
                };
            Some((
                char::from_u32(numbers.0)?,
                char::from_u32(numbers.1).filter(|&c| c != '\0'),
                rest,
            ))
        });
        if let Some((first, second, rest)) = entity {
            decoded.push(first);
            decoded.extend(second);
            decoded.push_str(rest);
        } else {
            decoded.push('&');
            decoded.push_str(part);
        }
    }
    decoded
}

/// 只提取正文，并保留原始标签、属性、注释和原始文本元素。
pub fn parse_html(content: &str) -> ParsedDocument {
    let content = content.to_owned();
    let mut chunks = Vec::new();
    let mut segments = Vec::new();
    let mut cursor = 0;
    let mut text_start = 0;
    let mut raw_tag = None;

    let mut push_text = |text: &str, range: std::ops::Range<usize>, raw: bool| {
        if raw || text.trim().is_empty() {
            segments.push(HtmlSegment::Raw(range));
        } else {
            segments.push(HtmlSegment::Text(range, chunks.len()));
            chunks.push(decode_entities(text));
        }
    };
    while let Some(relative) = content[cursor..].find('<') {
        let start = cursor + relative;
        cursor = start + 1;
        let tail = &content[cursor..];
        let name_start = tail.strip_prefix('/').unwrap_or(tail);
        let name_end = name_start
            .find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
            .unwrap_or(name_start.len());
        let name = &name_start[..name_end];
        if let Some(raw) = raw_tag {
            if !tail.starts_with('/') || !name.eq_ignore_ascii_case(raw) {
                continue;
            }
        } else if !name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && !tail.starts_with(['!', '?'])
        {
            continue;
        }

        let end = if let Some(comment) = tail.strip_prefix("!--") {
            comment
                .find("-->")
                .map_or(content.len(), |end| cursor + 3 + end + 3)
        } else {
            let mut quote = None;
            tail.bytes()
                .position(|byte| match (quote, byte) {
                    (Some(open), close) if open == close => {
                        quote = None;
                        false
                    }
                    (None, b'\'' | b'"') => {
                        quote = Some(byte);
                        false
                    }
                    (None, b'>') => true,
                    _ => false,
                })
                .map_or(content.len(), |end| cursor + end + 1)
        };
        if start > text_start {
            push_text(
                &content[text_start..start],
                text_start..start,
                raw_tag.is_some(),
            );
        }
        // 由同一闭包记录原始区间，保持标记与正文的顺序。
        push_text(&content[start..end], start..end, true);
        raw_tag = if tail.starts_with('/') {
            None
        } else {
            [
                "script",
                "style",
                "textarea",
                "xmp",
                "iframe",
                "noembed",
                "noframes",
                "plaintext",
            ]
            .into_iter()
            .find(|tag| name.eq_ignore_ascii_case(tag))
        };
        cursor = end;
        text_start = end;
    }
    if text_start < content.len() {
        push_text(
            &content[text_start..],
            text_start..content.len(),
            raw_tag.is_some(),
        );
    }

    let reconstructor = Box::new(move |translated: Vec<String>| {
        let mut out = String::with_capacity(content.len());
        for segment in &segments {
            match segment {
                HtmlSegment::Raw(range) => out.push_str(&content[range.clone()]),
                HtmlSegment::Text(range, idx) => {
                    let original = &content[range.clone()];
                    match translated.get(*idx) {
                        Some(text) if *text != decode_entities(original) => {
                            for ch in text.chars() {
                                match ch {
                                    '&' => out.push_str("&amp;"),
                                    '<' => out.push_str("&lt;"),
                                    '>' => out.push_str("&gt;"),
                                    _ => out.push(ch),
                                }
                            }
                        }
                        _ => out.push_str(original),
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
    fn preserves_quoted_attributes_and_escapes_translated_text() {
        let source = r#"<p title="a > b">Fish &amp; chips</p><script>if (a < b) x++;</script>"#;
        let (chunks, reconstruct) = parse_html(source);
        assert_eq!(chunks, ["Fish & chips"]);
        assert_eq!(reconstruct(chunks), source);
        let (_, reconstruct) = parse_html(source);
        assert_eq!(
            reconstruct(vec!["鱼 & <薯条>".into()]),
            r#"<p title="a > b">鱼 &amp; &lt;薯条&gt;</p><script>if (a < b) x++;</script>"#,
        );
    }

    #[test]
    fn test_parse_html_preserves_tags_and_scripts() {
        let html = r#"<!DOCTYPE html>
<html>
<head>
  <style>body { color: red; }</style>
  <script>const x = "do not translate";</script>
</head>
<body>
  <h1>Page Title</h1>
  <p class="intro">Welcome to our site.</p>
</body>
</html>"#;

        let (chunks, recon) = parse_html(html);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0], "Page Title");
        assert_eq!(chunks[1], "Welcome to our site.");

        let translated = vec!["页面标题".to_string(), "欢迎来到我们的网站。".to_string()];
        let out = recon(translated);

        assert!(out.contains("<h1>页面标题</h1>"));
        assert!(out.contains("<p class=\"intro\">欢迎来到我们的网站。</p>"));
        assert!(out.contains("const x = \"do not translate\";"));
        assert!(out.contains("body { color: red; }"));
    }
}
