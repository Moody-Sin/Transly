pub fn validate_language_code(lang: &str) -> bool {
    let clean = lang.trim();
    if clean.is_empty() || clean.len() > 10 {
        return false;
    }

    matches!(
        clean.to_lowercase().as_str(),
        "auto"
            | "zh"
            | "zh-cn"
            | "zh-tw"
            | "zh-hans"
            | "zh-hant"
            | "en"
            | "en-us"
            | "en-gb"
            | "ja"
            | "ko"
            | "fr"
            | "de"
            | "es"
            | "ru"
            | "it"
            | "pt"
            | "pt-br"
            | "pt-pt"
            | "nl"
            | "pl"
            | "ar"
            | "sv"
            | "tr"
            | "vi"
            | "uk"
    )
}

pub fn validate_engine_id(engine: &str) -> bool {
    let clean = engine.trim().to_lowercase();
    if clean.is_empty() {
        return true;
    }
    matches!(
        clean.as_str(),
        "google" | "google_web" | "deepl" | "openai" | "deepseek" | "offline"
    )
}

pub fn validate_language_pair(source_lang: &str, target_lang: &str) -> crate::Result<()> {
    let source_lang = source_lang.trim();
    let target_lang = target_lang.trim();
    if !source_lang.is_empty() && !validate_language_code(source_lang) {
        return Err(crate::Error::Input("无效或不受支持的源语言代码".into()));
    }
    if !validate_language_code(target_lang) || target_lang.eq_ignore_ascii_case("auto") {
        return Err(crate::Error::Input("无效或不受支持的目标语言代码".into()));
    }
    Ok(())
}

pub fn validate_translation_input(
    text: &str,
    source_lang: &str,
    target_lang: &str,
) -> crate::Result<()> {
    if text.trim().is_empty() {
        return Err(crate::Error::Input("翻译文本不能为空".into()));
    }
    if text.chars().count() > crate::MAX_ITEM_CHARS {
        return Err(crate::Error::Input(format!(
            "翻译文本过长 (单次最大限制 {} 字符)",
            crate::MAX_ITEM_CHARS
        )));
    }
    validate_language_pair(source_lang, target_lang)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_engine_id_validation() {
        assert!(validate_engine_id("google"));
        assert!(validate_engine_id("deepl"));
        assert!(validate_engine_id("deepseek"));
        assert!(validate_engine_id("openai"));
        assert!(validate_engine_id(""));

        assert!(!validate_engine_id("unknown_engine"));
        assert!(!validate_engine_id("baidu"));
    }

    #[test]
    fn test_language_code_validation() {
        assert!(validate_language_code("auto"));
        assert!(validate_language_code("zh-CN"));
        assert!(validate_language_code("en"));
        assert!(validate_language_code("ja"));
        assert!(validate_language_code("fr"));

        assert!(!validate_language_code(""));
        assert!(!validate_language_code("a"));
        assert!(!validate_language_code(
            "very_long_invalid_language_code_injection"
        ));
        assert!(!validate_language_code("zh<script>"));
    }

    #[test]
    fn test_language_pair_trims_before_rejecting_auto_target() {
        assert!(validate_language_pair("  auto  ", "  zh-CN  ").is_ok());
        assert!(validate_language_pair("  en  ", "  auto  ").is_err());
    }

    #[test]
    fn test_translation_input_validation() {
        assert!(validate_translation_input("Hello", "auto", "zh-CN").is_ok());
        assert!(validate_translation_input("", "auto", "zh-CN").is_err());
        assert!(validate_translation_input("Hello", "auto", "auto").is_err());
        assert!(validate_translation_input("Hello", "invalid#lang", "zh-CN").is_err());
        assert_eq!(
            validate_translation_input("", "auto", "zh-CN")
                .unwrap_err()
                .kind(),
            crate::ErrorKind::Input
        );
    }

    #[test]
    fn test_language_pair_shared_by_ipc_and_http() {
        assert!(validate_language_pair("auto", "zh-CN").is_ok());
        assert!(validate_language_pair("en", "ja").is_ok());
        assert!(validate_language_pair("auto", "auto").is_err());
        assert!(validate_language_pair("invalid#lang", "zh-CN").is_err());
        assert!(validate_language_pair("auto", "zh<script>").is_err());
    }
}
