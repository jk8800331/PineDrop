use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use lan_im_proto::{sanitize_rel_path, FileOfferItem};
use tokio::io::AsyncReadExt;

/// Compute BLAKE3 digest for a local file without loading it fully into memory.
pub async fn hash_file_blake3(path: &Path) -> Result<[u8; 32]> {
    let mut file = tokio::fs::File::open(path)
        .await
        .with_context(|| format!("failed to open file for hashing: {}", path.display()))?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = file.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(*hasher.finalize().as_bytes())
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
