//! @docs ARCHITECTURE:Registry
//!
//! ### AI Context Alignment
//! - **Subsystem**: Sovereign Engine / Agent Runner / cache
//!
//! ### ⚠️ Invariants & Non-Negotiables
//! - `[Behavioral]` Tool outputs cached by (tool, args, root) are invalidated on file mtime modification or explicit path invalidation (enforced_by: `test_shared_tool_cache_mtime_invalidation`, `test_shared_tool_cache_invalidate_path`).
//!
//! ### 🔍 Debugging & Observability
//! - **Local Errors**: none
//! - **Telemetry Targets**: none declared
//! - **Witness Tests**: `test_shared_tool_cache_basic`, `test_shared_tool_cache_mtime_invalidation`, `test_shared_tool_cache_invalidate_path`

use crate::agent::types::TokenUsage;
use lru::LruCache;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Maximum cached read-only tool results retained in memory per engine instance.
pub const MAX_TOOL_CACHE_ENTRIES: usize = 512;

#[derive(Clone, Debug)]
pub struct CacheValue {
    pub output: String,
    pub usage: Option<TokenUsage>,
    pub file_path: Option<PathBuf>,
    pub mtime: Option<SystemTime>,
    pub size: u64,
}

impl CacheValue {
    fn is_stale(&self) -> bool {
        let Some(ref path) = self.file_path else {
            return false;
        };
        let Ok(metadata) = std::fs::metadata(path) else {
            return true;
        };
        self.mtime != metadata.modified().ok() || self.size != metadata.len()
    }
}

pub struct SharedToolCache {
    cache: LruCache<(String, String, String), CacheValue>,
}

impl SharedToolCache {
    pub fn new() -> Self {
        Self::with_capacity(
            NonZeroUsize::new(MAX_TOOL_CACHE_ENTRIES).expect("MAX_TOOL_CACHE_ENTRIES is non-zero"),
        )
    }

    pub fn with_capacity(capacity: NonZeroUsize) -> Self {
        Self {
            cache: LruCache::new(capacity),
        }
    }

    pub fn get(
        &mut self,
        tool_name: &str,
        args_str: &str,
        workspace_root: &str,
    ) -> Option<(String, Option<TokenUsage>)> {
        let key = (
            tool_name.to_string(),
            args_str.to_string(),
            workspace_root.to_string(),
        );

        if self.cache.peek(&key)?.is_stale() {
            self.cache.pop(&key);
            return None;
        }

        self.cache
            .get(&key)
            .map(|val| (val.output.clone(), val.usage.clone()))
    }

    pub fn insert(
        &mut self,
        tool_name: &str,
        args_str: &str,
        workspace_root: &str,
        output: String,
        usage: Option<TokenUsage>,
        file_path: Option<PathBuf>,
    ) {
        let key = (
            tool_name.to_string(),
            args_str.to_string(),
            workspace_root.to_string(),
        );
        let mut mtime = None;
        let mut size = 0;

        if let Some(ref path) = file_path {
            if let Ok(metadata) = std::fs::metadata(path) {
                mtime = metadata.modified().ok();
                size = metadata.len();
            }
        }

        self.cache.put(
            key,
            CacheValue {
                output,
                usage,
                file_path,
                mtime,
                size,
            },
        );
    }

    pub fn invalidate_path(&mut self, path: &Path) {
        let keys_to_remove: Vec<_> = self
            .cache
            .iter()
            .filter(|(_, val)| val.file_path.as_ref().map(|p| p == path).unwrap_or(false))
            .map(|(k, _)| k.clone())
            .collect();

        for k in keys_to_remove {
            self.cache.pop(&k);
        }
    }

    pub fn clear(&mut self) {
        self.cache.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use tempfile::tempdir;

    #[test]
    fn test_shared_tool_cache_basic() {
        let mut cache = SharedToolCache::new();
        let tool = "read_file";
        let args = r#"{"path": "test.txt"}"#;
        let root = "ws";

        assert!(cache.get(tool, args, root).is_none());

        cache.insert(tool, args, root, "file content".to_string(), None, None);

        let hit = cache.get(tool, args, root);
        assert!(hit.is_some());
        assert_eq!(hit.unwrap().0, "file content");
    }

    #[test]
    fn test_shared_tool_cache_mtime_invalidation() {
        let dir = tempdir().unwrap();
        let file_path = dir.path().join("test.txt");

        let mut file = File::create(&file_path).unwrap();
        write!(file, "hello").unwrap();

        let mut cache = SharedToolCache::new();
        let tool = "read_file";
        let args = r#"{"path": "test.txt"}"#;
        let root = dir.path().to_string_lossy().to_string();

        cache.insert(
            tool,
            args,
            &root,
            "hello".to_string(),
            None,
            Some(file_path.clone()),
        );

        let hit = cache.get(tool, args, &root);
        assert!(hit.is_some());

        // Modify file
        std::thread::sleep(std::time::Duration::from_millis(15));
        let mut file = File::create(&file_path).unwrap();
        write!(file, "hello modified").unwrap();

        let hit_after_mod = cache.get(tool, args, &root);
        assert!(hit_after_mod.is_none());
    }

    #[test]
    fn test_shared_tool_cache_invalidate_path() {
        let mut cache = SharedToolCache::new();
        let tool = "read_file";
        let args = r#"{"path": "test.txt"}"#;
        let root = "ws";
        let path = PathBuf::from("ws/test.txt");

        cache.insert(
            tool,
            args,
            root,
            "hello".to_string(),
            None,
            Some(path.clone()),
        );

        cache.invalidate_path(&path);

        assert!(cache.get(tool, args, root).is_none());
    }

    #[test]
    fn test_shared_tool_cache_evicts_lru_past_capacity() {
        let mut cache = SharedToolCache::with_capacity(NonZeroUsize::new(2).unwrap());
        cache.insert("read_file", "a", "ws", "val_a".to_string(), None, None);
        cache.insert("read_file", "b", "ws", "val_b".to_string(), None, None);

        // Touch "a" so "b" becomes least-recently used
        assert_eq!(cache.get("read_file", "a", "ws").unwrap().0, "val_a");

        cache.insert("read_file", "c", "ws", "val_c".to_string(), None, None);

        assert!(cache.get("read_file", "b", "ws").is_none());
        assert_eq!(cache.get("read_file", "a", "ws").unwrap().0, "val_a");
        assert_eq!(cache.get("read_file", "c", "ws").unwrap().0, "val_c");
    }
}
