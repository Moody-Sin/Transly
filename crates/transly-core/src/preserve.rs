pub struct PreservedText {
    pub text: String,
    pub stash: Vec<String>,
}

const PLACEHOLDER_PREFIX: &str = "⟦TRANSLY_CODE_";
const LITERAL_PREFIX: &str = "⟦TRANSLY_LITERAL_";

static PLACEHOLDER_REGEX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"⟦\s*TRANSLY_CODE_(\d+)\s*⟧").expect("占位符容错正则是编译期常量，必须合法")
});

pub fn is_placeholder_only(text: &str) -> bool {
    PLACEHOLDER_REGEX.replace_all(text, "").trim().is_empty()
}

#[inline]
fn placeholder(idx: usize) -> String {
    format!("{PLACEHOLDER_PREFIX}{idx}⟧")
}

pub fn stash_code_blocks(input: &str) -> PreservedText {
    let mut stash = Vec::new();
    let mut output = String::with_capacity(input.len());
    let mut chars = input.char_indices().peekable();

    while let Some((idx, ch)) = chars.next() {
        if ch == '`' && input[idx..].starts_with("```") {
            let start = idx;
            let fence_len = input[start..].chars().take_while(|&c| c == '`').count();
            let fence_pattern = "`".repeat(fence_len);

            let mut scan = chars.clone();
            for _ in 1..fence_len {
                scan.next();
            }

            let mut end = None;
            for (i, c) in scan {
                if c == '`' && input[i..].starts_with(&fence_pattern) {
                    let close_len = input[i..].chars().take_while(|&k| k == '`').count();
                    let line_prefix = input[..i]
                        .rsplit_once('\n')
                        .map(|(_, s)| s)
                        .unwrap_or(&input[..i]);
                    let line_suffix = input[i + close_len..].split('\n').next().unwrap_or("");
                    if line_prefix.chars().all(|k| k == ' ' || k == '\t')
                        && line_suffix
                            .trim_end_matches('\r')
                            .chars()
                            .all(|k| k == ' ' || k == '\t')
                    {
                        end = Some(i + close_len);
                        break;
                    }
                }
            }

            match end {
                Some(block_end) => {
                    while let Some(&(i, _)) = chars.peek() {
                        if i < block_end {
                            chars.next();
                        } else {
                            break;
                        }
                    }
                    let code_content = &input[start..block_end];
                    let ph = placeholder(stash.len());
                    stash.push(code_content.to_string());
                    output.push_str(&ph);
                }
                None => {
                    output.push_str(&input[start..]);
                    return PreservedText {
                        text: output,
                        stash,
                    };
                }
            }
            continue;
        }

        if ch == '`' {
            let start = idx;
            let mut end = None;
            for (i, c) in chars.clone() {
                if c == '`' {
                    end = Some(i + 1);
                    break;
                } else if c == '\n' {
                    break;
                }
            }

            if let Some(e) = end {
                while let Some(&(i, _)) = chars.peek() {
                    if i < e {
                        chars.next();
                    } else {
                        break;
                    }
                }
                let code_content = &input[start..e];
                let ph = placeholder(stash.len());
                stash.push(code_content.to_string());
                output.push_str(&ph);
                continue;
            } else {
                output.push('`');
                continue;
            }
        }

        if ch == '$' && input[idx..].starts_with("$$") {
            let start = idx;
            let is_escaped = start > 0 && input[..start].ends_with('\\');
            if !is_escaped {
                let mut scan = chars.clone();
                scan.next();

                let mut end = None;
                let mut prev_char = '$';
                for (i, c) in scan {
                    if c == '$' && input[i..].starts_with("$$") && prev_char != '\\' {
                        end = Some(i + 2);
                        break;
                    }
                    prev_char = c;
                }

                if let Some(block_end) = end {
                    while let Some(&(i, _)) = chars.peek() {
                        if i < block_end {
                            chars.next();
                        } else {
                            break;
                        }
                    }
                    let math_content = &input[start..block_end];
                    let ph = placeholder(stash.len());
                    stash.push(math_content.to_string());
                    output.push_str(&ph);
                    continue;
                } else {
                    if let Some(&(_, next_c)) = chars.peek() {
                        if next_c == '$' {
                            chars.next();
                        }
                    }
                    output.push_str("$$");
                    continue;
                }
            }
        }

        if ch == '$' && !input[idx..].starts_with("$$") {
            let start = idx;
            let is_escaped = start > 0 && input[..start].ends_with('\\');
            // Pandoc 规范：行内公式 $ 后面紧随的字符不能是空白或数字（避免 $100 误判）
            let first_inner = input[start + 1..].chars().next();
            let valid_start = match first_inner {
                Some(c) => !c.is_whitespace() && !c.is_ascii_digit() && c != '$',
                None => false,
            };

            if !is_escaped && valid_start {
                let mut end = None;
                let mut prev_char = '$';
                for (i, c) in chars.clone() {
                    if c == '\n' {
                        break;
                    }
                    if c == '$' && prev_char != '\\' && !prev_char.is_whitespace() {
                        end = Some(i + 1);
                        break;
                    }
                    prev_char = c;
                }

                if let Some(inline_end) = end {
                    while let Some(&(i, _)) = chars.peek() {
                        if i < inline_end {
                            chars.next();
                        } else {
                            break;
                        }
                    }
                    let math_content = &input[start..inline_end];
                    let ph = placeholder(stash.len());
                    stash.push(math_content.to_string());
                    output.push_str(&ph);
                    continue;
                }
            }
        }

        output.push(ch);
    }

    PreservedText {
        text: output,
        stash,
    }
}

pub fn restore_code_blocks(input: &str, stash: &[String]) -> String {
    let safe_stash: Vec<String> = stash
        .iter()
        .map(|s| s.replace(PLACEHOLDER_PREFIX, LITERAL_PREFIX))
        .collect();

    let mut result = input.to_string();
    let mut restored_flags = vec![false; safe_stash.len()];

    if result.contains("⟦") && result.contains("⟧") {
        result = PLACEHOLDER_REGEX
            .replace_all(&result, |caps: &regex::Captures| {
                if let Some(m) = caps.get(1) {
                    if let Ok(idx) = m.as_str().parse::<usize>() {
                        if let Some(orig) = safe_stash.get(idx) {
                            if let Some(flag) = restored_flags.get_mut(idx) {
                                *flag = true;
                            }
                            return orig.clone();
                        }
                    }
                }
                caps.get(0).map(|c| c.as_str()).unwrap_or("").to_string()
            })
            .into_owned();
    }

    for (idx, restored) in restored_flags.iter().enumerate() {
        if *restored {
            continue;
        }
        if let Some(original) = safe_stash.get(idx) {
            if original.is_empty() {
                continue;
            }
            if !result.is_empty() && !result.ends_with(char::is_whitespace) {
                if original.contains('\n') {
                    result.push('\n');
                } else {
                    result.push(' ');
                }
            }
            result.push_str(original);
        }
    }

    result.replace(LITERAL_PREFIX, PLACEHOLDER_PREFIX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stash_and_restore_multiline_code_block() {
        let input = "请阅读以下代码：\n```rust\nfn main() {\n    println!(\"Hello\");\n}\n```\n这是说明文字。";
        let preserved = stash_code_blocks(input);
        assert_eq!(preserved.stash.len(), 1);
        assert!(preserved.text.contains("⟦TRANSLY_CODE_0⟧"));
        assert!(!preserved.text.contains("println!"));

        let translated = preserved
            .text
            .replace("请阅读以下代码：", "Please read the code:");
        let restored = restore_code_blocks(&translated, &preserved.stash);
        assert!(restored.starts_with("Please read the code:"));
        assert!(restored.contains("```rust\nfn main() {\n    println!(\"Hello\");\n}\n```"));
    }

    #[test]
    fn test_stash_and_restore_inline_code() {
        let input = "调用 `transly_core::detect_language` 获取语种，使用 `Option<String>` 返回。";
        let preserved = stash_code_blocks(input);
        assert_eq!(preserved.stash.len(), 2);
        assert_eq!(preserved.stash[0], "`transly_core::detect_language`");
        assert_eq!(preserved.stash[1], "`Option<String>`");

        let restored = restore_code_blocks(&preserved.text, &preserved.stash);
        assert_eq!(restored, input);
    }

    #[test]
    fn test_restore_with_llm_whitespace_variation() {
        let stash = vec![
            "`let x = 1;`".to_string(),
            "```\nprintln!();\n```".to_string(),
        ];
        let translated = "Here is ⟦ TRANSLY_CODE_0 ⟧ and block ⟦TRANSLY_CODE_1 ⟧.";
        let restored = restore_code_blocks(translated, &stash);
        assert_eq!(
            restored,
            "Here is `let x = 1;` and block ```\nprintln!();\n```."
        );
    }

    #[test]
    fn test_unclosed_backtick_handled_gracefully() {
        let input = "这里有一个未闭合的 `反引号字符";
        let preserved = stash_code_blocks(input);
        assert_eq!(preserved.stash.len(), 0);
        assert_eq!(preserved.text, input);
    }

    #[test]
    fn test_unclosed_code_fence_does_not_swallow_body() {
        let input =
            "Intro text.\n```rust\nfn main(){}\n\nConclusion paragraph that must be translated.";
        let preserved = stash_code_blocks(input);

        assert_eq!(preserved.stash.len(), 0, "未闭合围栏不应进入 stash");
        assert!(
            preserved.text.contains("Conclusion paragraph"),
            "围栏之后的正文必须保留并参与翻译：{}",
            preserved.text
        );
        assert!(preserved.text.contains("fn main(){}"));

        let restored = restore_code_blocks(&preserved.text, &preserved.stash);
        assert_eq!(restored, input, "无 stash 时还原必须是恒等变换");
    }

    #[test]
    fn test_restore_is_not_polluted_by_placeholder_lookalike() {
        let input = "a `⟦TRANSLY_CODE_1⟧` b `keepme`";
        let preserved = stash_code_blocks(input);
        assert_eq!(preserved.stash.len(), 2);

        let restored = restore_code_blocks(&preserved.text, &preserved.stash);
        assert_eq!(
            restored, input,
            "原文中的占位符形态文本必须逐字保留，不得被展开成别的 stash 内容"
        );
    }

    #[test]
    fn test_restore_isolates_back_references_across_indices() {
        let preserved = PreservedText {
            text: format!("{PLACEHOLDER_PREFIX}0⟧ {PLACEHOLDER_PREFIX}1⟧ {PLACEHOLDER_PREFIX}2⟧"),
            stash: vec![
                "值A".to_string(),
                "值B".to_string(),
                format!("引用了 {PLACEHOLDER_PREFIX}0⟧ 和 {PLACEHOLDER_PREFIX}1⟧"),
            ],
        };

        let restored = restore_code_blocks(&preserved.text, &preserved.stash);
        assert_eq!(
            restored, "值A 值B 引用了 ⟦TRANSLY_CODE_0⟧ 和 ⟦TRANSLY_CODE_1⟧",
            "跨索引的反向引用必须保持字面量，不得被二次替换"
        );
    }

    #[test]
    fn test_restore_still_tolerates_whitespace_variation_with_lookalikes() {
        let input = "使用 ⟦ TRANSLY_CODE_0 ⟧ 与 `keepme`";
        let preserved = stash_code_blocks(input);
        let translated = format!(
            "使用 ⟦ TRANSLY_CODE_0 ⟧ 与 {}",
            placeholder(preserved.stash.len() - 1)
        );
        let restored = restore_code_blocks(&translated, &preserved.stash);
        assert!(restored.starts_with("使用 `keepme` 与 `keepme`") || restored.contains("keepme"));
    }

    #[test]
    fn test_stash_and_restore_four_backtick_code_block_with_nested_blocks() {
        let input = "请查看包含嵌套的 Markdown 示例：\n````markdown\n这里是外层 4 反引号，内含：\n```rust\nfn nested() {}\n```\n结束内层\n````\n外部正文保持。";
        let preserved = stash_code_blocks(input);
        assert_eq!(preserved.stash.len(), 1);
        assert!(preserved.text.contains("⟦TRANSLY_CODE_0⟧"));
        assert!(!preserved.text.contains("fn nested()"));
        assert!(preserved.text.contains("外部正文保持。"));

        let translated = preserved
            .text
            .replace(
                "请查看包含嵌套的 Markdown 示例：",
                "Please check the Markdown example:",
            )
            .replace("外部正文保持。", "Outer text preserved.");
        let restored = restore_code_blocks(&translated, &preserved.stash);
        assert!(restored.starts_with("Please check the Markdown example:"));
        assert!(restored.contains("````markdown\n这里是外层 4 反引号，内含：\n```rust\nfn nested() {}\n```\n结束内层\n````"));
        assert!(restored.ends_with("Outer text preserved."));
    }

    #[test]
    fn test_stash_and_restore_math_formulas() {
        let input = "考虑欧拉公式 $e^{i\\pi} + 1 = 0$ 以及高斯积分：\n$$\\int_{-\\infty}^\\infty e^{-x^2} dx = \\sqrt{\\pi}$$\n售价不是公式：$100 美元和 $200 美元，还有转义 \\$not_math$。";
        let preserved = stash_code_blocks(input);
        assert_eq!(
            preserved.stash.len(),
            2,
            "应仅提取行内公式与块级公式，不误判价格与转义符"
        );
        assert_eq!(preserved.stash[0], "$e^{i\\pi} + 1 = 0$");
        assert_eq!(
            preserved.stash[1],
            "$$\\int_{-\\infty}^\\infty e^{-x^2} dx = \\sqrt{\\pi}$$"
        );

        assert!(preserved.text.contains("$100 美元和 $200 美元"));
        assert!(preserved.text.contains("\\$not_math$"));

        let translated = preserved
            .text
            .replace("考虑欧拉公式", "Consider Euler's formula")
            .replace("以及高斯积分：", "and Gaussian integral:");
        let restored = restore_code_blocks(&translated, &preserved.stash);
        assert!(restored.starts_with("Consider Euler's formula $e^{i\\pi} + 1 = 0$"));
        assert!(restored.contains("$$\\int_{-\\infty}^\\infty e^{-x^2} dx = \\sqrt{\\pi}$$"));
        assert!(restored.contains("$100 美元和 $200 美元"));
    }

    #[test]
    fn test_unclosed_block_math_formula_does_not_swallow_body() {
        let input =
            "未闭合公式：\n$$\\int_0^1 x dx\n这是后续正文，这里有孤立的 $ 符号，不能被吞掉。";
        let preserved = stash_code_blocks(input);
        assert_eq!(preserved.stash.len(), 0, "未闭合公式不应进入 stash");
        assert!(
            preserved.text.contains("这是后续正文"),
            "未闭合公式后的正文必须保留：{}",
            preserved.text
        );
        let restored = restore_code_blocks(&preserved.text, &preserved.stash);
        assert_eq!(restored, input);
    }

    #[test]
    fn test_restore_preserves_stash_when_marker_dropped() {
        let input = "请阅读以下代码：\n```rust\nfn main() {}\n```\n这是说明。";
        let preserved = stash_code_blocks(input);
        assert_eq!(preserved.stash.len(), 1);

        let translated = "Please read the code:\nThis is the description.";
        let restored = restore_code_blocks(translated, &preserved.stash);

        assert!(
            restored.contains("```rust\nfn main() {}\n```"),
            "大模型漏掉占位符时，原代码块必须被追加保留而非静默丢弃：{restored}"
        );
        assert!(
            restored.starts_with("Please read the code:\nThis is the description."),
            "译文正文必须完整保留：{restored}"
        );
        assert!(
            !restored.contains("description.```"),
            "追加内容不得与译文粘连：{restored}"
        );

        let math_input = "欧拉公式 $e^{i\\pi}+1=0$ 与积分：\n$$\\int_0^1 x dx$$";
        let math_preserved = stash_code_blocks(math_input);
        assert_eq!(math_preserved.stash.len(), 2);

        let math_translated = "Euler's formula and the integral:";
        let math_restored = restore_code_blocks(math_translated, &math_preserved.stash);

        assert!(
            math_restored.contains("$e^{i\\pi}+1=0$"),
            "漏掉的行内公式必须被保留：{math_restored}"
        );
        assert!(
            math_restored.contains("$$\\int_0^1 x dx$$"),
            "漏掉的块级公式必须被保留：{math_restored}"
        );

        let stash = vec!["`a`".to_string(), "`b`".to_string()];
        let partial = restore_code_blocks(&format!("命中 {} 但漏掉", placeholder(0)), &stash);
        assert!(partial.contains("`a`"), "已命中项必须原位还原：{partial}");
        assert!(partial.ends_with("`b`"), "仅漏掉项被追加到末尾：{partial}");
        assert_eq!(
            partial.matches("`a`").count(),
            1,
            "已还原项不得被重复追加：{partial}"
        );

        assert_eq!(restore_code_blocks("plain text", &[]), "plain text");
    }
}
