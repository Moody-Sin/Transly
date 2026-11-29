use std::path::Path;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct OfflineEngineStatusDto {
    pub lexicon_entries_count: u32,
    pub has_local_model: bool,
    pub local_model_name: Option<String>,
    pub model_dir: String,
}

const SUPPORTED_MODEL_EXTENSIONS: &[&str] = &["onnx", "bin", "gguf", "model"];

pub fn inspect_local_models(models_dir: &Path) -> (bool, Option<String>) {
    if !models_dir.exists() || !models_dir.is_dir() {
        return (false, None);
    }

    let entries = match std::fs::read_dir(models_dir) {
        Ok(e) => e,
        Err(_) => return (false, None),
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
                if SUPPORTED_MODEL_EXTENSIONS
                    .iter()
                    .any(|&e| e.eq_ignore_ascii_case(ext))
                {
                    let filename = path
                        .file_name()
                        .and_then(|f| f.to_str())
                        .map(|s| s.to_string());
                    return (true, filename);
                }
            }
        }
    }

    (false, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_inspect_local_models_non_existent_dir() {
        let (has_model, name) = inspect_local_models(Path::new("/path/does/not/exist"));
        assert!(!has_model);
        assert!(name.is_none());
    }

    #[test]
    fn test_inspect_local_models_finds_valid_model() {
        let temp_dir =
            std::env::temp_dir().join(format!("transly_model_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&temp_dir);

        let model_file = temp_dir.join("opus-mt-en-zh.onnx");
        let _ = std::fs::write(&model_file, b"dummy onnx content");

        let (has_model, name) = inspect_local_models(&temp_dir);
        assert!(has_model);
        assert_eq!(name.as_deref(), Some("opus-mt-en-zh.onnx"));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
