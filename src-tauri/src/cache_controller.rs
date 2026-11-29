use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use transly_core::{Result, TranslationCache};

#[derive(Clone)]
pub struct CacheController {
    enabled: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    sync_gate: Arc<Mutex<()>>,
}

impl CacheController {
    pub fn new(initial_enabled: bool) -> Self {
        Self {
            enabled: Arc::new(AtomicBool::new(initial_enabled)),
            generation: Arc::new(AtomicU64::new(1)),
            sync_gate: Arc::new(Mutex::new(())),
        }
    }

    pub fn snapshot(&self) -> (bool, u64) {
        (
            self.enabled.load(Ordering::Relaxed),
            self.generation.load(Ordering::Relaxed),
        )
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_if_current<F>(&self, start_gen: u64, write_fn: F) -> Result<bool>
    where
        F: FnOnce() -> Result<()>,
    {
        // 门禁锁仅用于串行同步而不守护数据，中毒后继续取锁不会暴露不一致状态。
        let _guard = self.sync_gate.lock().unwrap_or_else(|e| e.into_inner());
        if self.enabled.load(Ordering::Relaxed)
            && self.generation.load(Ordering::Relaxed) == start_gen
        {
            write_fn().map(|_| true)
        } else {
            Ok(false)
        }
    }

    pub fn disable_and_clear(&self, cache: &TranslationCache) -> Result<usize> {
        let _guard = self.sync_gate.lock().unwrap_or_else(|e| e.into_inner());
        self.enabled.store(false, Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::SeqCst);
        cache.clear_all_cache()
    }

    pub fn clear_only(&self, cache: &TranslationCache) -> Result<usize> {
        let _guard = self.sync_gate.lock().unwrap_or_else(|e| e.into_inner());
        self.generation.fetch_add(1, Ordering::SeqCst);
        cache.clear_all_cache()
    }

    pub fn enable(&self) {
        let _guard = self.sync_gate.lock().unwrap_or_else(|e| e.into_inner());
        self.enabled.store(true, Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
}

/// 在阻塞线程池中执行缓存写入，避免 SQLite 锁等待阻塞 async 工作线程。
pub async fn write_cache_offloaded<F>(controller: Arc<CacheController>, start_gen: u64, write: F)
where
    F: FnOnce() -> Result<()> + Send + 'static,
{
    match tokio::task::spawn_blocking(move || controller.set_if_current(start_gen, write)).await {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => eprintln!("[Cache Write Warning] 缓存写入失败: {e}"),
        Err(join_err) => {
            eprintln!("[Cache Write Warning] 缓存写入任务调度异常: {join_err}")
        }
    }
}

pub fn batch_cache_writer(
    controller: Arc<CacheController>,
    cache: Arc<TranslationCache>,
    generation: u64,
) -> impl Fn(transly_core::engine::BatchCacheRows) -> transly_core::engine::BatchCacheWrite {
    move |rows| {
        let controller = controller.clone();
        let cache = cache.clone();
        Box::pin(write_cache_offloaded(controller, generation, move || {
            cache.set_batch(
                rows.iter()
                    .map(|(text, translation, source, target, engine)| {
                        (
                            text.as_str(),
                            translation.as_str(),
                            source.as_str(),
                            target.as_str(),
                            engine.as_str(),
                        )
                    }),
            )
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn batch_writer_cannot_repopulate_cleared_or_disabled_cache() {
        let cache = Arc::new(TranslationCache::in_memory().unwrap());
        let controller = Arc::new(CacheController::new(true));
        let rows = || {
            vec![(
                "hello".into(),
                "你好".into(),
                "en".into(),
                "zh-CN".into(),
                "test".into(),
            )]
        };
        let key = TranslationCache::generate_key("hello", "en", "zh-CN", "test");
        let stale_writer =
            batch_cache_writer(controller.clone(), cache.clone(), controller.snapshot().1);
        stale_writer(rows()).await;
        assert_eq!(
            cache.get_by_keys(std::slice::from_ref(&key)).unwrap().len(),
            1
        );
        controller.clear_only(&cache).unwrap();
        stale_writer(rows()).await;
        assert!(cache
            .get_by_keys(std::slice::from_ref(&key))
            .unwrap()
            .is_empty());
        let stale_writer =
            batch_cache_writer(controller.clone(), cache.clone(), controller.snapshot().1);
        controller.disable_and_clear(&cache).unwrap();
        stale_writer(rows()).await;
        assert!(cache.get_by_keys(&[key]).unwrap().is_empty());
    }
}
