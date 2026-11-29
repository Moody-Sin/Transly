use aho_corasick::{AhoCorasick, MatchKind};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

#[derive(Debug, Clone)]
struct TermMeta {
    source: String,
    target: String,
    match_case: bool,
    word_boundary: bool,
}

#[derive(Debug)]
struct Compiled {
    ac: AhoCorasick,
    metas: Vec<TermMeta>,
    targets: std::collections::HashSet<String>,
}

#[derive(Debug, Default)]
pub struct Glossary {
    terms: HashMap<String, TermMeta>,
    dirty: AtomicBool,
    compiled: RwLock<Option<Arc<Compiled>>>,
}

impl Clone for Glossary {
    fn clone(&self) -> Self {
        Self {
            terms: self.terms.clone(),
            dirty: AtomicBool::new(true),
            compiled: RwLock::new(None),
        }
    }
}

#[inline]
fn is_word_char(c: char) -> bool {
    (c.is_alphanumeric() && !is_cjk(c)) || c == '_'
}

fn has_word_boundaries(src: &str) -> bool {
    !src.chars().any(is_cjk)
}

#[inline]
fn is_cjk(c: char) -> bool {
    matches!(
        c as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xAC00..=0xD7A3
    )
}

impl Glossary {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, source: impl Into<String>, target: impl Into<String>) {
        self.insert_with_options(source, target, true);
    }

    pub fn insert_with_options(
        &mut self,
        source: impl Into<String>,
        target: impl Into<String>,
        match_case: bool,
    ) {
        let src = source.into();
        let tgt = target.into();

        if src.trim().is_empty() {
            return;
        }

        let word_boundary = has_word_boundaries(&src)
            && src.chars().next().map(is_word_char).unwrap_or(false)
            && src.chars().next_back().map(is_word_char).unwrap_or(false);

        self.terms.insert(
            src.clone(),
            TermMeta {
                source: src,
                target: tgt,
                match_case,
                word_boundary,
            },
        );
        self.dirty.store(true, Ordering::Relaxed);
    }

    pub fn remove(&mut self, source: &str) -> bool {
        if self.terms.remove(source).is_some() {
            self.dirty.store(true, Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    fn ensure_compiled(&self) -> Option<Arc<Compiled>> {
        if !self.dirty.load(Ordering::Acquire) {
            if let Ok(guard) = self.compiled.read() {
                if let Some(c) = guard.as_ref() {
                    return Some(Arc::clone(c));
                }
            }
        }

        let mut guard = self.compiled.write().ok()?;
        if !self.dirty.load(Ordering::Acquire) {
            if let Some(c) = guard.as_ref() {
                return Some(Arc::clone(c));
            }
        }

        let built = Arc::new(self.build_compiled()?);
        *guard = Some(Arc::clone(&built));
        self.dirty.store(false, Ordering::Release);
        Some(built)
    }

    fn build_compiled(&self) -> Option<Compiled> {
        let mut metas: Vec<TermMeta> = self.terms.values().cloned().collect();
        metas.sort_by(|a, b| {
            b.source
                .len()
                .cmp(&a.source.len())
                .then_with(|| b.match_case.cmp(&a.match_case))
                .then_with(|| a.source.cmp(&b.source))
        });

        let patterns: Vec<&str> = metas.iter().map(|m| m.source.as_str()).collect();

        let ac = AhoCorasick::builder()
            .match_kind(MatchKind::Standard)
            .ascii_case_insensitive(true)
            .build(&patterns)
            .ok()?;

        let targets = metas.iter().map(|m| m.target.clone()).collect();

        Some(Compiled { ac, metas, targets })
    }

    pub fn apply(&self, text: &str) -> String {
        self.apply_with(text, false)
    }

    pub fn apply_to_translation(&self, text: &str) -> String {
        self.apply_with(text, true)
    }

    fn apply_with(&self, text: &str, skip_existing_targets: bool) -> String {
        if self.terms.is_empty() || text.is_empty() {
            return text.to_string();
        }

        let compiled = match self.ensure_compiled() {
            Some(c) => c,
            None => return text.to_string(),
        };
        let Compiled { ac, metas, targets } = &*compiled;

        struct CandidateMatch<'a> {
            start: usize,
            end: usize,
            pattern_idx: usize,
            target: &'a str,
        }

        let mut valid_matches = Vec::new();

        for mat in ac.find_overlapping_iter(text) {
            let pattern_idx = mat.pattern().as_usize();
            let meta = &metas[pattern_idx];
            let matched_slice = &text[mat.start()..mat.end()];

            if meta.match_case && matched_slice != meta.source.as_str() {
                continue;
            }

            if skip_existing_targets && targets.contains(&meta.source) {
                continue;
            }

            if meta.word_boundary {
                let is_left_boundary = if mat.start() == 0 {
                    true
                } else {
                    let prev_char = text[..mat.start()].chars().next_back().unwrap_or(' ');
                    !is_word_char(prev_char)
                };

                let is_right_boundary = if mat.end() >= text.len() {
                    true
                } else {
                    let next_char = text[mat.end()..].chars().next().unwrap_or(' ');
                    !is_word_char(next_char)
                };

                if !is_left_boundary || !is_right_boundary {
                    continue;
                }
            }

            valid_matches.push(CandidateMatch {
                start: mat.start(),
                end: mat.end(),
                pattern_idx,
                target: &meta.target,
            });
        }

        valid_matches.sort_by(|a, b| {
            a.start
                .cmp(&b.start)
                .then_with(|| (b.end - b.start).cmp(&(a.end - a.start)))
                .then_with(|| a.pattern_idx.cmp(&b.pattern_idx))
        });

        let mut output = String::with_capacity(text.len());
        let mut last_idx = 0;

        for m in valid_matches {
            if m.start < last_idx {
                continue;
            }
            output.push_str(&text[last_idx..m.start]);
            output.push_str(m.target);
            last_idx = m.end;
        }

        output.push_str(&text[last_idx..]);
        output
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    pub fn apply_to_translation_preserving_code(&self, text: &str) -> String {
        if self.is_empty() || text.is_empty() {
            return text.to_string();
        }
        let preserved = crate::preserve::stash_code_blocks(text);
        let applied = self.apply_to_translation(&preserved.text);
        crate::preserve::restore_code_blocks(&applied, &preserved.stash)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_glossary_dollar_sign_literal() {
        let mut glossary = Glossary::new();
        glossary.insert("USD", "$100");

        let text = "Pay in USD now";
        let result = glossary.apply(text);
        assert_eq!(result, "Pay in $100 now");
    }
    #[test]
    fn test_translation_apply_skips_reverse_term_rewrite() {
        let mut g = Glossary::new();
        g.insert("apple", "苹果");
        g.insert("苹果", "Apple");

        assert_eq!(g.apply("I like apple"), "I like 苹果");

        assert_eq!(g.apply_to_translation("我喜欢苹果"), "我喜欢苹果");

        assert_eq!(
            g.apply_to_translation("I like apple"),
            "I like 苹果",
            "未翻译的源术语在译文端必须仍能被纠正"
        );
    }

    #[test]
    fn test_translation_apply_skips_fully_symmetric_term_pairs() {
        let mut g = Glossary::new();
        g.insert("苹果", "Apple");
        g.insert("Apple", "苹果");

        assert_eq!(g.apply_to_translation("我想要苹果"), "我想要苹果");
        assert_eq!(g.apply_to_translation("I want Apple"), "I want Apple");
    }

    #[test]
    fn test_translation_apply_still_replaces_untranslated_source_term() {
        let mut g = Glossary::new();
        g.insert("pipeline", "流水线");

        assert_eq!(
            g.apply_to_translation("配置 pipeline 后重试"),
            "配置 流水线 后重试"
        );
    }

    #[test]
    fn test_glossary_same_length_deterministic() {
        let mut g1 = Glossary::new();
        g1.insert("cat", "猫");
        g1.insert("dog", "狗");

        let mut g2 = Glossary::new();
        g2.insert("dog", "狗");
        g2.insert("cat", "猫");

        let text = "a cat and a dog";
        assert_eq!(g1.apply(text), g2.apply(text));
    }

    #[test]
    fn test_glossary_apply_order() {
        let mut glossary = Glossary::new();
        glossary.insert("deep", "深的");
        glossary.insert("deep learning", "深度学习");

        let text = "I study deep learning";
        let result = glossary.apply(text);
        assert_eq!(result, "I study 深度学习");
    }

    #[test]
    fn test_glossary_case_insensitive() {
        let mut glossary = Glossary::new();
        glossary.insert_with_options("agent", "智能体", false);
        glossary.insert_with_options("NLP", "自然语言处理", false);

        let text = "The autonomous Agent and nlp model";
        let result = glossary.apply(text);
        assert_eq!(result, "The autonomous 智能体 and 自然语言处理 model");
    }

    #[test]
    fn test_glossary_case_sensitive_default() {
        let mut glossary = Glossary::new();
        glossary.insert("Apple", "苹果公司");

        let text = "I eat an apple from Apple";
        let result = glossary.apply(text);
        assert_eq!(result, "I eat an apple from 苹果公司");
    }

    #[test]
    fn test_glossary_cascade_prevention() {
        let mut glossary = Glossary::new();
        glossary.insert("source", "my target output");
        glossary.insert("target", "目标");

        let text = "this is source text";
        let result = glossary.apply(text);
        assert_eq!(
            result, "this is my target output text",
            "已替换的内容不应被后续术语再次级联替换"
        );
    }

    #[test]
    fn test_glossary_boundary_check() {
        let mut glossary = Glossary::new();
        glossary.insert("cat", "猫");
        glossary.insert("deep learning", "深度学习");

        let text = "scatter the cat in bobcat";
        let result = glossary.apply(text);
        assert_eq!(result, "scatter the 猫 in bobcat");

        let phrase_text = "nondeep learning and deep learningpro versus real deep learning here";
        assert_eq!(
            glossary.apply(phrase_text),
            "nondeep learning and deep learningpro versus real 深度学习 here"
        );
    }

    #[test]
    fn test_glossary_case_sensitive_and_insensitive_shadowing() {
        let mut glossary = Glossary::new();
        glossary.insert_with_options("Apple", "苹果公司", true);
        glossary.insert_with_options("apple", "苹果水果", true);
        let text = "I eat an apple from Apple";
        let result = glossary.apply(text);
        assert_eq!(result, "I eat an 苹果水果 from 苹果公司");
    }

    #[test]
    fn test_glossary_cjk_forced_replacement() {
        let mut glossary = Glossary::new();
        glossary.insert("机器", "装置");

        assert_eq!(
            glossary.apply("机器学习和机器视觉"),
            "装置学习和装置视觉",
            "无词边界书写系统按全局强制语义替换"
        );
        assert_eq!(glossary.apply("这台机器很好"), "这台装置很好");
        assert_eq!(glossary.apply("机器。"), "装置。");
    }

    #[test]
    fn test_glossary_non_ascii_latin_boundary() {
        let mut glossary = Glossary::new();
        glossary.insert("café", "咖啡");

        assert_eq!(
            glossary.apply("a caféteria menu"),
            "a caféteria menu",
            "café 不得命中更长单词 caféteria 的内部"
        );
        assert_eq!(glossary.apply("I want a café"), "I want a 咖啡");
        assert_eq!(glossary.apply("the café, and café"), "the 咖啡, and 咖啡");
    }

    #[test]
    fn test_glossary_cache_invalidated_on_insert() {
        let mut glossary = Glossary::new();
        glossary.insert("alpha", "甲");
        assert_eq!(glossary.apply("alpha beta"), "甲 beta");

        glossary.insert("beta", "乙");
        assert_eq!(glossary.apply("alpha beta"), "甲 乙");

        glossary.insert("beta gamma", "乙丙");
        assert_eq!(glossary.apply("alpha beta gamma"), "甲 乙丙");
    }

    #[test]
    fn test_glossary_cjk_english_boundary() {
        let mut glossary = Glossary::new();
        glossary.insert("Rust", "锈语言");
        glossary.insert("AI", "人工智能");

        assert_eq!(glossary.apply("用Rust重构"), "用锈语言重构");
        assert_eq!(glossary.apply("学Rust语言"), "学锈语言语言");
        assert_eq!(glossary.apply("这个AI模型很强"), "这个人工智能模型很强");

        assert_eq!(glossary.apply("吃Crust面包"), "吃Crust面包");
        assert_eq!(glossary.apply("正在Rusting生锈"), "正在Rusting生锈");
    }

    #[test]
    fn test_glossary_clone_resets_compiled_cache() {
        let mut glossary = Glossary::new();
        glossary.insert("cat", "猫");
        assert_eq!(glossary.apply("cat"), "猫");

        let cloned = glossary.clone();
        assert_eq!(cloned.apply("cat"), "猫");

        let mut cloned2 = cloned.clone();
        cloned2.insert("cat", "猫咪");
        assert_eq!(cloned2.apply("cat"), "猫咪");
        assert_eq!(cloned.apply("cat"), "猫");
    }

    #[test]
    fn test_glossary_remove_incremental() {
        let mut glossary = Glossary::new();
        glossary.insert("cat", "猫");
        glossary.insert("dog", "狗");
        assert_eq!(glossary.apply("cat and dog"), "猫 and 狗");

        assert!(glossary.remove("cat"));
        assert!(!glossary.remove("not_exist"));
        assert_eq!(glossary.apply("cat and dog"), "cat and 狗");
    }
}
