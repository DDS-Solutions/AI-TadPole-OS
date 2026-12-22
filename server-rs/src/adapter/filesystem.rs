//! @docs ARCHITECTURE:Infrastructure
//!
//! ### AI Context Alignment
//! - **Subsystem**: Sovereign Engine / filesystem
//!
//! ### AI Assist Note
//! - Compare canonical path components at both workspace boundary checks.
//!
//! ### 🔍 Debugging & Observability
//! - **Telemetry Targets**: none declared

use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};
use tokio::fs;

#[derive(Clone)]
pub struct FilesystemAdapter {
    pub root_path: PathBuf,
}

impl FilesystemAdapter {
    /// Creates a new adapter. The `root_path` is created if it doesn't exist,
    /// then immediately canonicalized to get its real, symlink-resolved path.
    /// This is the SEC-04 defense: prevents symlink-based sandbox escapes.
    pub fn new(root_path: PathBuf) -> Self {
        // We'll lazily canonicalize on first use to avoid blocking in new().
        Self { root_path }
    }

    /// Verifies the requested path stays inside the workspace.
    ///
    /// ### 🛡️ Security Model: Sandbox Defense (SEC-04)
    /// 1. **Component Filtering**: Rejects NUL bytes, reserved device names, and
    ///    explicit `..` parent directory components before resolution.
    /// 2. **Canonicalization**: Resolves all symlinks and relative segments
    ///    using the OS's real-path resolution (failing closed on OS error).
    /// 3. **Subpath Assertion**: Verifies that the resulting real path
    ///    starts with the canonicalized workspace root.
    ///
    /// Canonicalization checks symlink containment at validation time. It does
    /// not make validation and the later filesystem operation atomic.
    pub async fn get_safe_path(&self, requested_path: &str) -> Result<PathBuf> {
        if requested_path.contains('\0') {
            return Err(anyhow!(
                "🚫 SECURITY FAULT: Path contains illegal NUL byte."
            ));
        }
        // Build the candidate path (without canonicalization first)
        let mut candidate = self.root_path.clone();

        for component in Path::new(requested_path).components() {
            match component {
                std::path::Component::Normal(c) => candidate.push(c),
                std::path::Component::ParentDir => {
                    return Err(anyhow!("🚫 SECURITY FAULT: Illegal path traversal attempt detected. Access denied."));
                }
                // Ignore absolute roots/prefixes to keep path relative to our root
                std::path::Component::RootDir | std::path::Component::Prefix(_) => {}
                _ => {}
            }
        }

        // Resolve the real root (SEC-04: canonicalize to defeat symlinks).
        // We use the parent chain to canonicalize even if the leaf doesn't exist yet.
        let canonical_root = canonicalize_or_create(&self.root_path).await?;
        let canonical_candidate =
            canonicalize_or_create_parent(&candidate, &canonical_root).await?;

        if !contains_workspace_path(&canonical_root, &canonical_candidate) {
            return Err(anyhow!(
                "🚫 SECURITY FAULT: Attempted to access '{}' which is outside the designated workspace '{}'.",
                canonical_candidate.display(),
                canonical_root.display()
            ));
        }

        if crate::security::path_guard::is_device_file(&canonical_candidate) {
            return Err(anyhow!(
                "🚫 SECURITY FAULT: Access to reserved system/device file '{}' is forbidden.",
                requested_path
            ));
        }

        Ok(canonical_candidate)
    }

    pub async fn write_file(&self, filename: &str, content: &str) -> Result<()> {
        let path = self.get_safe_path(filename).await?;

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).await?;
        }

        fs::write(path, content).await?;
        Ok(())
    }

    pub async fn read_file(&self, filename: &str) -> Result<String> {
        let path = self.get_safe_path(filename).await?;
        const MAX_WORKSPACE_READ_BYTES: u64 = 10 * 1024 * 1024;
        let metadata = fs::metadata(&path).await?;
        if metadata.len() > MAX_WORKSPACE_READ_BYTES {
            return Err(anyhow!(
                "File '{}' size ({} bytes) exceeds maximum read limit ({} bytes)",
                filename,
                metadata.len(),
                MAX_WORKSPACE_READ_BYTES
            ));
        }
        let content = fs::read_to_string(path).await?;
        Ok(content)
    }

    pub async fn get_file_size(&self, filename: &str) -> Result<u64> {
        let path = self.get_safe_path(filename).await?;
        let metadata = fs::metadata(path).await?;
        Ok(metadata.len())
    }

    pub async fn list_files(&self, dir: &str) -> Result<Vec<String>> {
        let path = self.get_safe_path(dir).await?;

        if !fs::try_exists(&path).await.unwrap_or(false) {
            return Ok(vec![]);
        }

        let mut entries = fs::read_dir(path).await?;
        let mut files = Vec::new();

        while let Some(entry) = entries.next_entry().await? {
            let name = entry.file_name().to_string_lossy().to_string();
            let is_dir = entry.file_type().await?.is_dir();
            files.push(if is_dir { format!("{}/", name) } else { name });
        }

        files.sort(); // deterministic order
        Ok(files)
    }

    pub async fn delete_file(&self, filename: &str) -> Result<()> {
        let path = self.get_safe_path(filename).await?;
        let meta = match fs::symlink_metadata(&path).await {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        if meta.file_type().is_symlink() {
            return Err(anyhow!(
                "🚫 SECURITY FAULT: Refusing to delete symlink target '{}'.",
                path.display()
            ));
        }
        if meta.is_file() {
            fs::remove_file(path).await?;
        } else if meta.is_dir() {
            fs::remove_dir_all(path).await?;
        }
        Ok(())
    }
}

// ─────────────────────────────────────────────────────────
//  HELPERS
// ─────────────────────────────────────────────────────────

/// Canonicalize a path, creating the directory first if it doesn't exist.
/// This handles the common case where the workspace root hasn't been created yet.
///
/// ### ⚠️ Critical Path Resolution
/// We must create the directory *before* canonicalization, as standard OS
/// "realpath" wrappers often fail or return inconsistent results for non-existent
/// terminal nodes.
async fn canonicalize_or_create(path: &Path) -> Result<PathBuf> {
    if !fs::try_exists(path).await.unwrap_or(false) {
        fs::create_dir_all(path).await.map_err(|e| {
            anyhow!(
                "Failed to create workspace root '{}': {}",
                path.display(),
                e
            )
        })?;
    }
    fs::canonicalize(path).await.map_err(|e| {
        anyhow!(
            "Failed to canonicalize workspace root '{}': {}",
            path.display(),
            e
        )
    })
}

/// Canonicalize by walking up the path until we find an existing component,
/// then append the remaining leaf segments. Detects and blocks dangling or external symlinks.
async fn canonicalize_or_create_parent(path: &Path, canonical_root: &Path) -> Result<PathBuf> {
    // Walk up the tree to find the nearest existing ancestor
    let mut existing = path.to_path_buf();
    let mut suffix = Vec::new();

    loop {
        match fs::symlink_metadata(&existing).await {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    // Check if this symlink can be canonicalized
                    match fs::canonicalize(&existing).await {
                        Ok(target_canon) => {
                            if !contains_workspace_path(canonical_root, &target_canon) {
                                return Err(anyhow!(
                                    "🚫 SECURITY FAULT: Symlink at '{}' points outside workspace to '{}'.",
                                    existing.display(),
                                    target_canon.display()
                                ));
                            }
                            existing = target_canon;
                            break;
                        }
                        Err(_) => {
                            return Err(anyhow!(
                                "🚫 SECURITY FAULT: Dangling symlink detected at '{}'. Cannot resolve target.",
                                existing.display()
                            ));
                        }
                    }
                } else {
                    // Regular file or directory exists
                    break;
                }
            }
            Err(_) => {
                // Node does not exist on disk
                if let Some(name) = existing.file_name() {
                    suffix.push(name.to_os_string());
                }
                match existing.parent() {
                    Some(p) => existing = p.to_path_buf(),
                    None => break,
                }
            }
        }
    }

    let mut canonical = fs::canonicalize(&existing).await.map_err(|e| {
        anyhow!(
            "🚫 SECURITY FAULT: Failed to canonicalize path '{}': {}",
            existing.display(),
            e
        )
    })?;

    // Re-append the non-existent suffix in reverse
    for part in suffix.into_iter().rev() {
        canonical.push(part);
    }

    Ok(canonical)
}

fn contains_workspace_path(root: &Path, candidate: &Path) -> bool {
    crate::security::path_guard::strip_unc_prefix(candidate)
        .starts_with(crate::security::path_guard::strip_unc_prefix(root))
}

#[cfg(test)]
mod boundary_tests {
    use super::*;

    #[test]
    fn workspace_boundary_uses_components() {
        let base = std::env::temp_dir();
        let root = base.join("tadpole-workspace");
        assert!(contains_workspace_path(
            &root,
            &root.join("nested/file.txt")
        ));
        assert!(!contains_workspace_path(
            &root,
            &base.join("tadpole-workspace-other/file.txt")
        ));
        assert!(!contains_workspace_path(&root, &base));
    }

    #[cfg(windows)]
    #[test]
    fn workspace_boundary_accepts_canonical_windows_prefix() {
        assert!(contains_workspace_path(
            Path::new(r"C:\workspace"),
            Path::new(r"\\?\C:\workspace\file.txt"),
        ));
        assert!(!contains_workspace_path(
            Path::new(r"C:\workspace"),
            Path::new(r"\\?\C:\workspace-other\file.txt"),
        ));
    }

    #[tokio::test]
    async fn rejects_nul_byte_and_reserved_device_files() {
        let temp = tempfile::tempdir().unwrap();
        let adapter = FilesystemAdapter::new(temp.path().to_path_buf());
        assert!(adapter.get_safe_path("bad\0file.txt").await.is_err());
        assert!(adapter.get_safe_path("CON").await.is_err());
        assert!(adapter.get_safe_path("nested/NUL.txt").await.is_err());
        assert!(adapter.get_safe_path("safe/report.md").await.is_ok());
    }
}
