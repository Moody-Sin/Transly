use transly_core::{normalize_proxy_url, ProxyConfig, ProxyMode};

pub fn detect_env_proxy() -> Option<String> {
    for key in [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        if let Ok(val) = std::env::var(key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                if let Some(normalized) = normalize_proxy_url(trimmed) {
                    return Some(normalized);
                }
            }
        }
    }
    None
}

pub fn parse_windows_proxy_server(server_str: &str) -> Option<String> {
    let s = server_str.trim();
    if s.is_empty() {
        return None;
    }

    // Windows ProxyServer 支持单一地址（127.0.0.1:7890）或协议分段（http=...;https=...;socks=...）。
    if s.contains('=') {
        for part in s.split(';') {
            let part = part.trim();
            if let Some(https) = part.strip_prefix("https=") {
                return normalize_proxy_url(https);
            }
        }
        for part in s.split(';') {
            let part = part.trim();
            if let Some(http) = part.strip_prefix("http=") {
                return normalize_proxy_url(http);
            }
        }
        for part in s.split(';') {
            let part = part.trim();
            if let Some(socks) = part.strip_prefix("socks=") {
                let trimmed_socks = socks.trim();
                let with_scheme = if trimmed_socks.to_lowercase().starts_with("socks5://")
                    || trimmed_socks.to_lowercase().starts_with("socks5h://")
                {
                    trimmed_socks.to_string()
                } else {
                    format!("socks5://{trimmed_socks}")
                };
                return normalize_proxy_url(&with_scheme);
            }
        }
    }

    normalize_proxy_url(s)
}

pub fn detect_system_proxy() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        detect_windows_system_proxy()
    }
    #[cfg(not(target_os = "windows"))]
    {
        detect_env_proxy()
    }
}

#[cfg(target_os = "windows")]
fn detect_windows_system_proxy() -> Option<String> {
    use windows::core::w;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
        REG_SZ,
    };

    unsafe {
        let mut hkey: HKEY = std::mem::zeroed();
        let subkey = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings");
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey, Some(0), KEY_READ, &mut hkey).is_err() {
            return None;
        }

        let mut proxy_enable: u32 = 0;
        let mut enable_type = REG_DWORD;
        let mut enable_size = std::mem::size_of::<u32>() as u32;
        let query_enable = RegQueryValueExW(
            hkey,
            w!("ProxyEnable"),
            None,
            Some(&mut enable_type),
            Some(&mut proxy_enable as *mut u32 as *mut u8),
            Some(&mut enable_size),
        );

        if query_enable.is_err() || proxy_enable != 1 {
            let _ = RegCloseKey(hkey);
            return None;
        }

        let mut server_size: u32 = 0;
        let mut server_type = REG_SZ;
        if RegQueryValueExW(
            hkey,
            w!("ProxyServer"),
            None,
            Some(&mut server_type),
            None,
            Some(&mut server_size),
        )
        .is_err()
            || server_size == 0
        {
            let _ = RegCloseKey(hkey);
            return None;
        }

        let u16_len = (server_size as usize / 2) + 1;
        let mut buffer: Vec<u16> = vec![0; u16_len];
        if RegQueryValueExW(
            hkey,
            w!("ProxyServer"),
            None,
            Some(&mut server_type),
            Some(buffer.as_mut_ptr() as *mut u8),
            Some(&mut server_size),
        )
        .is_err()
        {
            let _ = RegCloseKey(hkey);
            return None;
        }

        let _ = RegCloseKey(hkey);

        let text = String::from_utf16_lossy(&buffer);
        let clean = text.trim_matches('\0').trim();
        parse_windows_proxy_server(clean)
    }
}

pub fn resolve_effective_proxy(config: &ProxyConfig) -> (Option<String>, bool) {
    match config.mode {
        ProxyMode::None => (None, true),
        ProxyMode::Manual => {
            let url = config.url.as_deref().and_then(normalize_proxy_url);
            (url, false)
        }
        ProxyMode::System => {
            let url = detect_system_proxy();
            (url, false)
        }
        ProxyMode::Auto => {
            if let Some(env_proxy) = detect_env_proxy() {
                (Some(env_proxy), false)
            } else if let Some(sys_proxy) = detect_system_proxy() {
                (Some(sys_proxy), false)
            } else {
                (None, false)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_windows_proxy_server_single_host_port() {
        assert_eq!(
            parse_windows_proxy_server("127.0.0.1:7890"),
            Some("http://127.0.0.1:7890".to_string())
        );
        assert_eq!(
            parse_windows_proxy_server("http://127.0.0.1:7890"),
            Some("http://127.0.0.1:7890".to_string())
        );
    }

    #[test]
    fn test_parse_windows_proxy_server_protocol_segments() {
        let multi = "ftp=127.0.0.1:21;http=127.0.0.1:8080;https=127.0.0.1:8443";
        assert_eq!(
            parse_windows_proxy_server(multi),
            Some("http://127.0.0.1:8443".to_string())
        );

        let http_only = "ftp=127.0.0.1:21;http=127.0.0.1:8080";
        assert_eq!(
            parse_windows_proxy_server(http_only),
            Some("http://127.0.0.1:8080".to_string())
        );

        let socks_only = "socks=127.0.0.1:1080";
        assert_eq!(
            parse_windows_proxy_server(socks_only),
            Some("socks5://127.0.0.1:1080".to_string())
        );
    }

    #[test]
    fn test_parse_windows_proxy_server_empty_and_whitespace() {
        assert_eq!(parse_windows_proxy_server(""), None);
        assert_eq!(parse_windows_proxy_server("   "), None);
    }

    #[test]
    fn test_resolve_effective_proxy_none_mode() {
        let config = ProxyConfig {
            mode: ProxyMode::None,
            url: Some("http://127.0.0.1:7890".to_string()),
        };
        let (url, no_proxy) = resolve_effective_proxy(&config);
        assert!(no_proxy);
        assert_eq!(url, None);
    }

    #[test]
    fn test_resolve_effective_proxy_manual_mode() {
        let config = ProxyConfig {
            mode: ProxyMode::Manual,
            url: Some("127.0.0.1:7890".to_string()),
        };
        let (url, no_proxy) = resolve_effective_proxy(&config);
        assert!(!no_proxy);
        assert_eq!(url, Some("http://127.0.0.1:7890".to_string()));

        let invalid_config = ProxyConfig {
            mode: ProxyMode::Manual,
            url: Some("".to_string()),
        };
        let (url_inv, no_proxy_inv) = resolve_effective_proxy(&invalid_config);
        assert!(!no_proxy_inv);
        assert_eq!(url_inv, None);
    }

    #[test]
    fn test_detect_system_proxy_on_current_machine() {
        #[cfg(target_os = "windows")]
        {
            if let Some(url) = detect_windows_system_proxy() {
                assert!(!url.is_empty(), "探测到的代理地址不得为空字符串");
                assert!(
                    url.starts_with("http://")
                        || url.starts_with("https://")
                        || url.starts_with("socks5://"),
                    "代理地址必须带受支持的协议前缀，实际 {url}"
                );
            }
        }
    }
}
