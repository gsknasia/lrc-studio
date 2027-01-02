use super::{transaction, write_library_index, INDEX_FILE, LYRIC_FILE, META_FILE};
use crate::model::{LyricType, SongMeta};
use chrono::Utc;
use std::fs;
use std::path::{Path, PathBuf};

/// Check whether a folder name is already a pure 5+ digit sequential ID (`00001`, `00218`, `100000`).
pub fn is_pure_numeric_folder(folder_name: &str) -> bool {
    folder_name.len() >= 5
        && folder_name.chars().all(|c| c.is_ascii_digit())
        && folder_name.parse::<u32>().map(|n| n > 0).unwrap_or(false)
}

/// Parse a sequential number from either a pure numeric folder (`00001`) or an interim
/// prefixed folder (`001 - Artist - Title`).
pub fn parse_folder_number(folder_name: &str) -> Option<u32> {
    if folder_name.len() >= 3 && folder_name.chars().all(|c| c.is_ascii_digit()) {
        let num = folder_name.parse::<u32>().ok()?;
        return (num > 0).then_some(num);
    }
    let (num_part, _) = folder_name.split_once(" - ")?;
    if num_part.len() >= 3 && num_part.chars().all(|c| c.is_ascii_digit()) {
        let num = num_part.parse::<u32>().ok()?;
        return (num > 0).then_some(num);
    }
    None
}

/// Format a sequential song number as a 5-digit zero-padded folder ID (`00001`..`99999`, `100000`...).
pub fn format_numbered_folder(num: u32) -> String {
    format!("{:05}", num)
}

fn folder_order_timestamp(path: &Path) -> u64 {
    // Prefer earliest filesystem creation/modified time of lyric.lrc (or folder),
    // falling back to meta.json `updated_at`, so existing songs are numbered oldest -> newest.
    let lyric = path.join(LYRIC_FILE);
    if let Ok(md) = fs::metadata(&lyric).or_else(|_| fs::metadata(path)) {
        if let Ok(created) = md.created() {
            if let Ok(dur) = created.duration_since(std::time::UNIX_EPOCH) {
                return dur.as_secs();
            }
        }
        if let Ok(modified) = md.modified() {
            if let Ok(dur) = modified.duration_since(std::time::UNIX_EPOCH) {
                return dur.as_secs();
            }
        }
    }
    if let Ok(Some(text)) = super::read_optional(&path.join(META_FILE)) {
        if let Ok(meta) = serde_json::from_str::<SongMeta>(text.trim_start_matches('\u{feff}')) {
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&meta.updated_at) {
                return dt.timestamp().max(0) as u64;
            }
        }
    }
    0
}

fn parse_legacy_artist_title(name: &str) -> (String, String) {
    let trimmed = name
        .split_once(" - ")
        .and_then(|(p, r)| {
            if p.len() >= 3 && p.chars().all(|c| c.is_ascii_digit()) {
                Some(r)
            } else {
                None
            }
        })
        .unwrap_or(name);
    if let Some((a, t)) = trimmed.split_once(" - ") {
        (a.trim().to_string(), t.trim().to_string())
    } else {
        (String::new(), trimmed.trim().to_string())
    }
}

/// Ensure every song folder inside `lyrics_dir` uses a pure 5-digit sequential folder ID (`00001`, `00002`, ...),
/// losslessly migrating any legacy `Artist - Title` or `001 - Artist - Title` folders from oldest to newest
/// and refreshing `data/lyrics/index.json`.
pub fn ensure_numbered_folders(lyrics_dir: &Path) {
    let allocation = transaction::ALLOCATOR.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(entries) = fs::read_dir(lyrics_dir) else {
        return;
    };

    let mut max_num: u32 = 0;
    let mut interim_numbered: Vec<(u32, String, PathBuf)> = Vec::new();
    let mut unnumbered: Vec<(u64, String, PathBuf)> = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        let _guard = transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
        if !transaction::safe_dir(&path) || super::ensure_regular(&path.join(LYRIC_FILE)).is_err()
            || super::ensure_regular(&path.join(META_FILE)).is_err()
            || !path.join(LYRIC_FILE).is_file() || transaction::has_pending(&path) {
            continue;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if is_pure_numeric_folder(&name) {
            if let Some(num) = parse_folder_number(&name) {
                if num > max_num {
                    max_num = num;
                }
            }
        } else if let Some(num) = parse_folder_number(&name) {
            if num > max_num {
                max_num = num;
            }
            interim_numbered.push((num, name, path));
        } else {
            let ts = folder_order_timestamp(&path);
            unnumbered.push((ts, name, path));
        }
    }

    let mut did_migrate = false;

    // 1. Migrate interim `001 - Artist - Title` folders -> `00001` preserving their exact number
    interim_numbered.sort_by_key(|(num, _, _)| *num);
    for (num, old_name, old_path) in interim_numbered {
        let mut target_num = num;
        let mut new_name = format_numbered_folder(target_num);
        let mut new_path = lyrics_dir.join(&new_name);
        while fs::symlink_metadata(&new_path).is_ok() && new_path != old_path {
            let Some(next) = max_num.checked_add(1) else {
                return;
            };
            max_num = next;
            target_num = max_num;
            new_name = format_numbered_folder(target_num);
            new_path = lyrics_dir.join(&new_name);
        }
        if rename_and_update_meta(&old_path, &new_path, &old_name, &new_name, target_num) {
            did_migrate = true;
        }
    }

    // 2. Migrate legacy `Artist - Title` folders oldest -> newest
    unnumbered.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let mut next_num = max_num;
    for (_, old_name, old_path) in unnumbered {
        let Some(next) = next_num.checked_add(1) else {
            return;
        };
        next_num = next;
        let mut new_name = format_numbered_folder(next_num);
        let mut new_path = lyrics_dir.join(&new_name);
        while fs::symlink_metadata(&new_path).is_ok() {
            let Some(next) = next_num.checked_add(1) else {
                return;
            };
            next_num = next;
            new_name = format_numbered_folder(next_num);
            new_path = lyrics_dir.join(&new_name);
        }
        if rename_and_update_meta(&old_path, &new_path, &old_name, &new_name, next_num) {
            did_migrate = true;
        }
    }

    drop(allocation);
    if did_migrate || !lyrics_dir.join(INDEX_FILE).exists() {
        write_library_index(lyrics_dir);
    }
}

fn rename_and_update_meta(
    old_path: &Path,
    new_path: &Path,
    old_name: &str,
    new_name: &str,
    song_num: u32,
) -> bool {
    let _guard = transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
    if !transaction::safe_dir(old_path) || transaction::has_pending(old_path) ||
        fs::symlink_metadata(new_path).is_ok() { return false; }
    let mut meta = match super::read_optional(&old_path.join(META_FILE)) {
        Ok(Some(text)) => {
            if serde_json::from_str::<SongMeta>(text.trim_start_matches('\u{feff}')).is_err() { return false; }
            let Ok(value) = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}')) else { return false };
            value
        }
        Ok(None) => {
            let Ok(Some(raw)) = super::read_optional(&old_path.join(LYRIC_FILE)) else { return false };
            let Ok(parsed) = crate::model::lrc::parse_lrc_checked(&raw) else { return false; };
            let (artist, title) = parse_legacy_artist_title(old_name);
            let song = SongMeta {
                title: parsed.title.filter(|s| !s.trim().is_empty()).unwrap_or(title),
                artist: parsed.artist.filter(|s| !s.trim().is_empty()).unwrap_or(artist),
                album: parsed.album.unwrap_or_default(),
                duration_ms: 0,
                source: parsed.by.unwrap_or_else(|| "local".to_string()),
                source_id: None,
                offset_ms: parsed.offset_ms.unwrap_or_default(),
                embedded_offset_ms: parsed.offset_ms,
                lyric_type: parsed.lyric_type.unwrap_or(LyricType::Line),
                folder_name: new_name.to_string(),
                song_number: Some(song_num),
                updated_at: Utc::now().to_rfc3339(),
                cover_url: None,
                no_lyrics: false,
            };
            let Ok(value) = serde_json::to_value(song) else { return false };
            value
        }
        Err(_) => return false,
    };
    meta["folder_name"] = new_name.into();
    meta["song_number"] = song_num.into();
    let Ok(json) = serde_json::to_vec_pretty(&meta) else { return false };
    if fs::rename(old_path, new_path).is_err() { return false; }
    if let Err(e) = transaction::commit(&[(new_path.join(META_FILE), &json)]) {
        eprintln!("Migration metadata write failed: {e}");
        if let Err(err) = fs::rename(new_path, old_path) {
            eprintln!("Migration rollback failed: {err}");
        }
        return false;
    }
    true
}

pub(super) fn ensure_numbered_folders_once(lyrics_dir: &Path) {
    static DONE: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    let mut roots = DONE.lock().unwrap_or_else(|e| e.into_inner());
    if lyrics_dir.is_dir() && !roots.iter().any(|root| root == lyrics_dir) {
        {
            if let Ok(entries) = fs::read_dir(lyrics_dir) {
                for entry in entries
                    .flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                {
                    let _guard = transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
                    transaction::clean_abandoned_stages(&entry.path());
                    if let Err(e) = transaction::recover(&entry.path()) {
                        eprintln!("Recovery failed: {e}");
                        continue;
                    }
                }
            }
        }
        ensure_numbered_folders(lyrics_dir);
        roots.push(lyrics_dir.to_owned());
    }
}
