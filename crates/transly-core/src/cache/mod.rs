use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::Result;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CacheEntry {
    pub cache_key: String,
    pub source_text: String,
    pub translated_text: String,
    pub source_lang: String,
    pub target_lang: String,
    pub engine: String,
    pub created_at: u32,
}

struct L1Cache {
    map: std::collections::HashMap<String, (String, u64)>,
    order: std::collections::VecDeque<(String, u64)>,
    next_seq: u64,
    epoch: u64,
    capacity: usize,
}

impl L1Cache {
    fn new(capacity: usize) -> Self {
        Self {
            map: std::collections::HashMap::with_capacity(capacity),
            order: std::collections::VecDeque::with_capacity(capacity),
            next_seq: 0,
            epoch: 0,
            capacity,
        }
    }

    fn bump_seq(&mut self) -> u64 {
        self.next_seq = self.next_seq.wrapping_add(1);
        self.next_seq
    }

    fn compact_if_needed(&mut self) {
        if self.order.len() > self.capacity.saturating_mul(2).max(16) {
            self.order
                .retain(|(k, seq)| self.map.get(k).is_some_and(|(_, cur)| cur == seq));
        }
    }

    fn get(&mut self, key: &str) -> Option<String> {
        let seq = self.bump_seq();
        let val = {
            let entry = self.map.get_mut(key)?;
            entry.1 = seq;
            entry.0.clone()
        };
        self.order.push_back((key.to_string(), seq));
        self.compact_if_needed();
        Some(val)
    }

    fn insert(&mut self, key: String, val: String) {
        if self.capacity == 0 {
            return;
        }
        let seq = self.bump_seq();
        if let Some(entry) = self.map.get_mut(&key) {
            entry.0 = val;
            entry.1 = seq;
            self.order.push_back((key, seq));
            self.compact_if_needed();
            return;
        }
        while self.map.len() >= self.capacity {
            let Some((oldest_key, oldest_seq)) = self.order.pop_front() else {
                break;
            };
            if self
                .map
                .get(&oldest_key)
                .is_some_and(|(_, cur)| *cur == oldest_seq)
            {
                self.map.remove(&oldest_key);
            }
        }
        self.order.push_back((key.clone(), seq));
        self.map.insert(key, (val, seq));
        self.compact_if_needed();
    }

    fn remove(&mut self, key: &str) {
        self.map.remove(key);
    }

    fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
        self.next_seq = 0;
    }
}

enum CacheBackend {
    File {
        writer: Mutex<Connection>,
        reader: Mutex<Connection>,
        path: std::path::PathBuf,
    },
    Memory {
        conn: Mutex<Connection>,
    },
}

pub struct TranslationCache {
    backend: CacheBackend,
    l1: Mutex<L1Cache>,
}

impl TranslationCache {
    pub fn new<P: AsRef<Path>>(path: P) -> Result<Self> {
        let p = path.as_ref();
        let writer = Connection::open(p)?;
        writer.execute_batch(
            r#"
            PRAGMA busy_timeout = 5000;
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            CREATE TABLE IF NOT EXISTS translation_cache (
                cache_key TEXT PRIMARY KEY,
                source_text TEXT NOT NULL,
                translated_text TEXT NOT NULL,
                source_lang TEXT NOT NULL,
                target_lang TEXT NOT NULL,
                engine TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_cache_created_at ON translation_cache(created_at DESC);

            CREATE TABLE IF NOT EXISTS glossary (
                source_term TEXT PRIMARY KEY,
                target_term TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                match_case INTEGER NOT NULL DEFAULT 1
            );

            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            "#,
        )?;

        let _ = writer.execute(
            "ALTER TABLE glossary ADD COLUMN match_case INTEGER NOT NULL DEFAULT 1",
            [],
        );

        let reader = Connection::open_with_flags(
            p,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        reader.execute_batch(
            r#"
            PRAGMA busy_timeout = 5000;
            PRAGMA query_only = ON;
            PRAGMA synchronous = NORMAL;
            "#,
        )?;

        Ok(Self {
            backend: CacheBackend::File {
                writer: Mutex::new(writer),
                reader: Mutex::new(reader),
                path: p.to_path_buf(),
            },
            l1: Mutex::new(L1Cache::new(4096)),
        })
    }

    pub fn in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS translation_cache (
                cache_key TEXT PRIMARY KEY,
                source_text TEXT NOT NULL,
                translated_text TEXT NOT NULL,
                source_lang TEXT NOT NULL,
                target_lang TEXT NOT NULL,
                engine TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_cache_created_at ON translation_cache(created_at DESC);

            CREATE TABLE IF NOT EXISTS glossary (
                source_term TEXT PRIMARY KEY,
                target_term TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                match_case INTEGER NOT NULL DEFAULT 1
            );

            CREATE TABLE IF NOT EXISTS app_settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            "#,
        )?;
        Ok(Self {
            backend: CacheBackend::Memory {
                conn: Mutex::new(conn),
            },
            l1: Mutex::new(L1Cache::new(4096)),
        })
    }

    pub fn open_default(data_dir: impl AsRef<Path>) -> Arc<Self> {
        let p = data_dir.as_ref();
        let _ = std::fs::create_dir_all(p);
        let cache = Self::new(p.join("cache.db"))
            .unwrap_or_else(|_| Self::in_memory().expect("内存耗尽，无法建立内存缓存连接"));
        Arc::new(cache)
    }

    #[inline]
    fn with_reader<F, R>(&self, f: F) -> Result<R>
    where
        F: FnOnce(&Connection) -> Result<R>,
    {
        match &self.backend {
            CacheBackend::File { reader, .. } => {
                let guard = reader
                    .lock()
                    .map_err(|e| crate::Error::Internal(e.to_string()))?;
                f(&guard)
            }
            CacheBackend::Memory { conn } => {
                let guard = conn
                    .lock()
                    .map_err(|e| crate::Error::Internal(e.to_string()))?;
                f(&guard)
            }
        }
    }

    #[inline]
    fn with_writer<F, R>(&self, f: F) -> Result<R>
    where
        F: FnOnce(&mut Connection) -> Result<R>,
    {
        match &self.backend {
            CacheBackend::File { writer, .. } => {
                let mut guard = writer
                    .lock()
                    .map_err(|e| crate::Error::Internal(e.to_string()))?;
                f(&mut guard)
            }
            CacheBackend::Memory { conn } => {
                let mut guard = conn
                    .lock()
                    .map_err(|e| crate::Error::Internal(e.to_string()))?;
                f(&mut guard)
            }
        }
    }

    pub fn generate_key(text: &str, source_lang: &str, target_lang: &str, engine: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update((text.len() as u64).to_le_bytes());
        hasher.update(text.as_bytes());
        hasher.update((source_lang.len() as u64).to_le_bytes());
        hasher.update(source_lang.as_bytes());
        hasher.update((target_lang.len() as u64).to_le_bytes());
        hasher.update(target_lang.as_bytes());
        hasher.update((engine.len() as u64).to_le_bytes());
        hasher.update(engine.as_bytes());
        format!("{:x}", hasher.finalize())
    }

    pub fn get(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
        engine: &str,
    ) -> Result<Option<String>> {
        let key = Self::generate_key(text, source_lang, target_lang, engine);
        let mut read_epoch = None;
        if let Ok(mut guard) = self.l1.lock() {
            if let Some(hit) = guard.get(&key) {
                return Ok(Some(hit));
            }
            read_epoch = Some(guard.epoch);
        }

        let db_res = self.with_reader(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT translated_text FROM translation_cache WHERE cache_key = ?1",
            )?;
            let mut rows = stmt.query(params![key])?;

            if let Some(row) = rows.next()? {
                let res: String = row.get(0)?;
                Ok(Some(res))
            } else {
                Ok(None)
            }
        })?;

        if let (Some(ref val), Some(expected_epoch)) = (&db_res, read_epoch) {
            if let Ok(mut guard) = self.l1.lock() {
                if guard.epoch == expected_epoch {
                    guard.insert(key, val.clone());
                }
            }
        }

        Ok(db_res)
    }

    pub fn get_by_keys(
        &self,
        keys: &[String],
    ) -> Result<std::collections::HashMap<String, String>> {
        let mut result = std::collections::HashMap::with_capacity(keys.len());
        let mut missing_keys = Vec::new();
        let mut read_epoch = None;

        if let Ok(mut guard) = self.l1.lock() {
            read_epoch = Some(guard.epoch);
            for k in keys {
                if let Some(val) = guard.get(k) {
                    result.insert(k.clone(), val);
                } else {
                    missing_keys.push(k.as_str());
                }
            }
        } else {
            missing_keys.extend(keys.iter().map(|s| s.as_str()));
        }

        if missing_keys.is_empty() {
            return Ok(result);
        }

        let mut fetched_from_db = Vec::new();
        self.with_reader(|conn| {
            for chunk in missing_keys.chunks(100) {
                let placeholders: Vec<String> = (1..=chunk.len()).map(|i| format!("?{i}")).collect();
                let sql = format!(
                    "SELECT cache_key, translated_text FROM translation_cache WHERE cache_key IN ({})",
                    placeholders.join(",")
                );
                let mut stmt = conn.prepare(&sql)?;
                let params: Vec<&dyn rusqlite::ToSql> =
                    chunk.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
                let mut rows = stmt.query(params.as_slice())?;
                while let Some(row) = rows.next()? {
                    let k: String = row.get(0)?;
                    let v: String = row.get(1)?;
                    fetched_from_db.push((k.clone(), v.clone()));
                    result.insert(k, v);
                }
            }
            Ok(())
        })?;

        if let Some(expected_epoch) = read_epoch {
            if let Ok(mut guard) = self.l1.lock() {
                if guard.epoch == expected_epoch {
                    for (k, v) in fetched_from_db {
                        guard.insert(k, v);
                    }
                }
            }
        }

        Ok(result)
    }

    pub fn set(
        &self,
        text: &str,
        translated: &str,
        source_lang: &str,
        target_lang: &str,
        engine: &str,
    ) -> Result<()> {
        let key = Self::generate_key(text, source_lang, target_lang, engine);

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;

        self.with_writer(|conn| {
            conn.execute(
                r#"
                INSERT OR REPLACE INTO translation_cache 
                (cache_key, source_text, translated_text, source_lang, target_lang, engine, created_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                "#,
                params![key, text, translated, source_lang, target_lang, engine, now],
            )?;
            Ok(())
        })?;

        if let Ok(mut guard) = self.l1.lock() {
            guard.insert(key, translated.to_string());
        }

        Ok(())
    }

    pub fn set_batch<'a, I>(&self, entries: I) -> Result<()>
    where
        I: IntoIterator<Item = (&'a str, &'a str, &'a str, &'a str, &'a str)>,
    {
        let items: Vec<(&'a str, &'a str, &'a str, &'a str, &'a str)> =
            entries.into_iter().collect();
        if items.is_empty() {
            return Ok(());
        }

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;

        self.with_writer(|conn| {
            let tx = conn.transaction()?;
            {
                let mut stmt = tx.prepare_cached(
                    r#"
                    INSERT OR REPLACE INTO translation_cache 
                    (cache_key, source_text, translated_text, source_lang, target_lang, engine, created_at)
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                    "#,
                )?;

                for (text, translated, source_lang, target_lang, engine) in &items {
                    let key = Self::generate_key(text, source_lang, target_lang, engine);
                    stmt.execute(params![
                        key,
                        text,
                        translated,
                        source_lang,
                        target_lang,
                        engine,
                        now
                    ])?;
                }
            }
            tx.commit()?;
            Ok(())
        })?;

        if let Ok(mut guard) = self.l1.lock() {
            for (text, translated, source_lang, target_lang, engine) in &items {
                let key = Self::generate_key(text, source_lang, target_lang, engine);
                guard.insert(key, translated.to_string());
            }
        }

        Ok(())
    }

    pub fn cleanup_older_than_days(&self, days: u32) -> Result<usize> {
        let cutoff = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64
            - (days as i64 * 86400);

        let deleted = self.with_writer(|conn| {
            let deleted = conn.execute(
                "DELETE FROM translation_cache WHERE created_at < ?1",
                params![cutoff],
            )?;
            Ok(deleted)
        })?;

        if let Ok(mut guard) = self.l1.lock() {
            guard.clear();
            guard.epoch = guard.epoch.wrapping_add(1);
        }

        Ok(deleted)
    }

    pub fn trim_to_max_items(&self, max_items: usize) -> Result<usize> {
        let deleted = self.with_writer(|conn| {
            let deleted = conn.execute(
                r#"
                DELETE FROM translation_cache 
                WHERE rowid IN (
                    SELECT rowid FROM translation_cache 
                    ORDER BY created_at DESC, rowid DESC 
                    LIMIT -1 OFFSET ?1
                )
                "#,
                params![max_items as i64],
            )?;
            Ok(deleted)
        })?;

        if let Ok(mut guard) = self.l1.lock() {
            guard.clear();
            guard.epoch = guard.epoch.wrapping_add(1);
        }

        Ok(deleted)
    }

    pub fn get_all_glossary_terms(&self) -> Result<Vec<(String, String, bool)>> {
        self.with_reader(|conn| {
            let mut stmt = conn.prepare_cached(
                "SELECT source_term, target_term, match_case FROM glossary ORDER BY created_at ASC",
            )?;
            let rows = stmt.query_map([], |row| {
                let match_case_val: i64 = row.get(2)?;
                Ok((row.get(0)?, row.get(1)?, match_case_val != 0))
            })?;

            let mut terms = Vec::new();
            for item in rows {
                terms.push(item?);
            }
            Ok(terms)
        })
    }

    pub fn set_glossary_term(&self, source: &str, target: &str, match_case: bool) -> Result<()> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;

        self.with_writer(|conn| {
            conn.execute(
                r#"
                INSERT OR REPLACE INTO glossary (source_term, target_term, created_at, match_case)
                VALUES (?1, ?2, ?3, ?4)
                "#,
                params![source, target, now, if match_case { 1 } else { 0 }],
            )?;
            Ok(())
        })
    }

    pub fn set_glossary_terms_batch<'a, I>(&self, entries: I) -> Result<usize>
    where
        I: IntoIterator<Item = (&'a str, &'a str, bool)>,
    {
        let items: Vec<(&'a str, &'a str, bool)> = entries
            .into_iter()
            .filter(|(src, tgt, _)| !src.trim().is_empty() && !tgt.trim().is_empty())
            .collect();
        if items.is_empty() {
            return Ok(0);
        }

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;

        self.with_writer(|conn| {
            let tx = conn.transaction()?;
            {
                let mut stmt = tx.prepare_cached(
                    r#"
                    INSERT OR REPLACE INTO glossary (source_term, target_term, created_at, match_case)
                    VALUES (?1, ?2, ?3, ?4)
                    "#,
                )?;
                for (source, target, match_case) in &items {
                    stmt.execute(params![
                        source,
                        target,
                        now,
                        if *match_case { 1 } else { 0 }
                    ])?;
                }
            }
            tx.commit()?;
            Ok(items.len())
        })
    }

    pub fn delete_glossary_term(&self, source: &str) -> Result<()> {
        self.with_writer(|conn| {
            conn.execute(
                "DELETE FROM glossary WHERE source_term = ?1",
                params![source],
            )?;
            Ok(())
        })
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        self.with_reader(|conn| {
            let mut stmt = conn.prepare_cached("SELECT value FROM app_settings WHERE key = ?1")?;
            let mut rows = stmt.query(params![key])?;
            if let Some(row) = rows.next()? {
                Ok(Some(row.get(0)?))
            } else {
                Ok(None)
            }
        })
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.with_writer(|conn| {
            conn.execute(
                r#"
                INSERT INTO app_settings (key, value) VALUES (?1, ?2)
                ON CONFLICT(key) DO UPDATE SET value = excluded.value
                "#,
                params![key, value],
            )?;
            Ok(())
        })
    }

    pub fn delete_setting(&self, key: &str) -> Result<()> {
        self.with_writer(|conn| {
            conn.execute("DELETE FROM app_settings WHERE key = ?1", params![key])?;
            Ok(())
        })
    }

    pub fn clear_all_cache(&self) -> Result<usize> {
        let deleted = self.with_writer(|conn| {
            let deleted = conn.execute("DELETE FROM translation_cache", [])?;
            if matches!(self.backend, CacheBackend::File { .. }) {
                let _ = conn.execute_batch(
                    r#"
                    VACUUM;
                    PRAGMA wal_checkpoint(TRUNCATE);
                    "#,
                );
            }
            Ok(deleted)
        })?;

        if let Ok(mut guard) = self.l1.lock() {
            guard.clear();
            guard.epoch = guard.epoch.wrapping_add(1);
        }

        Ok(deleted)
    }

    pub fn list_recent(&self, limit: u32, offset: u32) -> Result<Vec<CacheEntry>> {
        self.with_reader(|conn| {
            let mut stmt = conn.prepare_cached(
                r#"
                SELECT cache_key, source_text, translated_text, source_lang, target_lang, engine, created_at
                FROM translation_cache
                ORDER BY created_at DESC, rowid DESC
                LIMIT ?1 OFFSET ?2
                "#,
            )?;

            let rows = stmt.query_map(params![limit as i64, offset as i64], |row| {
                Ok(CacheEntry {
                    cache_key: row.get(0)?,
                    source_text: row.get(1)?,
                    translated_text: row.get(2)?,
                    source_lang: row.get(3)?,
                    target_lang: row.get(4)?,
                    engine: row.get(5)?,
                    created_at: row.get::<_, i64>(6)? as u32,
                })
            })?;

            let mut entries = Vec::new();
            for item in rows {
                entries.push(item?);
            }
            Ok(entries)
        })
    }

    pub fn search(&self, keyword: &str, limit: u32, offset: u32) -> Result<Vec<CacheEntry>> {
        let trimmed = keyword.trim();
        if trimmed.is_empty() {
            return self.list_recent(limit, offset);
        }

        self.with_reader(|conn| {
            let escaped: String = trimmed
                .chars()
                .flat_map(|c| match c {
                    '\\' => vec!['\\', '\\'],
                    '%' => vec!['\\', '%'],
                    '_' => vec!['\\', '_'],
                    other => vec![other],
                })
                .collect();
            let pattern = format!("%{escaped}%");
            let mut stmt = conn.prepare_cached(
                r#"
                SELECT cache_key, source_text, translated_text, source_lang, target_lang, engine, created_at
                FROM translation_cache
                WHERE source_text LIKE ?1 ESCAPE '\' OR translated_text LIKE ?1 ESCAPE '\'
                ORDER BY created_at DESC, rowid DESC
                LIMIT ?2 OFFSET ?3
                "#,
            )?;

            let rows = stmt.query_map(params![pattern, limit as i64, offset as i64], |row| {
                Ok(CacheEntry {
                    cache_key: row.get(0)?,
                    source_text: row.get(1)?,
                    translated_text: row.get(2)?,
                    source_lang: row.get(3)?,
                    target_lang: row.get(4)?,
                    engine: row.get(5)?,
                    created_at: row.get::<_, i64>(6)? as u32,
                })
            })?;

            let mut entries = Vec::new();
            for item in rows {
                entries.push(item?);
            }
            Ok(entries)
        })
    }

    pub fn delete_entry(&self, cache_key: &str) -> Result<bool> {
        let deleted = self.with_writer(|conn| {
            let deleted = conn.execute(
                "DELETE FROM translation_cache WHERE cache_key = ?1",
                params![cache_key],
            )?;
            Ok(deleted > 0)
        })?;

        if let Ok(mut guard) = self.l1.lock() {
            guard.remove(cache_key);
            guard.epoch = guard.epoch.wrapping_add(1);
        }

        Ok(deleted)
    }
}

mod export;

#[cfg(test)]
use export::format_timestamp_iso;

#[cfg(test)]
mod tests;
