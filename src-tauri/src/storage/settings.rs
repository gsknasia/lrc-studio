use super::{transaction, CUSTOM_READINGS_FILE};
use std::sync::atomic::{AtomicU64, Ordering};
use crate::model::{AppSettings, OverlaySettings, PlayerGlobalOffsets};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
pub struct CustomReadingsFile {
    #[serde(default)]
    pub readings: BTreeMap<String, String>,
}

pub(crate) fn dir_is_writable(dir: &Path) -> bool {
    static ID: AtomicU64 = AtomicU64::new(0);
    for _ in 0..8 {
        let id = ID.fetch_add(1, Ordering::Relaxed);
        let probe = dir.join(format!(".lrcstudio_write_probe_{}-{id}.tmp", std::process::id()));
        match fs::File::create_new(&probe) {
            Ok(file) => {
                drop(file);
                let _ = fs::remove_file(&probe);
                return true;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return false,
        }
    }
    false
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
            let in_program_files = dir_str.contains("\\program files\\")
                || dir_str.contains("\\program files (x86)\\");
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
    let lyrics_dir = data_root.join("lyrics");
    let defaults = AppSettings {
        revision: 0,
        ui_theme: Default::default(),
        force_smtc_seek: false,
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
        gpu_preference: "primary".to_string(),
        overlay: OverlaySettings::default(),
    };
    for name in [
        "settings.json",
        "settings.json.bak",
        "settings.json.bak.1",
        "settings.json.bak.2",
    ] {
        let path = data_root.join(name);
        if super::ensure_regular(&path).is_err() {
            continue;
        }
        let text = match super::read_optional(&path) {
            Ok(Some(text)) => text,
            Ok(None) => continue,
            Err(err) => {
                eprintln!("{}: {err}", path.display());
                continue;
            }
        };
        let Some(mut settings) = parse_settings(&text, &defaults) else {
            eprintln!("Invalid settings: {}", path.display());
            continue;
        };
        settings.ui_scale = settings.ui_scale.clamp(0.85, 1.8);
        settings.overlay.bg_opacity = settings.overlay.bg_opacity.clamp(0.0, 1.0);
        settings.animation_fps_limit = crate::model::normalize_animation_fps_limit(settings.animation_fps_limit);
        return settings;
    }
    defaults
}

fn parse_settings(text: &str, defaults: &AppSettings) -> Option<AppSettings> {
    let mut value: serde_json::Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let obj = value.as_object_mut()?;
    if obj.is_empty() {
        return None;
    }
    let fallback = serde_json::to_value(defaults).ok()?;
    for (key, default) in fallback.as_object()? {
        obj.entry(key.clone()).or_insert_with(|| default.clone());
    }
    // Recover only a malformed FPS field instead of losing every saved
    // preference. Valid legacy presets and the native-refresh zero survive.
    let fps = obj.get("animation_fps_limit").and_then(|v| v.as_u64())
        .map(|v| crate::model::normalize_animation_fps_limit(v.min(u32::MAX as u64) as u32))
        .unwrap_or(defaults.animation_fps_limit);
    obj.insert("animation_fps_limit".into(), fps.into());
    // UI revisions are scoped to this process, never to a persisted file.
    obj.insert("revision".into(), 0.into());
    let parsed: AppSettings = serde_json::from_value(value).ok()?;
    if parsed.lyrics_dir.trim().is_empty() {
        return None;
    }
    Some(parsed)
}

use std::sync::Mutex;

/// Dedicated lock for `settings.json` writes so full-library scans/resets on
/// `transaction::WRITER` never stall settings persistence or UI controls.
static SETTINGS_WRITER: Mutex<()> = Mutex::new(());

pub fn save_settings(data_root: &Path, settings: &AppSettings) -> Result<(), String> {
    fs::create_dir_all(data_root).map_err(|e| format!("创建配置目录失败: {e}"))?;
    let settings_path = data_root.join("settings.json");
    let mut persisted = serde_json::to_value(settings).map_err(|e| e.to_string())?;
    if let Some(obj) = persisted.as_object_mut() {
        obj.remove("revision");
    }
    let json = serde_json::to_string_pretty(&persisted).map_err(|e| e.to_string())?;
    let _guard = SETTINGS_WRITER.lock().unwrap_or_else(|e| e.into_inner());
    super::ensure_regular(&settings_path)?;
    use std::io::Read;
    let read_bounded = || -> std::io::Result<Vec<u8>> {
        let limit = crate::model::lrc::MAX_LYRIC_FILE_BYTES;
        let file = fs::File::open(&settings_path)?;
        if file.metadata()?.len() > limit as u64 {
            return Err(std::io::Error::other("settings.json exceeds 4 MiB"));
        }
        let mut bytes = Vec::new();
        file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
        if bytes.len() > limit {
            return Err(std::io::Error::other("settings.json exceeds 4 MiB"));
        }
        Ok(bytes)
    };
    match read_bounded() {
        Ok(raw) if std::str::from_utf8(&raw).ok().and_then(|s| parse_settings(s, settings)).is_none() => {
            // Quarantine before committing so corrupt bytes cannot evict valid backups.
            let stamp = chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default();
            let dest = data_root.join(format!("settings.json.corrupt-{stamp}"));
            if dest.try_exists().map_err(|e| e.to_string())? {
                return Err("Configuration recovery path already exists".into());
            }
            fs::rename(&settings_path, &dest).map_err(|e| format!("Cannot preserve invalid settings: {e}"))?;
        }
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
        _ => {}
    }
    transaction::commit(&[(settings_path, json.as_bytes())]).map_err(|e| format!("写入 settings.json 失败: {e}"))?;
    Ok(())
}

pub fn load_custom_readings(lyrics_dir: &Path) -> BTreeMap<String, String> {
    let _guard = transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
    load_readings_locked(lyrics_dir)
}

fn load_readings_locked(lyrics_dir: &Path) -> BTreeMap<String, String> {
    let path = lyrics_dir.join(CUSTOM_READINGS_FILE);
    if super::ensure_regular(&path).is_err() { return BTreeMap::new(); }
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
            let _ = transaction::commit(&[(path, format!("{}{}", header, body).as_bytes())]);
        }
        return defaults;
    }

    if let Ok(Some(content)) = super::read_optional(&path) {
        if let Ok(parsed) = toml::from_str::<CustomReadingsFile>(content.trim_start_matches('\u{feff}')) {
            return parsed.readings.into_iter()
                .filter(|(surface, reading)| valid_reading(surface, reading))
                .collect();
        }
    }
    BTreeMap::new()
}

fn valid_reading(surface: &str, reading: &str) -> bool {
    !surface.trim().is_empty() && !reading.trim().is_empty()
        && !surface.contains(['\r', '\n'])
        && !reading.contains(['{', '}', '|', '\r', '\n'])
}

pub fn upsert_custom_reading(
    lyrics_dir: &Path,
    surface: &str,
    reading: &str,
) -> Result<(), String> {
    if !valid_reading(surface, reading) { return Err("Invalid custom reading".into()); }
    let _guard = transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
    let source = lyrics_dir.join(CUSTOM_READINGS_FILE);
    super::ensure_regular(&source)?;
    let mut map = match super::read_optional(&source)? {
        Some(text) => {
            toml::from_str::<CustomReadingsFile>(text.trim_start_matches('\u{feff}'))
                .map_err(|e| e.to_string())?
                .readings
        }
        None => load_readings_locked(lyrics_dir),
    };
    map.insert(surface.to_string(), reading.to_string());
    let path = lyrics_dir.join(CUSTOM_READINGS_FILE);
    let header = "# LrcStudio 全局日语自定义读音词典（优先级高于自动分词）\n\n";
    let body =
        toml::to_string_pretty(&CustomReadingsFile { readings: map }).map_err(|e| e.to_string())?;
    fs::create_dir_all(lyrics_dir).map_err(|e| e.to_string())?;
    transaction::commit(&[(path, format!("{}{}", header, body).as_bytes())]).map_err(|e| e.to_string())
}
