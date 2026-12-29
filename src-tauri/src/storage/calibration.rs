use super::song::load_song_locked;
use super::{read_optional, transaction, LYRIC_FILE, META_FILE};
use crate::model::SongMeta;
use chrono::Utc;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

#[derive(Default, serde::Serialize)]
pub struct OffsetReset {
    pub changed: BTreeMap<String, Option<i64>>,
    pub skipped: Vec<String>,
}

pub fn reset_library_offsets(root: &Path) -> Result<OffsetReset, String> {
    let mut result = OffsetReset::default();
    let entries = fs::read_dir(root).map_err(|e| e.to_string())?;
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                result.skipped.push(err.to_string());
                continue;
            }
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let dir = entry.path();
        match entry.file_type() {
            Ok(kind) if !kind.is_dir() => continue,
            Err(err) => {
                result.skipped.push(format!("{name}: {err}"));
                continue;
            }
            _ => {}
        }
        match reset_calibration(&dir) {
            Ok(Some(offset)) => {
                result.changed.insert(name, offset);
            }
            Ok(None) => {}
            Err(err) => result.skipped.push(format!("{name}: {err}")),
        }
    }
    Ok(result)
}

fn reset_calibration(dir: &Path) -> Result<Option<Option<i64>>, String> {
    let _guard = transaction::WRITER
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    transaction::recover(dir).map_err(|e| e.to_string())?;
    let path = dir.join(META_FILE);
    let Some(raw) = read_optional(&path)? else {
        return Ok(None);
    };
    let lyric = dir.join(LYRIC_FILE);
    if !lyric.try_exists().map_err(|e| e.to_string())? {
        return Ok(None);
    }
    let meta: SongMeta = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    super::ensure_regular(&lyric)?;
    let text = fs::read_to_string(lyric).map_err(|e| e.to_string())?;
    let tag = crate::model::lrc::extract_lrc_offset_ms(&text);
    let base = tag.unwrap_or_default();
    if meta.offset_ms == base && meta.embedded_offset_ms == tag {
        return Ok(None);
    }
    // Keep unknown metadata fields written by other versions.
    let mut json: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    json["offset_ms"] = base.into();
    json["embedded_offset_ms"] = tag.into();
    json["updated_at"] = Utc::now().to_rfc3339().into();
    let bytes = serde_json::to_vec_pretty(&json).map_err(|e| e.to_string())?;
    transaction::commit(&[(path, &bytes)]).map_err(|e| e.to_string())?;
    Ok(Some(tag))
}

pub fn update_song_offset(folder: &Path, offset_ms: i64) -> Result<(), String> {
    let meta_path = folder.join(META_FILE);
    let _guard = transaction::WRITER
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    transaction::recover(folder).map_err(|e| e.to_string())?;
    super::ensure_regular(&meta_path)?;
    let mut meta: SongMeta = match fs::read_to_string(&meta_path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("meta.json: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => load_song_locked(folder)?.meta,
        Err(e) => return Err(e.to_string()),
    };
    let original = read_optional(&folder.join(LYRIC_FILE))?;
    if let Some(text) = original {
        meta.embedded_offset_ms = crate::model::lrc::extract_lrc_offset_ms(&text);
    }
    meta.offset_ms = offset_ms;
    meta.updated_at = Utc::now().to_rfc3339();
    let json = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;
    transaction::commit(&[(meta_path, &json)]).map_err(|e| e.to_string())
}
