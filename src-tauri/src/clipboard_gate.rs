use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

const MIN_CLIPBOARD_CHARS: usize = 2;

pub fn should_emit(last: &Mutex<String>, current: &str) -> bool {
    should_emit_excluding(last, current, None)
}

pub fn should_emit_excluding(last: &Mutex<String>, current: &str, excluded: Option<&str>) -> bool {
    let trimmed = current.trim();
    if trimmed.chars().count() < MIN_CLIPBOARD_CHARS {
        return false;
    }
    if excluded.is_some_and(|value| !value.is_empty() && value.trim() == trimmed) {
        return false;
    }
    let mut guard = match last.lock() {
        Ok(g) => g,
        Err(_) => return false,
    };
    if *guard == trimmed {
        return false;
    }
    *guard = trimmed.to_string();
    true
}

pub fn is_selection_in_progress(flag: &AtomicUsize) -> bool {
    flag.load(Ordering::SeqCst) > 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnchangedFallback {
    ReturnLastSeen,
    /// 无法区分「未选中文本」与「所选内容恰好等于旧剪贴板」，破坏性写场景必须 fail-closed。
    Abort,
}

/// 模拟复制后不同应用更新系统剪贴板存在约 5ms~100ms+ 的延迟。
pub async fn poll_clipboard_change<F>(
    old_text: Option<&str>,
    mut read_fn: F,
    interval: std::time::Duration,
    timeout: std::time::Duration,
    fallback: UnchangedFallback,
) -> Option<String>
where
    F: FnMut() -> Option<String>,
{
    let start = std::time::Instant::now();
    let mut last_seen = None;

    while start.elapsed() < timeout {
        tokio::time::sleep(interval).await;
        if let Some(curr) = read_fn() {
            let trimmed = curr.trim();
            if !trimmed.is_empty() {
                if old_text.map(|o| o.trim()) != Some(trimmed) {
                    return Some(curr);
                }
                last_seen = Some(curr);
            }
        }
    }

    match fallback {
        UnchangedFallback::ReturnLastSeen => last_seen,
        UnchangedFallback::Abort => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_should_emit_dedupes_repeated_clipboard_content() {
        let last = std::sync::Mutex::new(String::new());
        assert!(should_emit(&last, "hello"));
        assert!(!should_emit(&last, "hello"));
        assert!(should_emit(&last, "world"));
    }

    #[test]
    fn test_should_emit_skips_excluded_token() {
        let last = std::sync::Mutex::new(String::new());
        assert!(!should_emit_excluding(
            &last,
            "server-secret-token",
            Some("server-secret-token")
        ));
        assert!(should_emit_excluding(
            &last,
            "normal clipboard text",
            Some("server-secret-token")
        ));
    }

    #[test]
    fn test_should_emit_filters_short_text() {
        let last = std::sync::Mutex::new(String::new());
        assert!(!should_emit(&last, "   "), "空白剪贴板不应触发");
        assert!(!should_emit(&last, "a"), "单字符不应触发浮窗");
    }

    #[test]
    fn test_selection_flag_blocks_clipboard_listener() {
        let flag = AtomicUsize::new(0);
        assert!(!is_selection_in_progress(&flag));
        flag.fetch_add(1, Ordering::SeqCst);
        assert!(is_selection_in_progress(&flag));
        flag.fetch_add(1, Ordering::SeqCst);
        flag.fetch_sub(1, Ordering::SeqCst);
        assert!(is_selection_in_progress(&flag));
        flag.fetch_sub(1, Ordering::SeqCst);
        assert!(!is_selection_in_progress(&flag));
    }

    #[tokio::test]
    async fn test_poll_clipboard_change_returns_early_when_text_changes() {
        let mut count = 0;
        let reader = move || {
            count += 1;
            if count == 1 {
                Some("old text".to_string())
            } else {
                Some("new highlighted text".to_string())
            }
        };

        let res = poll_clipboard_change(
            Some("old text"),
            reader,
            std::time::Duration::from_millis(5),
            std::time::Duration::from_millis(100),
            UnchangedFallback::Abort,
        )
        .await;

        assert_eq!(res, Some("new highlighted text".to_string()));
    }

    #[tokio::test]
    async fn test_poll_clipboard_change_fallback_on_same_content_timeout() {
        let reader = || Some("identical".to_string());

        let res = poll_clipboard_change(
            Some("identical"),
            reader,
            std::time::Duration::from_millis(5),
            std::time::Duration::from_millis(25),
            UnchangedFallback::ReturnLastSeen,
        )
        .await;

        assert_eq!(res, Some("identical".to_string()));
    }

    #[tokio::test]
    async fn test_poll_clipboard_change_aborts_on_unchanged_for_destructive_write() {
        let stale = "SECRET_TOKEN_1234567890";
        let reader = || Some(stale.to_string());

        let res = poll_clipboard_change(
            Some(stale),
            reader,
            std::time::Duration::from_millis(5),
            std::time::Duration::from_millis(25),
            UnchangedFallback::Abort,
        )
        .await;

        assert_eq!(res, None, "未捕获到新内容时必须放弃，绝不能回退旧剪贴板");
    }

    #[tokio::test]
    async fn test_poll_clipboard_change_returns_none_when_empty() {
        let reader = || Some("   ".to_string());

        let res = poll_clipboard_change(
            None,
            reader,
            std::time::Duration::from_millis(5),
            std::time::Duration::from_millis(20),
            UnchangedFallback::ReturnLastSeen,
        )
        .await;

        assert_eq!(res, None);
    }
}
