use super::*;

#[test]
fn test_cache_set_and_get() {
    let cache = TranslationCache::in_memory().expect("in memory cache should succeed");
    let text = "Hello world";
    let translated = "你好，世界";

    let miss = cache
        .get(text, "en", "zh-CN", "mock")
        .expect("query should succeed");
    assert_eq!(miss, None);

    cache
        .set(text, translated, "en", "zh-CN", "mock")
        .expect("insert should succeed");
    let hit = cache
        .get(text, "en", "zh-CN", "mock")
        .expect("query should succeed");
    assert_eq!(hit, Some(translated.to_string()));
}

#[test]
fn test_cache_cleanup_and_trim() {
    let cache = TranslationCache::in_memory().unwrap();
    cache.set("1", "一", "en", "zh-CN", "m").unwrap();
    cache.set("2", "二", "en", "zh-CN", "m").unwrap();
    cache.set("3", "三", "en", "zh-CN", "m").unwrap();

    let deleted = cache.trim_to_max_items(2).unwrap();
    assert_eq!(deleted, 1);

    let expired = cache.cleanup_older_than_days(1).unwrap();
    assert_eq!(expired, 0);
}

#[test]
fn test_set_batch_atomic_transaction() {
    let cache = TranslationCache::in_memory().unwrap();
    let entries = vec![
        ("one", "一", "en", "zh-CN", "google"),
        ("two", "二", "en", "zh-CN", "google"),
        ("three", "三", "en", "zh-CN", "deepl"),
    ];

    cache.set_batch(entries).unwrap();

    assert_eq!(
        cache.get("one", "en", "zh-CN", "google").unwrap(),
        Some("一".to_string())
    );
    assert_eq!(
        cache.get("two", "en", "zh-CN", "google").unwrap(),
        Some("二".to_string())
    );
    assert_eq!(
        cache.get("three", "en", "zh-CN", "deepl").unwrap(),
        Some("三".to_string())
    );
}

#[test]
fn test_set_batch_does_not_pollute_l1_when_transaction_fails() {
    let cache = TranslationCache::in_memory().unwrap();

    cache
        .with_writer(|conn| {
            conn.execute_batch("DROP TABLE translation_cache;")?;
            Ok(())
        })
        .unwrap();

    let entries = vec![
        ("one", "一", "en", "zh-CN", "google"),
        ("two", "二", "en", "zh-CN", "google"),
    ];
    assert!(
        cache.set_batch(entries).is_err(),
        "表被破坏后 set_batch 必须返回 Err，而不是静默成功"
    );

    assert!(
        cache.l1.lock().unwrap().map.is_empty(),
        "写入事务失败后 L1 内存缓存必须保持为空，不得残留脏数据"
    );
}

#[test]
fn test_search_escapes_like_wildcards() {
    let cache = TranslationCache::in_memory().unwrap();
    cache.set("alpha", "阿尔法", "en", "zh-CN", "m").unwrap();
    cache.set("alXha", "假命中", "en", "zh-CN", "m").unwrap();
    cache.set("pct", "100% 完成", "en", "zh-CN", "m").unwrap();
    cache.set("al_ha", "精确命中", "en", "zh-CN", "m").unwrap();

    let hits = cache.search("al_ha", 10, 0).unwrap();
    assert_eq!(hits.len(), 1, "下划线不得作为单字符通配符");
    assert_eq!(hits[0].source_text, "al_ha");

    let hits = cache.search("100%pct", 10, 0).unwrap();
    assert!(hits.is_empty(), "百分号不得作为任意字符通配符：{hits:?}");

    let hits = cache.search("alpha", 10, 0).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].source_text, "alpha");

    let hits = cache.search("a\\lpha", 10, 0).unwrap();
    assert!(hits.is_empty());
}

#[test]
fn test_clear_all_cache_retains_glossary() {
    let cache = TranslationCache::in_memory().unwrap();
    cache.set("apple", "苹果", "en", "zh-CN", "m").unwrap();
    cache.set_glossary_term("LLM", "大模型", true).unwrap();

    assert_eq!(
        cache.get("apple", "en", "zh-CN", "m").unwrap(),
        Some("苹果".to_string())
    );
    assert_eq!(cache.get_all_glossary_terms().unwrap().len(), 1);

    let cleared = cache.clear_all_cache().unwrap();
    assert_eq!(cleared, 1);

    assert_eq!(cache.get("apple", "en", "zh-CN", "m").unwrap(), None);
    let glossary_terms = cache.get_all_glossary_terms().unwrap();
    assert_eq!(glossary_terms.len(), 1);
    assert_eq!(
        glossary_terms[0],
        ("LLM".to_string(), "大模型".to_string(), true)
    );
}

#[test]
fn test_list_recent_orders_newest_first_and_paginates() {
    let cache = TranslationCache::in_memory().unwrap();
    cache.set("one", "一", "en", "zh-CN", "m").unwrap();
    cache.set("two", "二", "en", "zh-CN", "m").unwrap();
    cache.set("three", "三", "en", "zh-CN", "m").unwrap();

    let all = cache.list_recent(50, 0).unwrap();
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].source_text, "three", "最近翻译必须排在首位");
    assert_eq!(all[2].source_text, "one");

    let page1 = cache.list_recent(2, 0).unwrap();
    let page2 = cache.list_recent(2, 2).unwrap();
    assert_eq!(page1.len(), 2);
    assert_eq!(page2.len(), 1);
    assert_eq!(page1[0].source_text, "three");
    assert_eq!(page1[1].source_text, "two");
    assert_eq!(page2[0].source_text, "one");

    let entry = &all[0];
    assert_eq!(entry.translated_text, "三");
    assert_eq!(entry.source_lang, "en");
    assert_eq!(entry.target_lang, "zh-CN");
    assert_eq!(entry.engine, "m");
    assert!(entry.created_at > 0);
}

#[test]
fn test_search_translation_history() {
    let cache = TranslationCache::in_memory().unwrap();
    cache.set("apple", "苹果", "en", "zh-CN", "m").unwrap();
    cache.set("banana", "香蕉", "en", "zh-CN", "m").unwrap();
    cache.set("pear", "梨子", "en", "zh-CN", "m").unwrap();

    let res_source = cache.search("app", 10, 0).unwrap();
    assert_eq!(res_source.len(), 1);
    assert_eq!(res_source[0].source_text, "apple");

    let res_target = cache.search("香蕉", 10, 0).unwrap();
    assert_eq!(res_target.len(), 1);
    assert_eq!(res_target[0].source_text, "banana");

    let res_empty = cache.search("", 10, 0).unwrap();
    assert_eq!(res_empty.len(), 3);
}

#[test]
fn test_delete_entry_removes_only_target() {
    let cache = TranslationCache::in_memory().unwrap();
    cache.set("keep", "留", "en", "zh-CN", "m").unwrap();
    cache.set("drop", "删", "en", "zh-CN", "m").unwrap();

    let target_key = cache
        .list_recent(10, 0)
        .unwrap()
        .into_iter()
        .find(|e| e.source_text == "drop")
        .expect("待删除条目必须存在")
        .cache_key;

    assert!(
        cache.delete_entry(&target_key).unwrap(),
        "命中删除应返回 true"
    );
    assert!(
        !cache.delete_entry(&target_key).unwrap(),
        "重复删除应返回 false"
    );

    let remaining = cache.list_recent(10, 0).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].source_text, "keep");
}

#[test]
fn test_concurrent_read_write_separation() {
    let temp_dir = std::env::temp_dir().join(format!(
        "transly_test_rw_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&temp_dir).unwrap();
    let db_path = temp_dir.join("cache.db");

    let cache = TranslationCache::new(&db_path).unwrap();
    cache.set("pre", "先验", "en", "zh-CN", "google").unwrap();

    let val = cache.get("pre", "en", "zh-CN", "google").unwrap();
    assert_eq!(val, Some("先验".to_string()));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_export_uses_dedicated_connection_without_blocking_reads() {
    use std::io::Write;
    use std::sync::mpsc;

    let dir = std::env::temp_dir().join(format!(
        "transly_test_export_dedicated_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("cache.db");

    {
        let writer_cache = TranslationCache::new(&db_path).unwrap();
        for i in 0..20 {
            writer_cache
                .set(
                    &format!("src{i}"),
                    &format!("译文{i}"),
                    "en",
                    "zh-CN",
                    "google",
                )
                .unwrap();
        }
    }

    let cache = std::sync::Arc::new(TranslationCache::new(&db_path).unwrap());

    struct BlockingWriter {
        started: Option<mpsc::Sender<()>>,
        release: Option<mpsc::Receiver<()>>,
        buf: Vec<u8>,
    }
    impl Write for BlockingWriter {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            self.buf.extend_from_slice(data);
            if let (Some(tx), Some(rx)) = (self.started.take(), self.release.take()) {
                let _ = tx.send(());
                let _ = rx.recv();
            }
            Ok(data.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let (started_tx, started_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let mut writer = BlockingWriter {
        started: Some(started_tx),
        release: Some(release_rx),
        buf: Vec::new(),
    };

    let export_cache = std::sync::Arc::clone(&cache);
    let exporter = std::thread::spawn(move || {
        let n = export_cache
            .export_history_to_writer(&mut writer, "csv", None)
            .unwrap();
        (n, writer.buf)
    });

    started_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("导出应已开始并写出表头");

    let (read_tx, read_rx) = mpsc::channel();
    let read_cache = std::sync::Arc::clone(&cache);
    std::thread::spawn(move || {
        let v = read_cache.get("src7", "en", "zh-CN", "google");
        let _ = read_tx.send(v);
    });

    let read_result = read_rx.recv_timeout(std::time::Duration::from_secs(3));

    let _ = release_tx.send(());

    let read_value = read_result
        .expect("导出进行期间读取不得被阻塞（共享 reader 被独占即会超时）")
        .expect("读取不应报错");
    assert_eq!(
        read_value,
        Some("译文7".to_string()),
        "导出期间共享读连接必须仍然可用且数据正确"
    );

    let (count, buf) = exporter.join().unwrap();
    assert_eq!(count, 20, "导出必须覆盖全部条目");
    let csv = String::from_utf8(buf).unwrap();
    assert!(csv.contains("\"src7\",\"译文7\""), "导出内容必须完整");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_history_persists_across_file_reopen() {
    let dir = std::env::temp_dir().join(format!(
        "transly_history_test_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("cache.db");

    {
        let cache = TranslationCache::new(&db_path).unwrap();
        cache.set("persist", "持久", "en", "zh-CN", "m").unwrap();
    }

    let reopened = TranslationCache::new(&db_path).unwrap();
    let entries = reopened.list_recent(10, 0).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].source_text, "persist");
    assert_eq!(entries[0].translated_text, "持久");
    assert!(entries[0].created_at > 0);

    drop(reopened);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_app_settings_persistence_and_update() {
    let cache = TranslationCache::in_memory().unwrap();
    assert_eq!(cache.get_setting("custom_shortcut").unwrap(), None);

    cache.set_setting("custom_shortcut", "Alt+Shift+T").unwrap();
    assert_eq!(
        cache.get_setting("custom_shortcut").unwrap().as_deref(),
        Some("Alt+Shift+T")
    );

    cache.set_setting("custom_shortcut", "Alt+Shift+X").unwrap();
    assert_eq!(
        cache.get_setting("custom_shortcut").unwrap().as_deref(),
        Some("Alt+Shift+X")
    );

    cache.delete_setting("custom_shortcut").unwrap();
    assert_eq!(cache.get_setting("custom_shortcut").unwrap(), None);
}

#[test]
fn test_migrate_legacy_glossary_table_adds_match_case() {
    let dir = std::env::temp_dir().join(format!(
        "transly_test_legacy_glossary_{}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&dir);
    let db_path = dir.join("legacy_cache.db");

    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            r#"
                CREATE TABLE glossary (
                    source_term TEXT PRIMARY KEY,
                    target_term TEXT NOT NULL,
                    created_at INTEGER NOT NULL
                );
                INSERT INTO glossary VALUES ('apple', '苹果', 1000);
                "#,
        )
        .unwrap();
    }

    let cache = TranslationCache::new(&db_path).unwrap();
    let terms = cache.get_all_glossary_terms().unwrap();
    assert_eq!(terms.len(), 1);
    assert_eq!(terms[0], ("apple".to_string(), "苹果".to_string(), true));

    cache.set_glossary_term("banana", "香蕉", false).unwrap();
    let updated = cache.get_all_glossary_terms().unwrap();
    assert_eq!(updated.len(), 2);
    assert_eq!(
        updated[1],
        ("banana".to_string(), "香蕉".to_string(), false)
    );

    drop(cache);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_get_by_keys_and_l1_cache() {
    let cache = TranslationCache::in_memory().unwrap();
    let k1 = TranslationCache::generate_key("hello", "en", "zh-CN", "google");
    let k2 = TranslationCache::generate_key("world", "en", "zh-CN", "google");
    let k3 = TranslationCache::generate_key("transly", "en", "zh-CN", "google");

    cache.set("hello", "你好", "en", "zh-CN", "google").unwrap();
    cache.set("world", "世界", "en", "zh-CN", "google").unwrap();

    let batch_hits = cache
        .get_by_keys(&[k1.clone(), k2.clone(), k3.clone()])
        .unwrap();
    assert_eq!(batch_hits.len(), 2);
    assert_eq!(batch_hits.get(&k1).map(|s| s.as_str()), Some("你好"));
    assert_eq!(batch_hits.get(&k2).map(|s| s.as_str()), Some("世界"));
    assert_eq!(batch_hits.get(&k3), None);

    let l1_hits = cache.get_by_keys(std::slice::from_ref(&k1)).unwrap();
    assert_eq!(l1_hits.get(&k1).map(|s| s.as_str()), Some("你好"));

    cache.clear_all_cache().unwrap();
    let empty_hits = cache.get_by_keys(std::slice::from_ref(&k1)).unwrap();
    assert!(empty_hits.is_empty());
}

#[test]
fn test_export_history_to_writer_csv_and_json() {
    let cache = TranslationCache::in_memory().unwrap();
    cache.set("apple", "苹果", "en", "zh-CN", "google").unwrap();
    cache
        .set("banana", "香蕉", "en", "zh-CN", "google")
        .unwrap();

    let mut csv_buf = Vec::new();
    let count_csv = cache
        .export_history_to_writer(&mut csv_buf, "csv", None)
        .unwrap();
    assert_eq!(count_csv, 2);
    let csv_str = String::from_utf8(csv_buf).unwrap();
    assert!(csv_str.starts_with("\u{feff}Source Text,Translated Text"));
    assert!(csv_str.contains("\"apple\",\"苹果\""));
    assert!(csv_str.contains("\"banana\",\"香蕉\""));

    let mut json_buf = Vec::new();
    let count_json = cache
        .export_history_to_writer(&mut json_buf, "json", None)
        .unwrap();
    assert_eq!(count_json, 2);
    let json_str = String::from_utf8(json_buf).unwrap();
    assert!(json_str.starts_with("[\n"));
    assert!(json_str.ends_with("\n]"));
    assert!(json_str.contains("\"source_text\":\"apple\""));

    let mut filtered_buf = Vec::new();
    let count_filter = cache
        .export_history_to_writer(&mut filtered_buf, "csv", Some("apple"))
        .unwrap();
    assert_eq!(count_filter, 1);
    let filtered_str = String::from_utf8(filtered_buf).unwrap();
    assert!(filtered_str.contains("\"apple\""));
    assert!(!filtered_str.contains("\"banana\""));
    assert!(
        filtered_str.contains("T") && filtered_str.contains("Z\n"),
        "CSV 导出必须包含合法的 ISO-8601 时间戳: {filtered_str}"
    );

    assert_eq!(format_timestamp_iso(0), "1970-01-01T00:00:00Z");
    assert_eq!(format_timestamp_iso(-100), "1970-01-01T00:00:00Z");
}

#[test]
fn test_format_timestamp_iso_matches_calendar() {
    let cases = [
        (0i64, "1970-01-01T00:00:00Z"),
        (86_400, "1970-01-02T00:00:00Z"),
        (777_600, "1970-01-10T00:00:00Z"),
        (951_782_400, "2000-02-29T00:00:00Z"),
        (1_046_476_800, "2003-03-01T00:00:00Z"),
        (1_708_992_000, "2024-02-27T00:00:00Z"),
        (1_709_942_400, "2024-03-09T00:00:00Z"),
        (1_767_225_600, "2026-01-01T00:00:00Z"),
        (1_769_990_399, "2026-02-01T23:59:59Z"),
        (1_798_761_600, "2027-01-01T00:00:00Z"),
        (1_893_456_000, "2030-01-01T00:00:00Z"),
    ];
    for (ts, expected) in cases {
        assert_eq!(
            format_timestamp_iso(ts),
            expected,
            "时间戳 {ts} 的日历换算错误"
        );
    }
    assert_eq!(format_timestamp_iso(-1), "1970-01-01T00:00:00Z");
    assert_eq!(format_timestamp_iso(i64::MIN), "1970-01-01T00:00:00Z");
}

#[test]
fn test_format_timestamp_iso_no_malformed_field_over_decades() {
    for day in 0..(60 * 365 + 15) {
        let ts = day * 86_400;
        let out = format_timestamp_iso(ts);
        let date_part = &out[..10];
        let (y, m, d) = (
            date_part[0..4].parse::<u32>().expect("年份必须可解析"),
            date_part[5..7].parse::<u32>().expect("月份必须可解析"),
            date_part[8..10].parse::<u32>().expect("日必须可解析"),
        );
        assert!((1970..=2031).contains(&y), "年份越界: ts={ts} out={out}");
        assert!((1..=12).contains(&m), "月份越界: ts={ts} out={out}");
        assert!((1..=31).contains(&d), "日越界: ts={ts} out={out}");
        assert!(out.contains("T00:00:00Z"), "时分秒段异常: {out}");
    }
}

#[test]
fn test_set_glossary_terms_batch_transaction() {
    let cache = TranslationCache::in_memory().unwrap();
    let count = cache
        .set_glossary_terms_batch([
            ("Rust", "锈语言", true),
            ("LLM", "大语言模型", false),
            ("   ", "无效空源", true),
        ])
        .unwrap();
    assert_eq!(count, 2);

    let all = cache.get_all_glossary_terms().unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.contains(&("Rust".to_string(), "锈语言".to_string(), true)));
    assert!(all.contains(&("LLM".to_string(), "大语言模型".to_string(), false)));
}

#[test]
fn test_l1_cache_lru_evicts_least_recently_used() {
    let mut l1 = super::L1Cache::new(2);
    l1.insert("k1".into(), "v1".into());
    l1.insert("k2".into(), "v2".into());

    assert_eq!(l1.get("k1").as_deref(), Some("v1"));

    l1.insert("k3".into(), "v3".into());
    assert_eq!(l1.get("k1").as_deref(), Some("v1"));
    assert_eq!(l1.get("k2"), None, "k2 应作为最久未使用条目被淘汰");
    assert_eq!(l1.get("k3").as_deref(), Some("v3"));

    l1.remove("k1");
    l1.insert("k4".into(), "v4".into());
    assert_eq!(l1.get("k3").as_deref(), Some("v3"));
    assert_eq!(l1.get("k4").as_deref(), Some("v4"));
}
