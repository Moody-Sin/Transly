use serde::{Deserialize, Serialize};

use crate::error::{Error, ErrorKind};

/// 结构化任务错误：kind 供 UI 分类，retryable 供 UI 决定是否显示重试
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskError {
    pub kind: ErrorKind,
    pub message: String,
    pub retryable: bool,
}

/// 错误类别 → 可重试判定的唯一来源。
///
/// 判定原则：只有“重试可能得到不同结果”的瞬时故障才可重试。
/// Input（文本非法）、Auth（缺密钥）重试必然同样失败。
pub fn classify_error(err: &Error) -> TaskError {
    let kind = err.kind();
    let retryable = match kind {
        ErrorKind::Network => true,
        ErrorKind::Engine => engine_error_retryable(&err.to_string()),
        _ => false,
    };
    TaskError {
        kind,
        message: err.to_string(),
        retryable,
    }
}

/// 判定引擎 HTTP 错误是否可重试。
///
/// 只有 429（限流）与 5xx（服务端瞬时故障）重试才可能得到不同结果；
/// 400/401/403/404/413 等是请求本身的问题，重试必然同样失败。
/// 未识别出状态码时保守按可重试处理（网络瞬时故障不会带状态码）。
fn engine_error_retryable(message: &str) -> bool {
    match crate::error::extract_http_status(message) {
        Some(status) => status == 429 || (500..=599).contains(&status),
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;

    #[test]
    fn test_engine_status_controls_retryability() {
        for status in [429, 500, 502, 503, 504] {
            let error = Error::Engine {
                engine: "deepl".into(),
                message: format!("上游返回 HTTP {status}"),
            };
            assert!(classify_error(&error).retryable, "{status} 应可重试");
        }
        for status in [400, 401, 403, 404, 413] {
            let error = Error::Engine {
                engine: "deepl".into(),
                message: format!("上游返回 HTTP {status}"),
            };
            assert!(!classify_error(&error).retryable, "{status} 不应重试");
        }
    }

    #[test]
    fn test_classify_error_retryable_matrix() {
        // 可重试：瞬时故障
        let eng = classify_error(&Error::Engine {
            engine: "deepl".into(),
            message: "rate limit".into(),
        });
        assert!(eng.retryable, "Engine 限流应可重试");
        assert_eq!(eng.kind, ErrorKind::Engine);

        // 不可重试：重试同样结果
        let input = classify_error(&Error::Input("翻译文本过长".into()));
        let auth = classify_error(&Error::MissingCredentials("api_key".into()));
        assert!(!input.retryable, "Input 错误重试必然同样失败");
        assert!(!auth.retryable, "Auth 错误须先配置密钥，重试无意义");
        assert_eq!(input.kind, ErrorKind::Input);
        assert_eq!(auth.kind, ErrorKind::Auth);

        // 不可重试：数据库/内部故障需先修复底层，盲目重试无意义
        let internal = classify_error(&Error::Internal("unexpected".into()));
        assert!(!internal.retryable);
        assert_eq!(internal.kind, ErrorKind::Internal);
    }
}
