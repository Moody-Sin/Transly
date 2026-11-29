use super::txt::parse_txt;
use super::ParsedDocument;
use crate::preserve::{restore_code_blocks, stash_code_blocks};

fn extract_frontmatter(content: &str) -> (&str, &str) {
    if !content.starts_with("---") {
        return ("", content);
    }

    let rest = &content[3..];
    if !rest.starts_with('\n') && !rest.starts_with("\r\n") {
        return ("", content);
    }

    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if offset > 0 && trimmed == "---" {
            let end = 3 + offset + line.len();
            return (&content[..end], &content[end..]);
        }
        offset += line.len();
    }

    ("", content)
}

pub fn parse_md(content: &str) -> ParsedDocument {
    if content.is_empty() {
        return (Vec::new(), Box::new(|_| String::new()));
    }

    let (frontmatter, body) = extract_frontmatter(content);
    let frontmatter_owned = frontmatter.to_string();

    let preserved = stash_code_blocks(body);
    let (chunks, txt_reconstructor) = parse_txt(&preserved.text);
    let stash = preserved.stash;

    let reconstructor = Box::new(move |translated: Vec<String>| {
        let reconstructed_stashed_body = txt_reconstructor(translated);
        let restored_body = restore_code_blocks(&reconstructed_stashed_body, &stash);
        format!("{frontmatter_owned}{restored_body}")
    });

    (chunks, reconstructor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_md_empty() {
        let (chunks, recon) = parse_md("");
        assert!(chunks.is_empty());
        assert_eq!(recon(vec![]), "");
    }

    #[test]
    fn test_parse_md_preserves_yaml_frontmatter() {
        let content = "---\ntitle: Doc Title\nauthor: Alice\n---\n\n# Heading 1\n\nParagraph text.";
        let (chunks, recon) = parse_md(content);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0], "# Heading 1");
        assert_eq!(chunks[1], "Paragraph text.");

        let translated = vec!["# 一级标题".to_string(), "段落正文。".to_string()];
        let out = recon(translated);
        assert_eq!(
            out,
            "---\ntitle: Doc Title\nauthor: Alice\n---\n\n# 一级标题\n\n段落正文。"
        );
    }

    #[test]
    fn test_parse_md_preserves_code_fences_and_inline_code() {
        let content = "Check this `var name` inline.\n\n```rust\nfn main() {\n    println!(\"Hello\");\n}\n```\n\nFinal paragraph.";
        let (chunks, recon) = parse_md(content);
        assert_eq!(chunks.len(), 3);

        let translated = vec![
            chunks[0].replace("Check this", "检查此项"),
            chunks[1].clone(),
            "最终段落。".to_string(),
        ];
        let out = recon(translated);
        assert!(out.contains("检查此项 `var name`"));
        assert!(out.contains("```rust\nfn main() {\n    println!(\"Hello\");\n}\n```"));
        assert!(out.contains("最终段落。"));
    }

    #[test]
    fn test_parse_md_preserves_frontmatter_at_eof_without_trailing_newline() {
        let content = "---\ntitle: Only Metadata\n---";
        let (chunks, recon) = parse_md(content);
        assert!(chunks.is_empty());
        assert_eq!(recon(vec![]), content);
    }
}
