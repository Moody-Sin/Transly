use serde::{Deserialize, Serialize};
use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Input,
    Auth,
    Network,
    Engine,
    Internal,
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("输入错误: {0}")]
    Input(String),

    #[error("网络请求错误: {0}")]
    Network(#[from] reqwest::Error),

    #[error("网络请求错误: {0}")]
    NetworkMessage(String),

    #[error("缓存/数据库错误: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("序列化错误: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("翻译引擎错误 [{engine}]: {message}")]
    Engine { engine: String, message: String },

    #[error("未配置密钥或参数: {0}")]
    MissingCredentials(String),

    #[error("内部错误: {0}")]
    Internal(String),
}

impl Error {
    pub fn kind(&self) -> ErrorKind {
        match self {
            Error::Input(_) => ErrorKind::Input,
            Error::MissingCredentials(_) => ErrorKind::Auth,
            Error::Network(_) => ErrorKind::Network,
            Error::Engine { .. } => ErrorKind::Engine,
            Error::Database(_) | Error::Serialization(_) | Error::Internal(_) => {
                ErrorKind::Internal
            }
            Error::NetworkMessage(_) => ErrorKind::Network,
        }
    }

    pub fn clone_for_batch(&self) -> Self {
        match self {
            Error::Input(msg) => Error::Input(msg.clone()),
            Error::MissingCredentials(msg) => Error::MissingCredentials(msg.clone()),
            Error::Engine { engine, message } => Error::Engine {
                engine: engine.clone(),
                message: message.clone(),
            },
            Error::Network(err) => Error::NetworkMessage(err.to_string()),
            Error::NetworkMessage(msg) => Error::NetworkMessage(msg.clone()),
            Error::Database(err) => Error::Internal(err.to_string()),
            Error::Serialization(err) => Error::Internal(err.to_string()),
            Error::Internal(msg) => Error::Internal(msg.clone()),
        }
    }
}

pub fn extract_http_status(message: &str) -> Option<u16> {
    if let Some(pos) = message.find("HTTP ") {
        let digits: String = message[pos + 5..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        if let Ok(status) = digits.parse::<u16>() {
            return Some(status);
        }
    }
    let paren = message.rfind('(')?;
    let digits: String = message[paren + 1..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u16>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_kind_mapping() {
        let err_input = Error::Input("翻译文本过长".into());
        assert_eq!(err_input.kind(), ErrorKind::Input);

        let err_auth = Error::MissingCredentials("api_key".into());
        assert_eq!(err_auth.kind(), ErrorKind::Auth);

        let err_engine = Error::Engine {
            engine: "deepl".into(),
            message: "rate limit".into(),
        };
        assert_eq!(err_engine.kind(), ErrorKind::Engine);

        let err_internal = Error::Internal("unexpected".into());
        assert_eq!(err_internal.kind(), ErrorKind::Internal);
    }

    #[test]
    fn test_extract_http_status() {
        assert_eq!(extract_http_status("上游返回 HTTP 429"), Some(429));
        assert_eq!(extract_http_status("DeepL API 批量错误 (401)"), Some(401));
        assert_eq!(extract_http_status("LLM API 响应错误 (503)"), Some(503));
        assert_eq!(extract_http_status("网络连接超时"), None);
        assert_eq!(extract_http_status("批量错误"), None);
    }
}
