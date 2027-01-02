use super::migration::ensure_numbered_folders_once;
use super::{
    atomic_write, is_pure_numeric_folder, parse_folder_number, read_optional, transaction,
    INDEX_FILE, LYRIC_FILE, META_FILE, ROMA_FILE, RUBY_FILE, TRANS_FILE,
};
use crate::model::lrc::parse_companion_lrc_checked;
use crate::model::{LyricType, SongMeta};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct LibraryIndexEntry {
    pub id: String,
    pub song_number: u32,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source: String,
    pub lyric_type: LyricType,
    pub has_trans: bool,
    pub has_ruby: bool,
    pub has_roma: bool,
    #[serde(default)]
    pub no_lyrics: bool,
    pub updated_at: String,
}

/// Sanitize song artist & title into a safe Windows folder name.
pub fn sanitize_folder_name(artist: &str, title: &str) -> String {
    let raw = if artist.trim().is_empty() {
        title.trim().to_string()
    } else {
        format!("{} - {}", artist.trim(), title.trim())
    };
    let mut clean: String = raw
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            _ => c,
        })
        .collect();
    clean = clean.trim().trim_end_matches(['.', ' ']).to_string();
    if clean.is_empty() {
        clean = "Unknown Song".to_string();
    }
    // Truncate safely on char boundaries
    if clean.chars().count() > 100 {
        clean = clean.chars().take(100).collect();
    }
    clean = clean.trim_end_matches(['.', ' ']).to_string();
    if clean.is_empty() {
        clean = "Unknown Song".to_string();
    }
    let stem = clean.split('.').next().unwrap_or_default().trim_end_matches(' ').to_ascii_uppercase();
    if matches!(stem.as_str(), "CON"|"PRN"|"AUX"|"NUL"|"COM1"|"COM2"|"COM3"|"COM4"|"COM5"|"COM6"|"COM7"|"COM8"|"COM9"|"LPT1"|"LPT2"|"LPT3"|"LPT4"|"LPT5"|"LPT6"|"LPT7"|"LPT8"|"LPT9") {
        clean.insert(0, '_');
    }
    clean
}

/// Must be called under WRITER. Keep the normal lookup inexpensive, but use
/// the same backup validation and legacy fallback as a direct song load.
fn read_lookup_meta(path: &Path) -> Option<SongMeta> {
    let meta = match read_optional(&path.join(META_FILE)) {
        Ok(Some(raw)) => serde_json::from_str::<SongMeta>(super::strip_bom(&raw)).ok(),
        _ => None,
    };
    meta.or_else(|| super::load_song_locked(path).ok().map(|song| song.meta))
}

/// Write `data/lyrics/index.json` mapping every 5-digit folder ID (`00001`, `00002`, ...) to its
/// song metadata and companion-file availability so AI tools and fast lookups can read one file.
pub fn write_library_index(lyrics_dir: &Path) {
    static INDEX: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _index = INDEX.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(entries) = fs::read_dir(lyrics_dir) else {
        return;
    };
    let mut index: BTreeMap<String, LibraryIndexEntry> = BTreeMap::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let _read = transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
        if !readable_folder(&path) || transaction::has_pending(&path) {
            continue;
        }
        let folder_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let num = parse_folder_number(&folder_name).unwrap_or(0);
        let meta = read_lookup_meta(&path);
        let (title, artist, album, source, lyric_type, no_lyrics, updated_at) = match meta {
            Some(m) => (
                m.title,
                m.artist,
                m.album,
                m.source,
                m.lyric_type,
                m.no_lyrics,
                m.updated_at,
            ),
            None => (
                folder_name.clone(),
                String::new(),
                String::new(),
                "local".to_string(),
                LyricType::Line,
                false,
                String::new(),
            ),
        };
        let has_trans = read_optional(&path.join(TRANS_FILE)).ok().flatten()
            .and_then(|s| parse_companion_lrc_checked(&s).ok())
            .is_some_and(|pairs| !pairs.is_empty());
        let has_ruby = path.join(RUBY_FILE).exists();
        let has_roma = path.join(ROMA_FILE).exists();
        index.insert(
            folder_name.clone(),
            LibraryIndexEntry {
                id: folder_name,
                song_number: num,
                title,
                artist,
                album,
                source,
                lyric_type,
                has_trans,
                has_ruby,
                has_roma,
                no_lyrics,
                updated_at,
            },
        );
    }
    if let Ok(json) = serde_json::to_string_pretty(&index) {
        let _ = atomic_write(lyrics_dir.join(INDEX_FILE), json);
    }
}

pub(super) fn next_song_number(lyrics_dir: &Path) -> Result<u32, String> {
    let mut max_num = 0u32;
    for entry in fs::read_dir(lyrics_dir).map_err(|e| e.to_string())? {
        let name = entry.map_err(|e| e.to_string())?.file_name();
        if let Some(num) = name.to_str().and_then(parse_folder_number) {
            max_num = max_num.max(num);
        }
    }
    max_num
        .checked_add(1)
        .ok_or_else(|| "Song folder numbering exhausted".to_string())
}

fn is_generic_source(source: &str) -> bool {
    let s = source.trim().to_ascii_lowercase();
    s.is_empty() || matches!(s.as_str(), "local" | "no-lyrics" | "local-import" | "local-qrc")
}

/// Compare two `SongMeta` entries to determine whether they refer to the SAME recording
/// (instead of different versions like Studio 180s vs Live 260s that share title & artist).
pub(super) fn same_recording_meta(saved: &SongMeta, target: &SongMeta) -> bool {
    use crate::matching::{scoring::album_match_status, versions_agree};

    if !saved.artist.trim().eq_ignore_ascii_case(target.artist.trim())
        || !saved.title.trim().eq_ignore_ascii_case(target.title.trim())
    {
        return false;
    }

    // A provider's track ID is authoritative regardless of lyric format.
    // Different IDs must NEVER authorize destructive replacement.
    let provider = |source: &str| source.trim().to_ascii_lowercase();
    let saved_source = provider(&saved.source);
    let target_source = provider(&target.source);
    fn family(source: &str) -> &str {
        match source {
        "qqmusic-qrc" | "qqmusic-lrc" => "qqmusic",
        "netease-yrc" | "netease-lrc" => "netease",
        other => other,
        }
    }
    if !is_generic_source(&saved.source)
        && family(&saved_source) == family(&target_source)
        && saved.source_id.as_deref().is_some_and(|s| !s.trim().is_empty())
        && target.source_id.as_deref().is_some_and(|s| !s.trim().is_empty())
    {
        return saved.source_id == target.source_id;
    }

    if !versions_agree(&target.title, &saved.title, target.duration_ms, saved.duration_ms) {
        return false;
    }
    let albums = album_match_status(&target.album, &saved.album, &target.title);
    if albums == Some(false) {
        return false;
    }
    // Different catalogs cannot prove identity by their IDs. Require both
    // album and tight duration agreement before reusing a provider recording.
    if !is_generic_source(&saved.source) && !is_generic_source(&target.source) {
        return albums == Some(true)
            && saved.duration_ms > 0 && target.duration_ms > 0
            && saved.duration_ms.abs_diff(target.duration_ms) <= 3_500;
    }
    if target.duration_ms > 0 && saved.duration_ms > 0 {
        let max_diff = if albums == Some(true) { 15_000 } else { 8_000 };
        if target.duration_ms.abs_diff(saved.duration_ms) > max_diff {
            return false;
        }
    }
    true
}

// Recheck on disk by recording identity (source/source_id + artist/title/album/duration/version)
// so distinct versions (e.g. Studio vs Live) receive separate numbered folders instead of
// overwriting each other.
pub(super) fn matching_recording_folder(
    root: &Path,
    target: &SongMeta,
) -> Result<Option<PathBuf>, String> {
    let mut found = None;
    for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            continue;
        }
        let dir = entry.path();
        let _read = transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
        if !transaction::safe_dir(&dir) { continue; }
        let recovery = transaction::recover(&dir);
        if !readable_folder(&dir) {
            continue;
        }
        let saved_meta = read_lookup_meta(&dir);
        let same = saved_meta
            .as_ref()
            .is_some_and(|saved| same_recording_meta(saved, target));
        if same {
            recovery.map_err(|e| e.to_string())?;
        }
        if same && found.replace(dir).is_some() {
            return Err("Multiple recordings share this title and artist".into());
        }
    }
    Ok(found)
}

pub fn find_local_song_folder(root: &Path, artist: &str, title: &str) -> Option<PathBuf> {
    find_local_recording(root, artist, title, "", 0)
        .ok()
        .flatten()
}

pub(crate) fn load_local_recording(
    root: &Path,
    artist: &str,
    title: &str,
    album: &str,
    ms: u64,
) -> Result<Option<crate::model::LoadedSong>, String> {
    let Some(folder) = find_local_recording(root, artist, title, album, ms)? else {
        return Ok(None);
    };
    let song = super::load_song_from_folder(&folder)?;
    Ok(crate::matching::gate::local_match(title, artist, album, ms, &song.meta).then_some(song))
}

/// Only the on-disk metadata can confirm an index hit. Never choose by directory order.
pub(crate) fn find_local_recording(
    root: &Path,
    artist: &str,
    title: &str,
    album: &str,
    ms: u64,
) -> Result<Option<PathBuf>, String> {
    use crate::matching::{gate::local_match, normalize::normalize_key};
    ensure_numbered_folders_once(root);
    if title.trim().is_empty() {
        return Ok(None);
    }
    let key = normalize_key(title);
    let matches_title = |name: &str| {
        name.trim().eq_ignore_ascii_case(title.trim())
            || (!key.is_empty() && normalize_key(name) == key)
    };
    let mut best = None;
    let mut rank = 0;
    let mut ambiguous = false;
    let mut conflict = false;
    let mut consider = |path: PathBuf| {
        let _read = transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
        if !readable_folder(&path) {
            return;
        }
        if transaction::recover(&path).is_err() {
            return;
        }
        let Some(meta) = read_lookup_meta(&path) else { return; };
        if !matches_title(&meta.title) {
            return;
        }
        let exact = meta.artist.trim().eq_ignore_ascii_case(artist.trim())
            && meta.title.trim().eq_ignore_ascii_case(title.trim());
        if !local_match(title, artist, album, ms, &meta) {
            conflict |= exact;
            return;
        }
        let album_bonus = match crate::matching::scoring::album_match_status(album, &meta.album, title) {
            Some(true) => 4,
            None => 2,
            Some(false) => 0,
        };
        let priority = (if exact { 2 } else { 1 }) + album_bonus;
        if priority > rank {
            best = Some(path);
            rank = priority;
            ambiguous = false
        } else if priority == rank {
            ambiguous = true
        }
    };
    let mut seen = std::collections::HashSet::new();
    if let Some(index) = read_optional(&root.join(INDEX_FILE)).ok().flatten()
        .and_then(|s| serde_json::from_str::<BTreeMap<String, LibraryIndexEntry>>(super::strip_bom(&s)).ok())
    {
        for (id, item) in index {
            if is_pure_numeric_folder(&id) {
                let path = root.join(id);
                if matches_title(&item.title) {
                    seen.insert(path.clone());
                    consider(path);
                }
            }
        }
    }
    // Include newly imported folders missing from an older index.
    for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) && !seen.contains(&entry.path()) {
            consider(entry.path());
        }
    }
    if ambiguous || (conflict && best.is_none()) {
        return Err("本地同名歌词存在版本冲突，请手动选择".into());
    }
    Ok(best)
}

/// List all locally saved songs in `lyrics_dir`, ordered from oldest to newest by sequential number.
pub fn list_local_songs(lyrics_dir: &Path) -> Vec<SongMeta> {
    ensure_numbered_folders_once(lyrics_dir);

    let mut list = Vec::new();
    let Ok(entries) = fs::read_dir(lyrics_dir) else {
        return list;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let _read = transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
        if !readable_folder(&path) || transaction::has_pending(&path) {
            continue;
        }
        let folder_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let parsed_num = parse_folder_number(&folder_name);
        if let Some(mut meta) = read_lookup_meta(&path) {
            meta.folder_name = folder_name;
            meta.song_number = parsed_num.or(meta.song_number);
            list.push(meta);
            continue;
        }
        list.push(SongMeta {
            title: folder_name.clone(),
            artist: String::new(),
            album: String::new(),
            duration_ms: 0,
            source: "local".to_string(),
            source_id: None,
            offset_ms: 0,
            embedded_offset_ms: None,
            lyric_type: LyricType::Line,
            folder_name,
            song_number: parsed_num,
            updated_at: String::new(),
            cover_url: None,
            no_lyrics: false,
        });
    }
    list.sort_by(|a, b| {
        a.song_number
            .unwrap_or(u32::MAX)
            .cmp(&b.song_number.unwrap_or(u32::MAX))
            .then_with(|| a.updated_at.cmp(&b.updated_at))
            .then_with(|| a.folder_name.cmp(&b.folder_name))
    });
    list
}

fn readable_folder(path: &Path) -> bool {
    transaction::safe_dir(path)
        && super::ensure_regular(&path.join(META_FILE)).is_ok()
        && super::ensure_regular(&path.join(LYRIC_FILE)).is_ok()
        && path.join(LYRIC_FILE).is_file()
}
