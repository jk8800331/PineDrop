use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use lan_im_proto::{sanitize_rel_path, FileOfferItem};

/// Compute BLAKE3 digest for a local file on a blocking worker thread so large files
/// never stall Tokio's async network/event runtime.
pub async fn hash_file_blake3(path: &Path) -> Result<[u8; 32]> {
    let owned = path.to_path_buf();
    tokio::task::spawn_blocking(move || -> Result<[u8; 32]> {
        let mut file = std::fs::File::open(&owned)
            .with_context(|| format!("failed to open file for hashing: {}", owned.display()))?;
        let mut hasher = blake3::Hasher::new();
        let mut buf = vec![0u8; 2 * 1024 * 1024];
        loop {
            let n = std::io::Read::read(&mut file, &mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        Ok(*hasher.finalize().as_bytes())
    })
    .await?
}

/// Resolve a safe destination path inside `download_dir`, deduplicating filenames if needed.
pub fn resolve_safe_target(download_dir: &Path, raw_rel_path: &str) -> Result<PathBuf> {
    let safe_rel = sanitize_rel_path(raw_rel_path)?;
    let candidate = download_dir.join(&safe_rel);
    if !candidate.exists() {
        return Ok(candidate);
    }
    let parent = candidate.parent().unwrap_or(download_dir);
    let stem = candidate
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let ext = candidate.extension().and_then(|e| e.to_str());
    for idx in 1..10_000 {
        let name = match ext {
            Some(ext) => format!("{stem} ({idx}).{ext}"),
            None => format!("{stem} ({idx})"),
        };
        let next = parent.join(name);
        if !next.exists() {
            return Ok(next);
        }
    }
    Ok(candidate)
}

/// Collect `(local_path, safe_rel_path, byte_size)` entries from a mix of files and folders.
/// Directories are traversed recursively while preserving their root folder name and skipping symlinks.
pub async fn collect_transfer_paths(paths: &[PathBuf]) -> Result<Vec<(PathBuf, String, u64)>> {
    let mut collected = Vec::new();
    for raw in paths {
        let meta = match tokio::fs::symlink_metadata(raw).await {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            let name = raw
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_string();
            let safe = sanitize_rel_path(&name)?;
            collected.push((raw.clone(), safe, meta.len()));
        } else if meta.is_dir() {
            let root_name = raw
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("folder")
                .to_string();
            let mut stack = vec![raw.clone()];
            while let Some(dir) = stack.pop() {
                let mut entries = match tokio::fs::read_dir(&dir).await {
                    Ok(rd) => rd,
                    Err(_) => continue,
                };
                while let Ok(Some(entry)) = entries.next_entry().await {
                    let path = entry.path();
                    let ft = match entry.file_type().await {
                        Ok(t) => t,
                        Err(_) => continue,
                    };
                    if ft.is_symlink() {
                        continue;
                    }
                    if ft.is_dir() {
                        stack.push(path);
                    } else if ft.is_file() {
                        let rel = match path.strip_prefix(raw) {
                            Ok(r) => r.to_string_lossy().replace('\\', "/"),
                            Err(_) => continue,
                        };
                        let joined = format!("{root_name}/{rel}");
                        if let Ok(safe) = sanitize_rel_path(&joined) {
                            let size = tokio::fs::metadata(&path)
                                .await
                                .map(|m| m.len())
                                .unwrap_or(0);
                            collected.push((path, safe, size));
                        }
                    }
                }
            }
        }
    }
    Ok(collected)
}

/// Compute total bytes for a batch of offer items.
pub fn total_offer_bytes(items: &[FileOfferItem]) -> u64 {
    items.iter().map(|item| item.size).sum()
}

/// Temporary `.part` path colocated with target so final rename is atomic on the same volume.
pub fn part_file_path(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    target.with_file_name(name)
}

/// Summary returned after changing the download directory and optionally migrating files.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DownloadDirChangeResult {
    pub download_dir: PathBuf,
    pub migrated_files: u64,
    pub migrated_bytes: u64,
    pub skipped_files: u64,
}

/// Validate that `new_dir` is distinct from `old_dir` and not nested inside `old_dir`
/// (which would cause infinite recursion when migrating files).
pub fn validate_migration_dirs(old_dir: &Path, new_dir: &Path) -> Result<()> {
    let norm_old = normalize_abs(old_dir);
    let norm_new = normalize_abs(new_dir);
    if norm_new.starts_with(&norm_old) && norm_new != norm_old {
        anyhow::bail!("新保存目录不能位于当前保存目录内部，请选择其他位置");
    }
    Ok(())
}

fn normalize_abs(path: &Path) -> PathBuf {
    if let Ok(canon) = std::fs::canonicalize(path) {
        return canon;
    }
    let sep = std::path::MAIN_SEPARATOR_STR;
    let normalized = path.to_string_lossy().replace(['\\', '/'], sep);
    let trimmed = normalized.trim_end_matches(['\\', '/']);
    let source = if trimmed.is_empty() {
        normalized.as_str()
    } else {
        trimmed
    };
    let mut out = PathBuf::new();
    for comp in Path::new(source).components() {
        out.push(comp);
    }
    out
}

/// Migrate all regular files from `old_dir` into `new_dir`, preserving subdirectory structure.
/// Uses `rename` first (instant on the same disk) and falls back to `copy + remove_file`
/// across volumes. Never overwrites existing files on collision.
pub async fn migrate_download_dir(
    old_dir: &Path,
    new_dir: &Path,
) -> Result<DownloadDirChangeResult> {
    tokio::fs::create_dir_all(new_dir)
        .await
        .with_context(|| format!("无法创建新保存目录: {}", new_dir.display()))?;

    validate_migration_dirs(old_dir, new_dir)?;

    let mut result = DownloadDirChangeResult {
        download_dir: new_dir.to_path_buf(),
        migrated_files: 0,
        migrated_bytes: 0,
        skipped_files: 0,
    };

    if normalize_abs(old_dir) == normalize_abs(new_dir) || !old_dir.exists() {
        return Ok(result);
    }

    let mut stack = vec![old_dir.to_path_buf()];
    let mut visited_dirs = Vec::new();

    while let Some(dir) = stack.pop() {
        let mut entries = match tokio::fs::read_dir(&dir).await {
            Ok(rd) => rd,
            Err(_) => {
                result.skipped_files += 1;
                continue;
            }
        };
        if dir != old_dir {
            visited_dirs.push(dir.clone());
        }
        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = entry.path();
            let file_type = match entry.file_type().await {
                Ok(ft) => ft,
                Err(_) => {
                    result.skipped_files += 1;
                    continue;
                }
            };
            if file_type.is_symlink() {
                result.skipped_files += 1;
                continue;
            }
            if file_type.is_dir() {
                stack.push(path);
                continue;
            }
            if !file_type.is_file() {
                continue;
            }

            let rel = match path.strip_prefix(old_dir) {
                Ok(r) => r.to_path_buf(),
                Err(_) => {
                    result.skipped_files += 1;
                    continue;
                }
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            let target = match resolve_safe_target(new_dir, &rel_str) {
                Ok(t) => t,
                Err(_) => {
                    result.skipped_files += 1;
                    continue;
                }
            };
            if let Some(parent) = target.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            let size = tokio::fs::metadata(&path)
                .await
                .map(|m| m.len())
                .unwrap_or(0);

            if tokio::fs::rename(&path, &target).await.is_err() {
                tokio::fs::copy(&path, &target).await?;
                let _ = tokio::fs::remove_file(&path).await;
            }

            result.migrated_files += 1;
            result.migrated_bytes += size;
        }
    }

    // Best-effort cleanup of empty subdirectories left behind.
    visited_dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for dir in visited_dirs {
        let _ = tokio::fs::remove_dir(dir).await;
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn migrate_moves_nested_files_and_avoids_overwrite() {
        let base = std::env::temp_dir().join(format!("pinedrop-mig-{}", uuid::Uuid::new_v4()));
        let old_dir = base.join("old");
        let new_dir = base.join("new");
        tokio::fs::create_dir_all(old_dir.join("sub"))
            .await
            .unwrap();
        tokio::fs::create_dir_all(&new_dir).await.unwrap();

        tokio::fs::write(old_dir.join("a.txt"), b"hello")
            .await
            .unwrap();
        tokio::fs::write(old_dir.join("sub/b.txt"), b"world!")
            .await
            .unwrap();
        // Existing file with same name in destination should not be overwritten.
        tokio::fs::write(new_dir.join("a.txt"), b"existing")
            .await
            .unwrap();

        let res = migrate_download_dir(&old_dir, &new_dir).await.unwrap();
        assert_eq!(res.migrated_files, 2);
        assert_eq!(res.migrated_bytes, 11);
        assert_eq!(
            tokio::fs::read(new_dir.join("a.txt")).await.unwrap(),
            b"existing"
        );
        assert_eq!(
            tokio::fs::read(new_dir.join("a (1).txt")).await.unwrap(),
            b"hello"
        );
        assert_eq!(
            tokio::fs::read(new_dir.join("sub/b.txt")).await.unwrap(),
            b"world!"
        );
        assert!(!old_dir.join("a.txt").exists());
        assert!(!old_dir.join("sub").exists());

        let _ = tokio::fs::remove_dir_all(&base).await;
    }

    #[test]
    fn validate_rejects_nested_destination() {
        let base = std::env::temp_dir().join("pinedrop-nested-check");
        let sub = base.join("inside");
        assert!(validate_migration_dirs(&base, &sub).is_err());
        assert!(validate_migration_dirs(&base, &base).is_ok());
    }

    #[tokio::test]
    async fn collect_transfer_paths_expands_folders() {
        let base = std::env::temp_dir().join(format!("pinedrop-walk-{}", uuid::Uuid::new_v4()));
        let folder = base.join("assets");
        tokio::fs::create_dir_all(folder.join("icons"))
            .await
            .unwrap();
        tokio::fs::write(folder.join("readme.md"), b"hi")
            .await
            .unwrap();
        tokio::fs::write(folder.join("icons/logo.png"), b"1234")
            .await
            .unwrap();

        let entries = collect_transfer_paths(&[folder.clone()]).await.unwrap();
        assert_eq!(entries.len(), 2);
        let rels: Vec<String> = entries.iter().map(|(_, r, _)| r.clone()).collect();
        assert!(rels.contains(&"assets/readme.md".to_string()));
        assert!(rels.contains(&"assets/icons/logo.png".to_string()));

        let _ = tokio::fs::remove_dir_all(&base).await;
    }
}
