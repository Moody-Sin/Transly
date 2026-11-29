pub fn detect_language(text: &str) -> Option<&'static str> {
    let mut cjk_count = 0usize;
    let mut kana_count = 0usize;
    let mut hangul_count = 0usize;
    let mut latin_count = 0usize;
    let mut cyrillic_count = 0usize;
    let mut arabic_count = 0usize;

    for ch in text.chars() {
        match ch {
            '\u{3040}'..='\u{309F}' | '\u{30A0}'..='\u{30FF}' => kana_count += 1,
            '\u{AC00}'..='\u{D7AF}' | '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' => {
                hangul_count += 1
            }
            '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' | '\u{F900}'..='\u{FAFF}' => {
                cjk_count += 1
            }
            '\u{0400}'..='\u{04FF}' => cyrillic_count += 1,
            '\u{0600}'..='\u{06FF}' => {
                if ch.is_alphabetic() {
                    arabic_count += 1
                }
            }
            'a'..='z' | 'A'..='Z' | '\u{00C0}'..='\u{024F}' => latin_count += 1,
            _ => {}
        }
    }

    let total_chars =
        cjk_count + kana_count + hangul_count + latin_count + cyrillic_count + arabic_count;
    if total_chars == 0 {
        return None;
    }

    if kana_count > 0 {
        return Some("ja");
    }

    if hangul_count > 0 && hangul_count >= cjk_count {
        return Some("ko");
    }

    if arabic_count > 0 && arabic_count >= total_chars / 2 {
        return Some("ar");
    }

    if cyrillic_count > 0 && cyrillic_count >= total_chars / 2 {
        return Some("ru");
    }

    let weighted_cjk = (cjk_count as f64) * 4.0;
    let latin_score = latin_count as f64;

    if weighted_cjk > latin_score {
        Some("zh-CN")
    } else if latin_count > 0 {
        Some(detect_latin_sublanguage(text))
    } else {
        None
    }
}

fn detect_latin_sublanguage(text: &str) -> &'static str {
    let mut de_score = 0usize;
    let mut fr_score = 0usize;
    let mut es_score = 0usize;

    for ch in text.chars() {
        match ch {
            'ä' | 'Ä' | 'ö' | 'Ö' | 'ü' | 'Ü' | 'ß' => de_score += 3,
            'é' | 'É' | 'è' | 'È' | 'ê' | 'Ê' | 'à' | 'À' | 'ç' | 'Ç' | 'ù' | 'Ù' | 'ô' | 'Ô' => {
                fr_score += 3
            }
            'ñ' | 'Ñ' | '¿' | '¡' => es_score += 3,
            _ => {}
        }
    }

    for word in text.split(|c: char| !c.is_alphabetic()) {
        if word.is_empty() {
            continue;
        }
        let w = word.to_lowercase();
        match w.as_str() {
            "bonjour" | "merci" | "oui" | "avec" | "dans" | "pour" | "vous" | "nous" | "elle"
            | "sont" => fr_score += 5,
            "guten" | "danke" | "bitte" | "nicht" | "oder" | "aber" | "sehr" | "wenn" | "auch" => {
                de_score += 5
            }
            "hola" | "gracias" | "amigo" | "buenos" | "dias" | "como" | "pero" | "todos" => {
                es_score += 5
            }
            _ => {}
        }
    }

    if de_score > 0 && de_score >= fr_score && de_score >= es_score {
        "de"
    } else if fr_score > 0 && fr_score >= de_score && fr_score >= es_score {
        "fr"
    } else if es_score > 0 {
        "es"
    } else {
        "en"
    }
}

pub fn resolve_smart_target_lang(source_text: &str, user_target_lang: &str) -> String {
    let clean_target = user_target_lang.trim();
    let detected = match detect_language(source_text) {
        Some(d) => d,
        None => return clean_target.to_string(),
    };

    let is_target_chinese = is_chinese_code(clean_target);
    let is_target_english = is_english_code(clean_target);

    if is_target_chinese {
        if detected == "zh-CN" {
            "en".to_string()
        } else {
            clean_target.to_string()
        }
    } else if is_target_english {
        if detected == "en" {
            "zh-CN".to_string()
        } else {
            clean_target.to_string()
        }
    } else {
        clean_target.to_string()
    }
}

fn is_chinese_code(lang: &str) -> bool {
    matches!(
        lang.to_lowercase().as_str(),
        "zh" | "zh-cn" | "zh-hans" | "zh-tw" | "zh-hant"
    )
}

fn is_english_code(lang: &str) -> bool {
    matches!(lang.to_lowercase().as_str(), "en" | "en-us" | "en-gb")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_language_chinese() {
        assert_eq!(detect_language("你好，世界！这是一个测试"), Some("zh-CN"));
        assert_eq!(detect_language("使用 Rust 编写高性能软件"), Some("zh-CN"));
        assert_eq!(
            detect_language("请使用 resolve_smart_target_lang 进行推断"),
            Some("zh-CN")
        );
    }

    #[test]
    fn test_detect_language_english() {
        assert_eq!(detect_language("Hello world, this is a test."), Some("en"));
        assert_eq!(
            detect_language("Fast and lightweight translation tool"),
            Some("en")
        );
    }

    #[test]
    fn test_detect_language_japanese_and_korean() {
        assert_eq!(detect_language("こんにちは世界"), Some("ja"));
        assert_eq!(detect_language("안녕하세요 세계"), Some("ko"));
    }

    #[test]
    fn test_detect_language_empty_and_symbols() {
        assert_eq!(detect_language(""), None);
        assert_eq!(detect_language("   123456 !!! ??? --- "), None);
    }

    #[test]
    fn test_detect_language_russian_and_arabic() {
        assert_eq!(detect_language("Привет мир"), Some("ru"));
        assert_eq!(detect_language("مرحبا بالعالم"), Some("ar"));
    }

    #[test]
    fn test_arabic_indic_digits_are_not_arabic_language() {
        assert_eq!(detect_language("١٢٣٤٥٦"), None);
        assert_eq!(detect_language("123456"), None);
    }

    #[test]
    fn test_resolve_smart_target_lang_when_user_target_is_chinese() {
        assert_eq!(resolve_smart_target_lang("你好世界", "zh-CN"), "en");
        assert_eq!(resolve_smart_target_lang("Hello world", "zh-CN"), "zh-CN");
        assert_eq!(resolve_smart_target_lang("こんにちは", "zh-CN"), "zh-CN");
        assert_eq!(resolve_smart_target_lang("Привет мир", "zh-CN"), "zh-CN");
    }

    #[test]
    fn test_resolve_smart_target_lang_when_user_target_is_english() {
        assert_eq!(resolve_smart_target_lang("Hello world", "en"), "zh-CN");
        assert_eq!(resolve_smart_target_lang("你好世界", "en"), "en");
        assert_eq!(resolve_smart_target_lang("こんにちは", "en"), "en");
    }

    #[test]
    fn test_detect_language_european_latin() {
        assert_eq!(detect_language("Bonjour tout le monde"), Some("fr"));
        assert_eq!(detect_language("Guten Tag, wie geht es Ihnen?"), Some("de"));
        assert_eq!(detect_language("Hola amigo, buenos dias"), Some("es"));
        assert_eq!(detect_language("über Straße"), Some("de"));
    }

    #[test]
    fn test_resolve_smart_target_lang_european_when_target_is_english() {
        assert_eq!(
            resolve_smart_target_lang("Bonjour tout le monde", "en"),
            "en"
        );
        assert_eq!(resolve_smart_target_lang("Guten Tag", "en"), "en");
        assert_eq!(resolve_smart_target_lang("Hola amigo", "en"), "en");
    }

    #[test]
    fn test_resolve_smart_target_lang_fallback_on_unrecognized() {
        assert_eq!(resolve_smart_target_lang("12345 ???", "zh-CN"), "zh-CN");
        assert_eq!(resolve_smart_target_lang("", "en"), "en");
    }

    #[test]
    fn test_resolve_smart_target_lang_respects_explicit_non_chinese_target() {
        let cases: &[(&str, &str, &str)] = &[
            ("こんにちは、元気ですか", "ja", "ja"),
            ("Bonjour tout le monde", "fr", "fr"),
            ("Guten Tag, wie geht es", "de", "de"),
            ("Hola amigo, buenos dias", "es", "es"),
            ("Здравствуйте, как дела", "ru", "ru"),
            ("こんにちは", "zh-CN", "zh-CN"),
            ("Hello world", "ja", "ja"),
            ("Hello world", "de", "de"),
            ("こんにちは", "ja-JP", "ja-JP"),
            ("Bonjour", "fr-FR", "fr-FR"),
        ];

        for (text, target, expected) in cases {
            assert_eq!(
                resolve_smart_target_lang(text, target),
                *expected,
                "目标语言 {target} 下的源文本 {text:?} 目标语言被错误改写"
            );
        }
    }

    #[test]
    fn test_resolve_smart_target_lang_bidirectional_pair_preserved() {
        assert_eq!(resolve_smart_target_lang("今天天气很好", "zh-CN"), "en");
        assert_eq!(resolve_smart_target_lang("今天天气很好", "zh"), "en");
        assert_eq!(
            resolve_smart_target_lang("The weather is nice", "zh-CN"),
            "zh-CN"
        );
        assert_eq!(
            resolve_smart_target_lang("The weather is nice", "en"),
            "zh-CN"
        );
        assert_eq!(
            resolve_smart_target_lang("Bonjour tout le monde", "en"),
            "en"
        );
        assert_eq!(resolve_smart_target_lang("こんにちは", "en"), "en");
    }
}
