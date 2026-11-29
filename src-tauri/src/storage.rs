use std::path::{Path, PathBuf};

pub const APP_IDENTIFIER: &str = "com.transly.desktop";

pub fn app_data_dir(identifier: &str) -> PathBuf {
    // Windows 下 APPDATA 为域漫游目录，会跨机同步；本机数据必须使用 LOCALAPPDATA。
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let base =
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"));
    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));

    base.unwrap_or_else(std::env::temp_dir).join(identifier)
}

pub fn resolve_data_dir(identifier: &str) -> (PathBuf, bool) {
    let args: Vec<String> = std::env::args().collect();
    let env_var = std::env::var("TRANSLY_PORTABLE").ok();
    let current_exe = std::env::current_exe().ok();

    resolve_data_dir_internal(
        identifier,
        current_exe.as_deref(),
        &args,
        env_var.as_deref(),
    )
}

pub fn resolve_data_dir_internal(
    identifier: &str,
    current_exe: Option<&Path>,
    args: &[String],
    env_override: Option<&str>,
) -> (PathBuf, bool) {
    let is_portable_intent = match env_override {
        Some(v) if v == "1" || v.eq_ignore_ascii_case("true") => Some(true),
        Some(v) if v == "0" || v.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    };

    let should_try_portable = is_portable_intent.unwrap_or_else(|| {
        if args.iter().any(|a| a == "--portable") {
            return true;
        }

        if let Some(exe_path) = current_exe {
            if let Some(name) = exe_path.file_name().and_then(|s| s.to_str()) {
                if name.to_lowercase().contains("portable") {
                    return true;
                }
            }
            if let Some(parent) = exe_path.parent() {
                if parent.join("portable.flag").is_file() || parent.join("data").is_dir() {
                    return true;
                }
            }
        }

        false
    });

    if should_try_portable {
        if let Some(exe_path) = current_exe {
            if let Some(portable_dir) = try_resolve_portable_data_dir(exe_path) {
                return (portable_dir, true);
            }
            eprintln!("便携数据目录不可写，已安全降级至系统标准数据目录");
        }
    }

    (app_data_dir(identifier), false)
}

fn try_resolve_portable_data_dir(exe_path: &Path) -> Option<PathBuf> {
    let exe_dir = exe_path.parent()?;
    let data_dir = exe_dir.join("data");

    if std::fs::create_dir_all(&data_dir).is_ok() {
        let probe = data_dir.join(format!(".write_probe_{}", std::process::id()));
        if std::fs::write(&probe, b"ok").is_ok() {
            let _ = std::fs::remove_file(probe);
            return Some(data_dir);
        }
    }

    None
}

pub fn migrate_roaming_cache(new_dir: &Path) -> std::io::Result<bool> {
    #[cfg(target_os = "windows")]
    {
        let Some(roaming_root) = std::env::var_os("APPDATA").map(PathBuf::from) else {
            return Ok(false);
        };
        let Some(identifier) = new_dir.file_name() else {
            return Ok(false);
        };
        let roaming_dir = roaming_root.join(identifier);
        if roaming_dir == new_dir {
            return Ok(false);
        }
        migrate_db_files(&roaming_dir, new_dir)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = new_dir;
        Ok(false)
    }
}

/// SQLite 的 WAL 不校验盐值，必须与主库同判存在性，否则陈旧 WAL 会被回放进新库导致数据损坏。
fn migrate_db_files(from_dir: &Path, to_dir: &Path) -> std::io::Result<bool> {
    migrate_db_files_with(from_dir, to_dir, |a, b| std::fs::rename(a, b))
}

fn migrate_db_files_with<F>(
    from_dir: &Path,
    to_dir: &Path,
    mut rename_fn: F,
) -> std::io::Result<bool>
where
    F: FnMut(&Path, &Path) -> std::io::Result<()>,
{
    let from_db = from_dir.join("cache.db");
    let to_db = to_dir.join("cache.db");

    if to_db.exists() || !from_db.exists() {
        return Ok(false);
    }

    std::fs::create_dir_all(to_dir)?;
    let mut migrated = false;
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();

    for suffix in DB_SUFFIXES {
        let from = from_dir.join(format!("cache.db{suffix}"));
        let to = to_dir.join(format!("cache.db{suffix}"));
        if from.exists() {
            if let Err(e) = rename_fn(&from, &to) {
                for (moved_from, moved_to) in moved.iter().rev() {
                    let _ = std::fs::rename(moved_to, moved_from);
                }
                return Err(e);
            }
            moved.push((from, to));
            migrated = true;
        }
    }
    Ok(migrated)
}

const DB_SUFFIXES: [&str; 3] = ["", "-wal", "-shm"];

pub fn migrate_legacy_cache(new_dir: &Path) -> std::io::Result<bool> {
    let Some(legacy_dir) = new_dir.parent().map(|p| p.join("Transly")) else {
        return Ok(false);
    };
    if legacy_dir == new_dir {
        return Ok(false);
    }

    migrate_db_files(&legacy_dir, new_dir)
}

pub fn migrate_keyring_settings_to_db(cache: &transly_core::TranslationCache) {
    if cache
        .get_setting("__migrated_from_keyring")
        .ok()
        .flatten()
        .is_some()
    {
        return;
    }

    const NON_SENSITIVE_KEYS: &[(&str, &str)] = &[
        ("clipboard_monitor_enabled", "false"),
        ("cache_enabled", "true"),
        ("custom_shortcut", "Alt+Shift+D"),
        ("custom_replace_shortcut", "Alt+Shift+R"),
        ("preferred_replace_engine", "google"),
        ("llm_style", "general"),
    ];

    for (key, default_val) in NON_SENSITIVE_KEYS {
        let current_db_val = cache.get_setting(key).ok().flatten();
        if current_db_val.is_none() {
            let val = crate::secrets::get_secret(key)
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| default_val.to_string());
            if cache.set_setting(key, &val).is_ok() {
                let _ = crate::secrets::delete_secret(key);
            }
        }
    }

    let _ = cache.set_setting("__migrated_from_keyring", "true");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "transly_test_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("创建临时目录失败");
        dir
    }

    #[test]
    fn test_app_data_dir_appends_identifier() {
        let dir = app_data_dir("com.transly.desktop");
        assert!(
            dir.ends_with("com.transly.desktop"),
            "数据目录必须以 identifier 结尾，实际 {dir:?}"
        );
    }

    #[test]
    fn test_migrate_moves_db_and_wal_files() {
        let root = temp_dir("migrate");
        let legacy = root.join("Transly");
        let new_dir = root.join("com.transly.desktop");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::create_dir_all(&new_dir).unwrap();

        std::fs::write(legacy.join("cache.db"), b"legacy-db").unwrap();
        std::fs::write(legacy.join("cache.db-wal"), b"legacy-wal").unwrap();

        let migrated = migrate_legacy_cache(&new_dir).unwrap();
        assert!(migrated, "存在旧库时必须执行迁移");
        assert_eq!(
            std::fs::read(new_dir.join("cache.db")).unwrap(),
            b"legacy-db"
        );
        assert_eq!(
            std::fs::read(new_dir.join("cache.db-wal")).unwrap(),
            b"legacy-wal"
        );
        assert!(!legacy.join("cache.db").exists(), "旧库应已移走");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_migrate_never_overwrites_existing_new_db() {
        let root = temp_dir("nooverwrite");
        let legacy = root.join("Transly");
        let new_dir = root.join("com.transly.desktop");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::create_dir_all(&new_dir).unwrap();

        std::fs::write(legacy.join("cache.db"), b"legacy-db").unwrap();
        std::fs::write(new_dir.join("cache.db"), b"current-db").unwrap();

        let migrated = migrate_legacy_cache(&new_dir).unwrap();
        assert!(!migrated, "新库已存在时不得迁移");
        assert_eq!(
            std::fs::read(new_dir.join("cache.db")).unwrap(),
            b"current-db",
            "绝不能覆盖新库"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_migrate_never_mixes_stale_wal_into_new_db() {
        let root = temp_dir("stalewal");
        let legacy = root.join("Transly");
        let new_dir = root.join("com.transly.desktop");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::create_dir_all(&new_dir).unwrap();

        std::fs::write(new_dir.join("cache.db"), b"current-db").unwrap();
        std::fs::write(legacy.join("cache.db"), b"legacy-db").unwrap();
        std::fs::write(legacy.join("cache.db-wal"), b"stale-wal").unwrap();
        std::fs::write(legacy.join("cache.db-shm"), b"stale-shm").unwrap();

        let migrated = migrate_legacy_cache(&new_dir).unwrap();
        assert!(!migrated, "主库已存在时整体判定为无需迁移");

        assert!(
            !new_dir.join("cache.db-wal").exists(),
            "陈旧 WAL 绝不能被搬进新库（会导致数据损坏）"
        );
        assert!(
            !new_dir.join("cache.db-shm").exists(),
            "陈旧 SHM 绝不能被搬进新库"
        );
        assert_eq!(
            std::fs::read(new_dir.join("cache.db")).unwrap(),
            b"current-db"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_migrate_rolls_back_on_sidecar_failure() {
        let root = temp_dir("rollback");
        let legacy = root.join("Transly");
        let new_dir = root.join("com.transly.desktop");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::create_dir_all(&new_dir).unwrap();

        std::fs::write(legacy.join("cache.db"), b"legacy-db").unwrap();
        std::fs::write(legacy.join("cache.db-wal"), b"legacy-wal").unwrap();

        let result = migrate_db_files_with(&legacy, &new_dir, |a, b| {
            if a.to_string_lossy().ends_with("-wal") {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "注入的 WAL 搬运失败",
                ));
            }
            std::fs::rename(a, b)
        });

        assert!(result.is_err(), "旁路文件搬运失败必须向外抛错");
        assert!(
            !new_dir.join("cache.db").exists(),
            "主库必须被回滚，新目录不得以残缺状态存留"
        );
        assert_eq!(
            std::fs::read(legacy.join("cache.db")).unwrap(),
            b"legacy-db",
            "主库必须完整还原回 from_dir"
        );
        assert_eq!(
            std::fs::read(legacy.join("cache.db-wal")).unwrap(),
            b"legacy-wal",
            "失败的 WAL 必须原封不动留在 from_dir"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_migrate_ignores_orphan_sidecar_files() {
        let root = temp_dir("orphan");
        let legacy = root.join("Transly");
        let new_dir = root.join("com.transly.desktop");
        std::fs::create_dir_all(&legacy).unwrap();

        std::fs::write(legacy.join("cache.db-wal"), b"orphan-wal").unwrap();
        std::fs::write(legacy.join("cache.db-shm"), b"orphan-shm").unwrap();

        let migrated = migrate_legacy_cache(&new_dir).unwrap();
        assert!(!migrated, "主库缺失时不应迁移任何文件");
        assert!(!new_dir.join("cache.db-wal").exists());
        assert!(!new_dir.join("cache.db").exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_migrate_noop_when_legacy_absent() {
        let root = temp_dir("absent");
        let new_dir = root.join("com.transly.desktop");
        std::fs::create_dir_all(&new_dir).unwrap();

        assert!(!migrate_legacy_cache(&new_dir).unwrap());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_resolve_data_dir_default_non_portable() {
        let root = temp_dir("non_portable");
        let exe = root.join("Transly.exe");
        let (dir, is_portable) =
            resolve_data_dir_internal("com.transly.desktop", Some(&exe), &[], None);

        assert!(!is_portable, "普通命名且无标记时必须是非便携模式");
        assert_eq!(dir, app_data_dir("com.transly.desktop"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_resolve_data_dir_portable_by_filename() {
        let root = temp_dir("portable_name");
        let exe = root.join("Transly-Portable-windows-x64.exe");
        let (dir, is_portable) =
            resolve_data_dir_internal("com.transly.desktop", Some(&exe), &[], None);

        assert!(is_portable, "文件名包含 portable 时应自动启用便携模式");
        assert_eq!(dir, root.join("data"));
        assert!(dir.is_dir(), "便携数据目录必须被自动创建");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_resolve_data_dir_portable_by_flag_file() {
        let root = temp_dir("portable_flag");
        let exe = root.join("Transly.exe");
        std::fs::write(root.join("portable.flag"), b"").unwrap();

        let (dir, is_portable) =
            resolve_data_dir_internal("com.transly.desktop", Some(&exe), &[], None);

        assert!(is_portable, "存在 portable.flag 时应自动启用便携模式");
        assert_eq!(dir, root.join("data"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_resolve_data_dir_portable_by_data_dir() {
        let root = temp_dir("portable_data_dir");
        let exe = root.join("Transly.exe");
        std::fs::create_dir_all(root.join("data")).unwrap();

        let (dir, is_portable) =
            resolve_data_dir_internal("com.transly.desktop", Some(&exe), &[], None);

        assert!(is_portable, "存在 data 目录时应自动启用便携模式");
        assert_eq!(dir, root.join("data"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_resolve_data_dir_portable_by_cli_arg() {
        let root = temp_dir("portable_arg");
        let exe = root.join("Transly.exe");
        let args = vec!["Transly.exe".to_string(), "--portable".to_string()];

        let (dir, is_portable) =
            resolve_data_dir_internal("com.transly.desktop", Some(&exe), &args, None);

        assert!(is_portable, "--portable 命令行参数必须启用便携模式");
        assert_eq!(dir, root.join("data"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_resolve_data_dir_env_override_disable() {
        let root = temp_dir("portable_env_disable");
        let exe = root.join("Transly-Portable.exe");

        let (dir, is_portable) =
            resolve_data_dir_internal("com.transly.desktop", Some(&exe), &[], Some("0"));

        assert!(
            !is_portable,
            "TRANSLY_PORTABLE=0 必须强制关闭便携模式（即使文件名包含 portable）"
        );
        assert_eq!(dir, app_data_dir("com.transly.desktop"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_resolve_data_dir_env_override_enable() {
        let root = temp_dir("portable_env_enable");
        let exe = root.join("Transly.exe");

        let (dir, is_portable) =
            resolve_data_dir_internal("com.transly.desktop", Some(&exe), &[], Some("1"));

        assert!(is_portable, "TRANSLY_PORTABLE=1 必须强制开启便携模式");
        assert_eq!(dir, root.join("data"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_migrate_keyring_settings_to_db() {
        let cache = transly_core::TranslationCache::in_memory().unwrap();
        assert_eq!(cache.get_setting("__migrated_from_keyring").unwrap(), None);

        migrate_keyring_settings_to_db(&cache);
        assert_eq!(
            cache
                .get_setting("__migrated_from_keyring")
                .unwrap()
                .as_deref(),
            Some("true")
        );
        assert_eq!(
            cache.get_setting("custom_shortcut").unwrap().as_deref(),
            Some("Alt+Shift+D")
        );
        assert_eq!(
            cache
                .get_setting("preferred_replace_engine")
                .unwrap()
                .as_deref(),
            Some("google")
        );

        cache.set_setting("custom_shortcut", "Ctrl+T").unwrap();
        migrate_keyring_settings_to_db(&cache);
        assert_eq!(
            cache.get_setting("custom_shortcut").unwrap().as_deref(),
            Some("Ctrl+T")
        );
    }
}
