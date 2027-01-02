mod image;
mod key;

pub use image::*;
pub use key::{canonical_cover_player_scope, cover_cache_id, manual_cover_id};
use key::{is_valid_blob_filename, is_valid_cache_id, sha256};

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::transaction::{ensure_regular, linked, safe_dir};

const COVER_INDEX_FILE: &str = "index.json";
const MAX_COVER_INDEX_BYTES: usize = 32 * 1024 * 1024;

/// Dedicated lock for `data/cache/covers/` writes/clears. Never held across network IO
/// and independent from `transaction::WRITER` (lyric bundle writes).
static COVER_CACHE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Serialize)]
pub struct CachedCoverData {
    pub data_url: String,
    pub source_label: String,
    pub width: u32,
    pub height: u32,
    pub cached: bool,
    pub manual: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct CoverCacheStats {
    pub file_count: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct CoverCacheClearResult {
    pub removed_files: u64,
    pub freed_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CoverIndexEntry {
    blob: String,
    source_label: String,
    width: u32,
    height: u32,
    #[serde(default)]
    manual: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_url: Option<String>,
}

pub fn covers_cache_dir(data_root: &Path) -> PathBuf {
    data_root.join("cache").join("covers")
}

fn safe_cover_cache_hierarchy(data_root: &Path) -> bool {
    let cache_parent = data_root.join("cache");
    let covers_dir = covers_cache_dir(data_root);
    safe_dir(data_root) && safe_dir(&cache_parent) && safe_dir(&covers_dir)
}

/// Distinguish missing directories from dangling links, reparse points, and IO errors.
fn check_cache_directory(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(md) if md.is_dir() && !linked(path, &md) => Ok(true),
        Ok(_) => Err(format!("Unsafe cover cache directory: {}", path.display())),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(format!("Failed to inspect {}: {err}", path.display())),
    }
}

fn cache_directory_present(data_root: &Path) -> Result<bool, String> {
    for path in [data_root.to_owned(), data_root.join("cache"), covers_cache_dir(data_root)] {
        if !check_cache_directory(&path)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn ensure_safe_cover_cache_dir(data_root: &Path) -> Result<PathBuf, String> {
    let dir = covers_cache_dir(data_root);
    for path in [data_root.to_owned(), data_root.join("cache"), dir.clone()] {
        if !check_cache_directory(&path)? {
            fs::create_dir_all(&path).map_err(|err| format!("Failed to create {}: {err}", path.display()))?;
        }
        if !check_cache_directory(&path)? {
            return Err(format!("Cover cache directory disappeared: {}", path.display()));
        }
    }
    Ok(dir)
}

fn source_label_for_tag(tag: &str) -> Option<&'static str> {
    match tag {
        "ncm" => Some("NetEase"),
        "qq" => Some("QQ Music"),
        _ => None,
    }
}

fn atomic_stage_and_rename(dir: &Path, target_name: &str, bytes: &[u8]) -> Result<(), String> {
    let target = dir.join(target_name);
    ensure_regular(&target)?;
    static TMP_ID: AtomicU64 = AtomicU64::new(0);
    let (mut file, tmp_path) = loop {
        let seq = TMP_ID.fetch_add(1, Ordering::Relaxed);
        let candidate = dir.join(format!(".cover.{}.{seq}.tmp", std::process::id()));
        match fs::File::create_new(&candidate) {
            Ok(f) => break (f, candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Failed to stage cover cache file: {e}")),
        }
    };
    if let Err(err) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to write cover cache file: {err}"));
    }
    drop(file);
    if let Err(err) = fs::rename(&tmp_path, &target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to commit cover cache file: {err}"));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlobReadError {
    MissingOrCorrupt,
    TransientIo,
}

// A metadata length check alone cannot bound a file that is growing while read.
fn read_bounded(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let file = fs::File::open(path)?;
    if file.metadata()?.len() > limit as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Cover cache file exceeds size limit",
        ));
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Cover cache file exceeds size limit",
        ));
    }
    Ok(bytes)
}

fn load_index_locked(dir: &Path) -> Result<BTreeMap<String, CoverIndexEntry>, String> {
    let path = dir.join(COVER_INDEX_FILE);
    ensure_regular(&path)?;
    match read_bounded(&path, MAX_COVER_INDEX_BYTES) {
        Ok(bytes) => match serde_json::from_slice::<BTreeMap<String, CoverIndexEntry>>(
            bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes),
        ) {
            Ok(map) => Ok(map),
            Err(parse_err) => {
                // Quarantine corrupt index instead of silently wiping user mappings & orphaning blobs.
                let stamp = chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default();
                let dest = dir.join(format!("{COVER_INDEX_FILE}.corrupt-{stamp}"));
                match fs::symlink_metadata(&dest) {
                    Ok(_) => return Err(format!(
                        "Cover cache index is corrupt ({parse_err}) and quarantine path already exists"
                    )),
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                    Err(err) => return Err(format!("Failed to inspect quarantine path: {err}")),
                }
                fs::rename(&path, &dest).map_err(|e| {
                    format!("Cover cache index is corrupt ({parse_err}) and could not be quarantined: {e}")
                })?;
                eprintln!(
                    "Quarantined corrupt cover cache index to {} ({parse_err})",
                    dest.display()
                );
                Ok(BTreeMap::new())
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(format!("Failed to read cover cache index: {e}")),
    }
}

fn save_index_locked(dir: &Path, index: &BTreeMap<String, CoverIndexEntry>) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(index).map_err(|e| e.to_string())?;
    if json.len() > MAX_COVER_INDEX_BYTES {
        return Err("Cover cache index exceeds size limit".into());
    }
    atomic_stage_and_rename(dir, COVER_INDEX_FILE, &json)
}

fn blob_matches_content_hash(blob_name: &str, bytes: &[u8]) -> bool {
    let Some(rest) = blob_name.strip_prefix("img_") else {
        return false;
    };
    let Some((expected_hash, _)) = rest.split_once('.') else {
        return false;
    };
    expected_hash.len() == 32 && hex::encode(&sha256(bytes)[..16]) == expected_hash
}

fn read_blob_locked(dir: &Path, entry: &CoverIndexEntry) -> Result<CachedCoverData, BlobReadError> {
    if !is_valid_blob_filename(&entry.blob) {
        return Err(BlobReadError::MissingOrCorrupt);
    }
    let path = dir.join(&entry.blob);
    let meta = match fs::symlink_metadata(&path) {
        Ok(md) => md,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(BlobReadError::MissingOrCorrupt);
        }
        Err(_) => return Err(BlobReadError::TransientIo),
    };
    if super::transaction::linked(&path, &meta) {
        return Err(BlobReadError::MissingOrCorrupt);
    }
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_COVER_BYTES as u64 {
        let _ = fs::remove_file(&path);
        return Err(BlobReadError::MissingOrCorrupt);
    }
    let bytes = match read_bounded(&path, MAX_COVER_BYTES) {
        Ok(b) => b,
        Err(e) if matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::InvalidData) => {
            return Err(BlobReadError::MissingOrCorrupt);
        }
        Err(_) => return Err(BlobReadError::TransientIo),
    };
    if !blob_matches_content_hash(&entry.blob, &bytes) {
        let _ = fs::remove_file(&path);
        return Err(BlobReadError::MissingOrCorrupt);
    }
    let Some(info) = inspect_image_bytes(&bytes) else {
        let _ = fs::remove_file(&path);
        return Err(BlobReadError::MissingOrCorrupt);
    };
    Ok(CachedCoverData {
        data_url: encode_cover_data_url(info.format, &bytes),
        source_label: entry.source_label.clone(),
        width: info.width,
        height: info.height,
        cached: true,
        manual: entry.manual,
        source_url: entry.source_url.clone(),
    })
}

fn gc_blob_if_unreferenced_locked(
    dir: &Path,
    index: &BTreeMap<String, CoverIndexEntry>,
    blob_name: &str,
) {
    if !is_valid_blob_filename(blob_name) {
        return;
    }
    if index.values().any(|e| e.blob == blob_name) {
        return;
    }
    let path = dir.join(blob_name);
    if ensure_regular(&path).is_ok() {
        let _ = fs::remove_file(&path);
    }
}

pub fn read_cached_covers(data_root: &Path, ids: &[&str]) -> Result<Option<CachedCoverData>, String> {
    let dir = covers_cache_dir(data_root);
    let _guard = COVER_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for path in [data_root.to_path_buf(), data_root.join("cache"), dir.clone()] {
        match fs::symlink_metadata(&path) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Ok(md) if md.is_dir() && !super::transaction::linked(&path, &md) => {},
            _ => return Err("Unsafe or unavailable cover cache directory".into()),
        }
    }
    let mut index = load_index_locked(&dir)?;
    for id in ids.iter().copied().filter(|id| is_valid_cache_id(id)) {
        if let Some(entry) = index.get(id).cloned() {
            match read_blob_locked(&dir, &entry) {
                Ok(data) => return Ok(Some(data)),
                Err(BlobReadError::TransientIo) => return Err("Cover cache temporarily unavailable".into()),
                Err(BlobReadError::MissingOrCorrupt) => {
                    index.remove(id);
                    save_index_locked(&dir, &index)?;
                }
            }
        }
    }
    Ok(None)
}

pub fn read_cached_cover(data_root: &Path, id: &str) -> Option<CachedCoverData> {
    read_cached_covers(data_root, &[id]).ok().flatten()
}

pub fn read_track_cover(root: &Path, manual_id: &str, auto_id: &str) -> Option<CachedCoverData> {
    read_cached_covers(root, &[manual_id, auto_id]).ok().flatten()
}

pub fn write_cached_cover(
    data_root: &Path,
    id: &str,
    source_tag: &str,
    bytes: &[u8],
    manual: bool,
) -> Result<CachedCoverData, String> {
    write_cached_cover_with_options(data_root, id, source_tag, bytes, manual, None, &[])
}

pub fn write_cached_cover_with_options(
    data_root: &Path,
    id: &str,
    source_tag: &str,
    bytes: &[u8],
    manual: bool,
    source_url: Option<&str>,
    protect_manual_ids: &[&str],
) -> Result<CachedCoverData, String> {
    if !is_valid_cache_id(id) {
        return Err("Invalid cover cache ID".into());
    }
    let source_label = source_label_for_tag(source_tag).ok_or("Invalid cover source tag")?;
    let info = inspect_image_bytes(bytes).ok_or("Invalid or unsupported cover image")?;
    let content_hash = hex::encode(&sha256(bytes)[..16]);
    let blob_name = format!("img_{content_hash}.{}", info.format.ext());
    let clean_source_url = source_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    {
        let _guard = COVER_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = ensure_safe_cover_cache_dir(data_root)?;
        let mut index = load_index_locked(&dir)?;

        // Never allow an automatic fetch to overwrite a user's manually selected cover
        // (checks both the target key and any separate manual binding keys).
        if !manual {
            for check_id in std::iter::once(id).chain(protect_manual_ids.iter().copied()) {
                if let Some(existing) = index.get(check_id).filter(|e| e.manual).cloned() {
                    match read_blob_locked(&dir, &existing) {
                        Ok(data) => return Ok(data),
                        Err(BlobReadError::TransientIo) => return Err("Manual cover temporarily unavailable".into()),
                        Err(BlobReadError::MissingOrCorrupt) => {}
                    }
                }
            }
        }

        // Content-addressed blob write: verify exact bytes/hash on disk before reusing so
        // corrupted blobs with identical file length self-heal on re-download.
        let blob_path = dir.join(&blob_name);
        let already_valid = ensure_regular(&blob_path).is_ok()
            && fs::symlink_metadata(&blob_path)
                .is_ok_and(|md| md.is_file() && md.len() == bytes.len() as u64)
            && read_bounded(&blob_path, MAX_COVER_BYTES).ok().as_deref() == Some(bytes);
        let already_referenced = index.values().any(|e| e.blob == blob_name);
        if !already_valid {
            atomic_stage_and_rename(&dir, &blob_name, bytes)?;
        }

        let prev_entry = index.get(id).cloned();
        let prev_blob = prev_entry.as_ref().map(|e| e.blob.clone());
        index.insert(
            id.to_string(),
            CoverIndexEntry {
                blob: blob_name.clone(),
                source_label: source_label.to_string(),
                width: info.width,
                height: info.height,
                manual,
                source_url: clean_source_url.clone(),
            },
        );
        if let Err(err) = save_index_locked(&dir, &index) {
            if !already_valid && !already_referenced {
                let _ = fs::remove_file(&blob_path);
            }
            return Err(err);
        }

        if let Some(old_blob) = prev_blob.filter(|old| old != &blob_name) {
            gc_blob_if_unreferenced_locked(&dir, &index, &old_blob);
        }
    }

    Ok(CachedCoverData {
        data_url: encode_cover_data_url(info.format, bytes),
        source_label: source_label.to_string(),
        width: info.width,
        height: info.height,
        cached: true,
        manual,
        source_url: clean_source_url,
    })
}

pub fn remove_cached_cover(data_root: &Path, id: &str) -> Result<bool, String> {
    remove_cached_covers(data_root, &[id])
}

pub fn remove_cached_covers(data_root: &Path, ids: &[&str]) -> Result<bool, String> {
    let dir = covers_cache_dir(data_root);
    let _guard = COVER_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !cache_directory_present(data_root)? {
        return Ok(false);
    }
    let mut index = load_index_locked(&dir)?;
    let removed = ids.iter().filter(|id| is_valid_cache_id(id))
        .filter_map(|id| index.remove(*id)).collect::<Vec<_>>();
    if removed.is_empty() { return Ok(false); }
    save_index_locked(&dir, &index)?;
    for entry in removed {
        gc_blob_if_unreferenced_locked(&dir, &index, &entry.blob);
    }
    Ok(true)
}

fn is_cache_image_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".jpg") || lower.ends_with(".png") || lower.ends_with(".webp")
}

pub fn get_cover_cache_stats(data_root: &Path) -> CoverCacheStats {
    let dir = covers_cache_dir(data_root);
    let _guard = COVER_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !safe_cover_cache_hierarchy(data_root) {
        return CoverCacheStats::default();
    }
    let Ok(entries) = fs::read_dir(&dir) else {
        return CoverCacheStats::default();
    };
    let mut stats = CoverCacheStats::default();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || !is_cache_image_filename(&name) {
            continue;
        }
        if ensure_regular(&path).is_err() {
            continue;
        }
        if let Ok(md) = fs::symlink_metadata(&path) {
            if md.is_file() {
                stats.file_count += 1;
                stats.total_bytes = stats.total_bytes.saturating_add(md.len());
            }
        }
    }
    stats
}

pub fn clear_cover_cache(data_root: &Path) -> Result<CoverCacheClearResult, String> {
    let dir = covers_cache_dir(data_root);
    let _guard = COVER_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !cache_directory_present(data_root)? {
        return Ok(CoverCacheClearResult::default());
    }
    let entries = fs::read_dir(&dir).map_err(|e| format!("Failed to read cover cache dir: {e}"))?;
    let mut res = CoverCacheClearResult::default();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let is_img = is_cache_image_filename(&name);
        let is_housekeeping = name == COVER_INDEX_FILE || name.ends_with(".tmp");
        if !is_img && !is_housekeeping {
            continue;
        }
        if ensure_regular(&path).is_err() {
            continue;
        }
        let Ok(md) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !md.is_file() {
            continue;
        }
        let len = md.len();
        if fs::remove_file(&path).is_ok() && is_img && !name.starts_with('.') {
            res.removed_files += 1;
            res.freed_bytes = res.freed_bytes.saturating_add(len);
        }
    }
    Ok(res)
}

#[cfg(test)]
mod tests;
