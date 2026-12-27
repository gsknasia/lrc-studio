mod transaction;
pub use transaction::atomic_write;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};


use chrono::Utc;

use crate::model::lrc::{
    apply_ruby_lrc_strict, merge_companion_lines, parse_companion_lrc, parse_lrc,
    serialize_companion_lrc, serialize_elrc, serialize_ruby_lrc,
};
use crate::model::{
    AppSettings, LoadedSong, LyricLine, LyricType, OverlaySettings, PlayerGlobalOffsets,
    RawFilesPresent, RubyValidationStatus, SongMeta,
};

pub const LYRIC_FILE: &str = "lyric.lrc";
pub const TRANS_FILE: &str = "trans.lrc";
pub const RUBY_FILE: &str = "ruby.lrc";
pub const ROMA_FILE: &str = "roma.lrc";
pub const META_FILE: &str = "meta.json";
pub const INDEX_FILE: &str = "index.json";
pub const CUSTOM_READINGS_FILE: &str = "custom_readings.toml";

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

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
pub struct CustomReadingsFile {
    #[serde(default)]
    pub readings: BTreeMap<String, String>,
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
    clean
}

fn normalize_match_key(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '_' | '—' | '–' | '/' | '\\' | '(' | ')' | '（' | '）'))
        .collect()
}

fn dir_is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".lrcstudio_write_probe_{}.tmp", std::process::id()));
    match fs::File::create(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

pub fn default_data_root() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            // In dev mode under `src-tauri/target/debug`, place `data/` in project root
            let dir_str = dir.to_string_lossy().to_lowercase();
            if dir_str.contains("target\\debug") || dir_str.contains("target/debug") {
                if let Some(proj) = dir
                    .parent()
                    .and_then(|p| p.parent())
                    .and_then(|p| p.parent())
                {
                    return proj.join("data");
                }
            }
            // Installed under Program Files (All Users / read-only) -> store data in %LOCALAPPDATA%\LrcStudio\data
            let in_program_files =
                dir_str.contains("\\program files\\") || dir_str.contains("\\program files (x86)\\");
            if !in_program_files && dir_is_writable(dir) {
                return dir.join("data");
            }
            if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
                if !local_app_data.trim().is_empty() {
                    return PathBuf::from(local_app_data).join("LrcStudio").join("data");
                }
            }
            return dir.join("data");
        }
    }
    PathBuf::from("data")
}

pub fn load_settings(data_root: &Path) -> AppSettings {
    let settings_path = data_root.join("settings.json");
    if let Ok(text) = fs::read_to_string(&settings_path) {
        if let Ok(parsed) = serde_json::from_str::<AppSettings>(&text) {
            return parsed;
        }
    }
    let lyrics_dir = data_root.join("lyrics");
    let _ = fs::create_dir_all(&lyrics_dir);
    AppSettings {
        lyrics_dir: lyrics_dir.to_string_lossy().to_string(),
        preferred_player: "auto".to_string(),
        preferred_lyric_source: "netease".to_string(),
        language: "auto".to_string(),
        global_offset_ms: 0,
        player_offsets: PlayerGlobalOffsets::default(),
        auto_generate_ruby: true,
        auto_generate_romaji: true,
        toggle_lock_shortcut: "Ctrl+Shift+L".to_string(),
        ui_scale: 1.0,
        ui_font_family: "'Microsoft YaHei UI', 'Segoe UI', 'Yu Gothic UI', sans-serif".to_string(),
        global_shortcut_enabled: false,
        auto_start: false,
        start_minimized_to_tray: false,
        close_action: "tray".to_string(),
        animation_fps_limit: 120,
        overlay: OverlaySettings::default(),
    }
}

pub fn save_settings(data_root: &Path, settings: &AppSettings) -> Result<(), String> {
    fs::create_dir_all(data_root).map_err(|e| format!("创建配置目录失败: {e}"))?;
    let settings_path = data_root.join("settings.json");
    let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::create_dir_all(&settings.lyrics_dir).map_err(|e| e.to_string())?;
    atomic_write(&settings_path, json).map_err(|e| format!("写入 settings.json 失败: {e}"))?;
    Ok(())
}

pub fn load_custom_readings(lyrics_dir: &Path) -> BTreeMap<String, String> {
    let path = lyrics_dir.join(CUSTOM_READINGS_FILE);
    if !path.exists() {
        let mut defaults = BTreeMap::new();
        defaults.insert("明日".to_string(), "あした".to_string());
        defaults.insert("今日".to_string(), "きょう".to_string());
        defaults.insert("昨日".to_string(), "きのう".to_string());
        defaults.insert("大人".to_string(), "おとな".to_string());
        defaults.insert("一人".to_string(), "ひとり".to_string());
        defaults.insert("二人".to_string(), "ふたり".to_string());
        let header = "# LrcStudio 全局日语自定义读音词典（优先级高于自动分词）\n\
                      # 适合配置 J-Pop / 二次元歌曲常见的特殊读法（当て字），如：\n\
                      # \"宇宙\" = \"そら\"\n\
                      # \"運命\" = \"さだめ\"\n\
                      # \"本気\" = \"マジ\"\n\n";
        let file = CustomReadingsFile {
            readings: defaults.clone(),
        };
        if let Ok(body) = toml::to_string_pretty(&file) {
            let _ = fs::create_dir_all(lyrics_dir);
            let _ = atomic_write(&path, format!("{}{}", header, body));
        }
        return defaults;
    }

    if let Ok(content) = fs::read_to_string(&path) {
        if let Ok(parsed) = toml::from_str::<CustomReadingsFile>(&content) {
            return parsed.readings;
        }
    }
    BTreeMap::new()
}

pub fn upsert_custom_reading(lyrics_dir: &Path, surface: &str, reading: &str) -> Result<(), String> {
    let source = lyrics_dir.join(CUSTOM_READINGS_FILE);
    let mut map = match fs::read_to_string(&source) {
        Ok(text) => toml::from_str::<CustomReadingsFile>(&text).map_err(|e| e.to_string())?.readings,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => load_custom_readings(lyrics_dir),
        Err(e) => return Err(e.to_string()),
    };
    map.insert(surface.to_string(), reading.to_string());
    let path = lyrics_dir.join(CUSTOM_READINGS_FILE);
    let header = "# LrcStudio 全局日语自定义读音词典（优先级高于自动分词）\n\n";
    let body = toml::to_string_pretty(&CustomReadingsFile { readings: map })
        .map_err(|e| e.to_string())?;
    fs::create_dir_all(lyrics_dir).map_err(|e| e.to_string())?;
    atomic_write(path, format!("{}{}", header, body)).map_err(|e| e.to_string())
}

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
    if let Ok(text) = fs::read_to_string(path.join(META_FILE)) {
        if let Ok(meta) = serde_json::from_str::<SongMeta>(&text) {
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
    let Ok(entries) = fs::read_dir(lyrics_dir) else {
        return;
    };

    let mut max_num: u32 = 0;
    let mut interim_numbered: Vec<(u32, String, PathBuf)> = Vec::new();
    let mut unnumbered: Vec<(u64, String, PathBuf)> = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() || !path.join(LYRIC_FILE).exists() || transaction::has_pending(&path) {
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
        while new_path.exists() && new_path != old_path {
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
        while new_path.exists() {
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
    if fs::rename(old_path, new_path).is_err() {
        return false;
    }
    let meta_path = new_path.join(META_FILE);
    let mut meta = fs::read_to_string(&meta_path)
        .ok()
        .and_then(|t| serde_json::from_str::<SongMeta>(&t).ok())
        .unwrap_or_else(|| {
            let (artist, title) = parse_legacy_artist_title(old_name);
            SongMeta {
                title,
                artist,
                album: String::new(),
                duration_ms: 0,
                source: "local".to_string(),
                source_id: None,
                offset_ms: 0,
                lyric_type: LyricType::Line,
                folder_name: new_name.to_string(),
                song_number: Some(song_num),
                updated_at: Utc::now().to_rfc3339(),
                cover_url: None,
                no_lyrics: false,
            }
        });
    meta.folder_name = new_name.to_string();
    meta.song_number = Some(song_num);
    if let Ok(json) = serde_json::to_string_pretty(&meta) {
        let _ = atomic_write(&meta_path, json);
    }
    true
}

/// Write `data/lyrics/index.json` mapping every 5-digit folder ID (`00001`, `00002`, ...) to its
/// song metadata and companion-file availability so AI tools and fast lookups can read one file.
pub fn write_library_index(lyrics_dir: &Path) {
    let Ok(entries) = fs::read_dir(lyrics_dir) else {
        return;
    };
    let mut index: BTreeMap<String, LibraryIndexEntry> = BTreeMap::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() || !path.join(LYRIC_FILE).exists() {
            continue;
        }
        let folder_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let num = parse_folder_number(&folder_name).unwrap_or(0);
        let meta = fs::read_to_string(path.join(META_FILE))
            .ok()
            .and_then(|t| serde_json::from_str::<SongMeta>(&t).ok());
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
        let has_trans = fs::read_to_string(path.join(TRANS_FILE))
            .map(|s| !parse_companion_lrc(&s).is_empty())
            .unwrap_or(false);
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

fn next_song_number(lyrics_dir: &Path) -> Result<u32, String> {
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

// Recheck on disk. A fuzzy playback match or stale index must never authorize replacement.
fn exact_folder(root: &Path, artist: &str, title: &str) -> Result<Option<PathBuf>, String> {
    let mut found = None;
    let matches = |a: &str, t: &str| a.trim() == artist.trim() && t.trim() == title.trim();
    for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            continue;
        }
        let dir = entry.path();
        let recovery = transaction::recover(&dir);
        if !dir.join(LYRIC_FILE).is_file() {
            continue;
        }
        let same = match read_optional(&dir.join(META_FILE)) {
            Ok(Some(raw)) => {
                serde_json::from_str::<SongMeta>(&raw).is_ok_and(|v| matches(&v.artist, &v.title))
            }
            Ok(None) => fs::read_to_string(dir.join(LYRIC_FILE)).is_ok_and(|raw| {
                let v = parse_lrc(&raw);
                matches(
                    v.artist.as_deref().unwrap_or_default(),
                    v.title
                        .as_deref()
                        .unwrap_or(&entry.file_name().to_string_lossy()),
                )
            }),
            Err(_) => false,
        };
        if same {
            recovery.map_err(|e| e.to_string())?;
        }
        if same && found.replace(dir).is_some() {
            return Err("Multiple songs share this title and artist".into());
        }
    }
    Ok(found)
}

/// Find an existing song folder inside `lyrics_dir` matching `(artist, title)`.
/// Checks `index.json` first (O(1) single-file read), then falls back to scanning folders.
pub fn find_local_song_folder(lyrics_dir: &Path, artist: &str, title: &str) -> Option<PathBuf> {
    ensure_numbered_folders_once(lyrics_dir);
    let target_title = normalize_match_key(title);
    let target_artist = normalize_match_key(artist);
    if target_title.is_empty() {
        return None;
    }

    // Fast path: consult `index.json`
    if let Ok(idx_text) = fs::read_to_string(lyrics_dir.join(INDEX_FILE)) {
        if let Ok(index) = serde_json::from_str::<BTreeMap<String, LibraryIndexEntry>>(&idx_text) {
            for (id, entry) in &index {
                if is_pure_numeric_folder(id)
                    && entry.artist.trim() == artist.trim()
                    && entry.title.trim() == title.trim()
                    && lyrics_dir.join(id).join(LYRIC_FILE).is_file()
                {
                    return Some(lyrics_dir.join(id));
                }
            }
            for (folder_id, entry) in index {
                let mt = normalize_match_key(&entry.title);
                let ma = normalize_match_key(&entry.artist);
                if mt == target_title
                    && (target_artist.is_empty()
                        || ma == target_artist
                        || ma.contains(&target_artist)
                        || target_artist.contains(&ma))
                {
                    if !is_pure_numeric_folder(&folder_id) {
                        continue;
                    }
                    let candidate = lyrics_dir.join(&folder_id);
                    if candidate.join(LYRIC_FILE).exists() {
                        return Some(candidate);
                    }
                }
            }
        }
    }

    // Fallback: scan directory entries directly (also covers legacy unnumbered folders)
    let base_sanitized = sanitize_folder_name(artist, title);
    let direct = lyrics_dir.join(&base_sanitized);
    if direct.join(LYRIC_FILE).exists() {
        return Some(direct);
    }

    let entries = fs::read_dir(lyrics_dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() || !path.join(LYRIC_FILE).exists() {
            continue;
        }
        if let Ok(meta_text) = fs::read_to_string(path.join(META_FILE)) {
            if let Ok(meta) = serde_json::from_str::<SongMeta>(&meta_text) {
                let mt = normalize_match_key(&meta.title);
                let ma = normalize_match_key(&meta.artist);
                if mt == target_title
                    && (target_artist.is_empty()
                        || ma == target_artist
                        || ma.contains(&target_artist)
                        || target_artist.contains(&ma))
                {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn ensure_numbered_folders_once(lyrics_dir: &Path) {
    static DONE: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    let mut roots = DONE.lock().unwrap_or_else(|e| e.into_inner());
    if lyrics_dir.is_dir() && !roots.iter().any(|root| root == lyrics_dir) {
        {
            let _guard = transaction::WRITER
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Ok(entries) = fs::read_dir(lyrics_dir) {
                for entry in entries
                    .flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                {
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

/// List all locally saved songs in `lyrics_dir`, ordered from oldest to newest by sequential number.
pub fn list_local_songs(lyrics_dir: &Path) -> Vec<SongMeta> {
    ensure_numbered_folders_once(lyrics_dir);

    let mut list = Vec::new();
    let Ok(entries) = fs::read_dir(lyrics_dir) else {
        return list;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() || !path.join(LYRIC_FILE).exists() {
            continue;
        }
        let folder_name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let parsed_num = parse_folder_number(&folder_name);
        if let Ok(meta_text) = fs::read_to_string(path.join(META_FILE)) {
            if let Ok(mut meta) = serde_json::from_str::<SongMeta>(&meta_text) {
                meta.folder_name = folder_name;
                meta.song_number = parsed_num.or(meta.song_number);
                list.push(meta);
                continue;
            }
        }
        list.push(SongMeta {
            title: folder_name.clone(),
            artist: String::new(),
            album: String::new(),
            duration_ms: 0,
            source: "local".to_string(),
            source_id: None,
            offset_ms: 0,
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

pub fn save_checked(path: &Path, original: &str, content: &str) -> Result<(), String> {
    if content.len() > 4 * 1024 * 1024 || content.trim().is_empty() {
        return Err("Empty file or size exceeds 4 MiB".into());
    }
    let mut updated_offset: Option<i64> = None;
    if path.ends_with(LYRIC_FILE) {
        let parsed = parse_lrc(content);
        let orig_parsed = parse_lrc(original);
        if matches!(parsed.lyric_type, Some(LyricType::Plain))
            && matches!(
                orig_parsed.lyric_type,
                Some(LyricType::Line | LyricType::Verbatim)
            )
        {
            return Err("Cannot replace timed lyrics with untimed text".into());
        }
        if !parsed.lines.iter().any(|line| !line.text.trim().is_empty()) {
            return Err("No valid lyric lines".into());
        }
        if parsed.offset_ms != orig_parsed.offset_ms {
            updated_offset = Some(parsed.offset_ms);
        }
    } else {
        let pairs = parse_companion_lrc(content);
        if pairs.is_empty() {
            return Err("No timestamped text".into());
        }
        if path.ends_with(RUBY_FILE) {
            for (_, text) in pairs {
                crate::model::lrc::parse_inline_ruby_expr(&text)?;
            }
        }
    }
    let _guard = transaction::WRITER
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = path.parent() {
        transaction::recover(parent).map_err(|e| e.to_string())?;
    }
    if read_optional(path)?.unwrap_or_default() != original {
        return Err("File changed on disk. Copy your draft and reload before saving.".into());
    }
    if let (Some(new_offset), Some(parent)) = (updated_offset, path.parent()) {
        let meta_path = parent.join(META_FILE);
        if let Some(meta_text) = read_optional(&meta_path)? {
            if let Ok(mut meta) = serde_json::from_str::<SongMeta>(&meta_text) {
                meta.offset_ms = new_offset;
                meta.updated_at = Utc::now().to_rfc3339();
                let meta_json = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;
                return transaction::commit(&[
                    (path.to_owned(), content.as_bytes()),
                    (meta_path, &meta_json),
                ])
                .map_err(|e| e.to_string());
            }
        }
    }
    transaction::commit(&[(path.to_owned(), content.as_bytes())]).map_err(|e| e.to_string())
}

pub fn read_optional(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Load the song and validate companion files against the original lyrics.
pub fn load_song_from_folder(folder: &Path) -> Result<LoadedSong, String> {
    let _guard = transaction::WRITER
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    transaction::recover(folder).map_err(|e| e.to_string())?;
    load_song_locked(folder)
}

fn load_song_locked(folder: &Path) -> Result<LoadedSong, String> {
    let lyric_path = folder.join(LYRIC_FILE);
    let raw_lyric = fs::read_to_string(&lyric_path)
        .map_err(|e| format!("读取 {} 失败: {e}", lyric_path.display()))?;

    let parsed = parse_lrc(&raw_lyric);
    let mut lines = parsed.lines;
    let folder_name = folder
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();

    let mut meta = fs::read_to_string(folder.join(META_FILE))
        .ok()
        .and_then(|s| serde_json::from_str::<SongMeta>(&s).ok())
        .unwrap_or_else(|| SongMeta {
            title: parsed.title.clone().unwrap_or_else(|| folder_name.clone()),
            artist: parsed.artist.clone().unwrap_or_default(),
            album: parsed.album.clone().unwrap_or_default(),
            duration_ms: 0,
            source: parsed.by.clone().unwrap_or_else(|| "local".to_string()),
            source_id: None,
            offset_ms: parsed.offset_ms,
            lyric_type: parsed.lyric_type.unwrap_or(LyricType::Line),
            folder_name: folder_name.clone(),
            song_number: parse_folder_number(&folder_name),
            updated_at: Utc::now().to_rfc3339(),
            cover_url: None,
            no_lyrics: false,
        });

    meta.lyric_type = parsed.lyric_type.unwrap_or(meta.lyric_type);
    meta.song_number = parse_folder_number(&folder_name).or(meta.song_number);
    meta.folder_name = folder_name;

    let trans_path = folder.join(TRANS_FILE);
    let ruby_path = folder.join(RUBY_FILE);
    let roma_path = folder.join(ROMA_FILE);

    let mut read_warnings = Vec::new();
    let mut companion = |path: &Path| {
        read_optional(path).unwrap_or_else(|err| {
            read_warnings.push(err);
            None
        })
    };
    if let Some(trans_text) = companion(&trans_path) {
        let pairs = parse_companion_lrc(&trans_text);
        merge_companion_lines(&mut lines, &pairs, true);
    }

    if let Some(roma_text) = companion(&roma_path) {
        let pairs = parse_companion_lrc(&roma_text);
        merge_companion_lines(&mut lines, &pairs, false);
    }

    if let Some(ruby_text) = companion(&ruby_path) {
        apply_ruby_lrc_strict(&mut lines, &ruby_text);
    }

    let has_ruby_warnings = lines
        .iter()
        .any(|l| matches!(l.ruby_status, RubyValidationStatus::Mismatch { .. }));

    Ok(LoadedSong {
        read_warnings,
        meta,
        folder_path: folder.to_string_lossy().to_string(),
        lines,
        has_ruby_warnings,
        raw_files_present: RawFilesPresent {
            lyric: lyric_path.exists(),
            trans: trans_path.exists(),
            ruby: ruby_path.exists(),
            roma: roma_path.exists(),
        },
    })
}

/// Save a song bundle to disk (`meta.json`, `lyric.lrc`, and companion `trans.lrc` / `ruby.lrc` / `roma.lrc`).
/// Existing user-edited `trans.lrc` / `ruby.lrc` / `roma.lrc` files are preserved.
pub fn save_song_bundle(
    lyrics_dir: &Path,
    meta: &mut SongMeta,
    lines: &[LyricLine],
) -> Result<PathBuf, String> {
    save_bundle(lyrics_dir, meta, lines, SaveMode::Manual)
}

pub enum SaveMode<'a> {
    Manual,
    Import { trans: bool, roma: bool },
    Auto(&'a dyn Fn() -> bool),
}

pub fn save_bundle(
    lyrics_dir: &Path,
    meta: &mut SongMeta,
    lines: &[LyricLine],
    mode: SaveMode<'_>,
) -> Result<PathBuf, String> {
    let (replace_trans, replace_roma) = match &mode {
        SaveMode::Import { trans, roma } => (*trans, *roma),
        _ => (false, false),
    };
    fs::create_dir_all(lyrics_dir).map_err(|e| e.to_string())?;
    ensure_numbered_folders_once(lyrics_dir);
    if lines.is_empty() {
        return Err("No lyric lines".into());
    }
    let guard = transaction::WRITER
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let SaveMode::Auto(current) = mode {
        if !current() {
            return Err("Track changed".into());
        }
    }

    // Reuse existing numbered folder if this song is already in the local library!
    let (folder_name, song_num) =
        if let Some(existing) = exact_folder(lyrics_dir, &meta.artist, &meta.title)? {
            if matches!(mode, SaveMode::Auto(_)) {
                return Ok(existing);
            }
            let fname = existing
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let num = parse_folder_number(&fname);
            (fname, num)
        } else {
            let num = next_song_number(lyrics_dir)?;
            (format_numbered_folder(num), Some(num))
        };

    let previous = lyrics_dir.join(&folder_name).join(META_FILE);
    if let Some(json) = read_optional(&previous)? {
        let old: SongMeta = serde_json::from_str(&json).map_err(|e| format!("meta.json: {e}"))?;
        meta.offset_ms = old.offset_ms;
    }
    meta.folder_name = folder_name.clone();
    meta.song_number = song_num;
    meta.updated_at = Utc::now().to_rfc3339();

    let folder = lyrics_dir.join(&folder_name);
    fs::create_dir_all(&folder).map_err(|e| format!("创建歌曲目录失败: {e}"))?;

    // 1. Write meta.json
    let meta_json = serde_json::to_string_pretty(meta).map_err(|e| e.to_string())?;
    let mut writes = vec![(folder.join(META_FILE), meta_json)];

    // 2. Write lyric.lrc (standard Enhanced LRC / LRC)
    let lyric_content = serialize_elrc(meta, lines);
    writes.push((folder.join(LYRIC_FILE), lyric_content));

    // 3. Write trans.lrc (clean line-level LRC for AI translation)
    let trans_path = folder.join(TRANS_FILE);
    let has_any_trans = lines.iter().any(|l| {
        l.translation
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
    });
    if replace_trans && !has_any_trans {
        return Err("No matching translations".into());
    }
    if has_any_trans && (replace_trans || !trans_path.try_exists().map_err(|e| e.to_string())?) {
        let trans_content = serialize_companion_lrc(
            "LrcStudio 歌词翻译文件 (纯净逐行时间戳，可直接交由 AI 翻译或润色，不影响原逐字时间轴)",
            lines,
            |l| l.translation.as_deref(),
        );
        writes.push((trans_path, trans_content));
    }

    // 4. Write ruby.lrc (inline `{漢字|かんじ}` format)
    let ruby_path = folder.join(RUBY_FILE);
    let has_any_ruby = lines.iter().any(|l| !l.rubies.is_empty());
    if has_any_ruby && !ruby_path.try_exists().map_err(|e| e.to_string())? {
        let ruby_content = serialize_ruby_lrc(lines);
        writes.push((ruby_path, ruby_content));
    }

    // 5. Write roma.lrc (transliteration / romaji)
    let roma_path = folder.join(ROMA_FILE);
    let has_any_roma = lines.iter().any(|l| {
        l.romaji
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
    });
    if replace_roma && !has_any_roma {
        return Err("No matching romaji".into());
    }
    if has_any_roma && (replace_roma || !roma_path.try_exists().map_err(|e| e.to_string())?) {
        let roma_content = serialize_companion_lrc(
            "LrcStudio 音译 / 罗马音文件 (可直接修改，保存后自动热重载)",
            lines,
            |l| l.romaji.as_deref(),
        );
        writes.push((roma_path, roma_content));
    }

    let files: Vec<_> = writes
        .iter()
        .map(|(path, text)| (path.clone(), text.as_bytes()))
        .collect();
    if let SaveMode::Auto(current) = mode {
        if !current() {
            return Err("Track changed".into());
        }
    }
    transaction::commit(&files).map_err(|e| e.to_string())?;
    drop(guard);
    write_library_index(lyrics_dir);
    Ok(folder)
}

/// Write only `ruby.lrc` for a song folder.
pub fn save_ruby_file(folder: &Path, lines: &[LyricLine]) -> Result<(), String> {
    let content = serialize_ruby_lrc(lines);
    atomic_write(folder.join(RUBY_FILE), content).map_err(|e| format!("写入 ruby.lrc 失败: {e}"))
}

/// Write only `roma.lrc` for a song folder.
pub fn save_roma_file(folder: &Path, lines: &[LyricLine]) -> Result<(), String> {
    let content = serialize_companion_lrc(
        "LrcStudio 音译 / 罗马音文件 (可直接修改，保存后自动热重载)",
        lines,
        |l| l.romaji.as_deref(),
    );
    atomic_write(folder.join(ROMA_FILE), content).map_err(|e| format!("写入 roma.lrc 失败: {e}"))
}

/// Update `no_lyrics` flag in `meta.json` atomically.
pub fn update_song_no_lyrics(folder: &Path, no_lyrics: bool) -> Result<(), String> {
    let meta_path = folder.join(META_FILE);
    let _guard = transaction::WRITER
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    transaction::recover(folder).map_err(|e| e.to_string())?;
    let mut meta: SongMeta = match fs::read_to_string(&meta_path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("meta.json: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => load_song_locked(folder)?.meta,
        Err(e) => return Err(e.to_string()),
    };
    meta.no_lyrics = no_lyrics;
    meta.updated_at = Utc::now().to_rfc3339();
    let json = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;
    transaction::commit(&[(meta_path, &json)]).map_err(|e| e.to_string())
}

/// Create (or reuse) a local song folder marked as `no_lyrics = true` (e.g. instrumental tracks
/// that have no lyrics online), so future plays recognize it locally without redundant searches.
pub fn create_no_lyrics_song(
    lyrics_dir: &Path,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
) -> Result<PathBuf, String> {
    fs::create_dir_all(lyrics_dir).map_err(|e| e.to_string())?;
    ensure_numbered_folders_once(lyrics_dir);
    let guard = transaction::WRITER
        .lock()
        .unwrap_or_else(|e| e.into_inner());

    let (folder_name, song_num) = if let Some(existing) = exact_folder(lyrics_dir, artist, title)? {
        let existing_name = existing
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| sanitize_folder_name(artist, title));
        let num = parse_folder_number(&existing_name);
        (existing_name, num)
    } else {
        let num = next_song_number(lyrics_dir)?;
        (format_numbered_folder(num), Some(num))
    };

    let folder = lyrics_dir.join(&folder_name);
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;

    let meta_path = folder.join(META_FILE);
    let mut meta = match read_optional(&meta_path)? {
        Some(json) => {
            serde_json::from_str::<SongMeta>(&json).map_err(|e| format!("meta.json: {e}"))?
        }
        None => SongMeta {
            title: title.trim().to_string(),
            artist: artist.trim().to_string(),
            album: album.trim().to_string(),
            duration_ms,
            source: "no-lyrics".to_string(),
            source_id: None,
            offset_ms: 0,
            lyric_type: LyricType::Plain,
            folder_name: folder_name.clone(),
            song_number: song_num,
            updated_at: Utc::now().to_rfc3339(),
            cover_url: None,
            no_lyrics: true,
        },
    };
    meta.no_lyrics = true;
    meta.folder_name = folder_name;
    meta.song_number = song_num;
    meta.updated_at = Utc::now().to_rfc3339();

    let meta_json = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?;
    let mut writes: Vec<(PathBuf, Vec<u8>)> = vec![(meta_path, meta_json.into_bytes())];
    let lyric_path = folder.join(LYRIC_FILE);
    if !lyric_path.try_exists().map_err(|e| e.to_string())? {
        let placeholder = format!(
            "[ti:{}]\n[ar:{}]\n# LrcStudio: marked as no-lyrics / instrumental\n",
            meta.title, meta.artist
        );
        writes.push((lyric_path, placeholder.into_bytes()));
    }
    let refs: Vec<(PathBuf, &[u8])> = writes
        .iter()
        .map(|(p, b)| (p.clone(), b.as_slice()))
        .collect();
    transaction::commit(&refs).map_err(|e| e.to_string())?;
    drop(guard);
    write_library_index(lyrics_dir);
    Ok(folder)
}

/// Write an AI-ready translation scaffold (`trans.lrc`) containing song context, prompt rules,
/// original lyrics in `# 原文:` comments, and exact `[mm:ss.xxx]` timestamps so the user can
/// hand it directly to any LLM to translate line-by-line!
pub fn export_ai_translation_template(
    folder: &Path,
    meta: &SongMeta,
    lines: &[LyricLine],
) -> Result<(PathBuf, String), String> {
    let path = folder.join("translation_template.lrc");
    let mut out = format!(
        "# LrcStudio AI 翻译模板\n\
         # 歌曲: {} - {}\n\
         # 任务: 请将每行 `# 原文:` 翻译为自然流畅的中文，直接写在紧随其后的 `[mm:ss.xxx]` 后面。\n\
         # 规则: 1) 严格保留所有 `[mm:ss.xxx]` 时间戳不变；2) 不要合并行、不要省略重复副歌；3) 直接输出完整 LRC 内容即可，无需额外解释。\n",
        meta.title,
        if meta.artist.is_empty() { "未知歌手" } else { &meta.artist }
    );
    for line in lines {
        if line.text.trim().is_empty() {
            continue;
        }
        let ts = crate::model::lrc::format_timestamp_ms(line.start_ms);
        out.push_str(&format!("# 原文: {}\n", line.text));
        let existing = line.translation.as_deref().unwrap_or("").trim();
        out.push_str(&format!("[{}]{}\n", ts, existing));
    }
    atomic_write(&path, &out).map_err(|e| format!("导出翻译模板失败: {e}"))?;
    Ok((path, out))
}

pub fn update_song_offset(folder: &Path, offset_ms: i64) -> Result<(), String> {
    let meta_path = folder.join(META_FILE);
    let _guard = transaction::WRITER
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    transaction::recover(folder).map_err(|e| e.to_string())?;
    let mut meta: SongMeta = match fs::read_to_string(&meta_path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("meta.json: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => load_song_locked(folder)?.meta,
        Err(e) => return Err(e.to_string()),
    };
    meta.offset_ms = offset_ms;
    meta.updated_at = Utc::now().to_rfc3339();
    let json = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;
    transaction::commit(&[(meta_path, &json)]).map_err(|e| e.to_string())
}

pub fn search_log_path(data_root: &Path) -> PathBuf {
    data_root.join("logs").join("search.log")
}

/// Append a timestamped diagnostic entry to `data/logs/search.log` (rotates if > 2MB).
pub fn append_search_log(data_root: &Path, entry: &str) {
    use std::io::Write;
    let path = search_log_path(data_root);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > 2 * 1024 * 1024 {
            let backup = path.with_extension("log.old");
            let _ = fs::rename(&path, backup);
        }
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let ts = Utc::now().format("%Y-%m-%d %H:%M:%S UTC");
        let _ = writeln!(f, "[{}]\n{}\n", ts, entry.trim_end());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_folder_number_parsing_and_formatting() {
        assert_eq!(parse_folder_number("00001"), Some(1));
        assert_eq!(parse_folder_number("00218"), Some(218));
        assert_eq!(parse_folder_number("100000"), Some(100000));
        assert_eq!(parse_folder_number("001 - YOASOBI - 夜に駆ける"), Some(1));
        assert_eq!(parse_folder_number("YOASOBI - 夜に駆ける"), None);
        assert_eq!(parse_folder_number("00000"), None);

        assert!(is_pure_numeric_folder("00001"));
        assert!(is_pure_numeric_folder("100000"));
        assert!(!is_pure_numeric_folder("001"));
        assert!(!is_pure_numeric_folder("001 - YOASOBI - 夜に駆ける"));

        assert_eq!(format_numbered_folder(7), "00007");
        assert_eq!(format_numbered_folder(218), "00218");
        assert_eq!(format_numbered_folder(100000), "100000");
    }

    #[test]
    fn test_numeric_folder_migration_and_index_lookup() {
        let base =
            std::env::temp_dir().join(format!("lrcstudio_test_index_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        // 1. Interim numbered folder `001 - YOASOBI - 夜に駆ける`
        let f1 = base.join("001 - YOASOBI - 夜に駆ける");
        fs::create_dir_all(&f1).unwrap();
        fs::write(
            f1.join(LYRIC_FILE),
            "[00:01.00]沈むように溶けてゆくように\n",
        )
        .unwrap();

        // 2. Legacy unnumbered folder `Ado - 唱`
        let f2 = base.join("Ado - 唱");
        fs::create_dir_all(&f2).unwrap();
        fs::write(f2.join(LYRIC_FILE), "[00:02.00]Na-na-na-na-na\n").unwrap();
        fs::write(f2.join(TRANS_FILE), "[00:02.00]唱吧\n").unwrap();

        // Trigger migration & index build
        let songs = list_local_songs(&base);
        assert_eq!(songs.len(), 2);
        assert_eq!(songs[0].folder_name, "00001");
        assert_eq!(songs[0].song_number, Some(1));
        assert_eq!(songs[0].artist, "YOASOBI");
        assert_eq!(songs[0].title, "夜に駆ける");

        assert_eq!(songs[1].folder_name, "00002");
        assert_eq!(songs[1].song_number, Some(2));
        assert_eq!(songs[1].artist, "Ado");
        assert_eq!(songs[1].title, "唱");

        // Verify index.json exists and records companion files accurately
        let idx_text = fs::read_to_string(base.join(INDEX_FILE)).unwrap();
        let idx: BTreeMap<String, LibraryIndexEntry> = serde_json::from_str(&idx_text).unwrap();
        assert_eq!(idx.len(), 2);
        assert_eq!(idx["00001"].title, "夜に駆ける");
        assert!(!idx["00001"].has_trans);
        assert_eq!(idx["00002"].title, "唱");
        assert!(idx["00002"].has_trans);

        // Verify fast lookup via index.json
        let found = find_local_song_folder(&base, "Ado", "唱").unwrap();
        assert_eq!(found.file_name().unwrap().to_str().unwrap(), "00002");

        let _ = fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod safety_tests;
