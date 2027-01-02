pub mod lrc;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LyricType {
    Verbatim,
    Line,
    Plain,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordSpan {
    pub start_ms: u64,
    pub duration_ms: u64,
    pub text: String,
    pub char_start: usize,
    pub char_end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RubySpan {
    pub char_start: usize,
    pub char_end: usize,
    pub base: String,
    pub reading: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum RubyValidationStatus {
    Verified,
    None,
    Mismatch { expected: String, actual: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricLine {
    pub index: usize,
    pub start_ms: u64,
    pub duration_ms: Option<u64>,
    pub text: String,
    pub words: Vec<WordSpan>,
    pub translation: Option<String>,
    pub romaji: Option<String>,
    pub rubies: Vec<RubySpan>,
    pub ruby_status: RubyValidationStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SongMeta {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub source: String,
    pub source_id: Option<String>,
    /// Effective playback offset, including manual calibration.
    pub offset_ms: i64,
    #[serde(default)]
    pub embedded_offset_ms: Option<i64>,
    pub lyric_type: LyricType,
    pub folder_name: String,
    #[serde(default)]
    pub song_number: Option<u32>,
    pub updated_at: String,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub no_lyrics: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawFilesPresent {
    pub lyric: bool,
    pub trans: bool,
    pub ruby: bool,
    pub roma: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadedSong {
    #[serde(default)]
    pub read_warnings: Vec<String>,
    pub meta: SongMeta,
    pub folder_path: String,
    pub lines: Vec<LyricLine>,
    pub has_ruby_warnings: bool,
    pub raw_files_present: RawFilesPresent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchCandidate {
    pub source: String,
    pub source_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub has_verbatim_hint: bool,
    pub score: f64,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub title_aliases: Vec<String>,
    #[serde(default)]
    pub artist_aliases: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerSnapshot {
    pub connected: bool,
    pub app_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub is_playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub has_timeline: bool,
    #[serde(default)]
    pub seek_id: Option<u32>,
    pub thumbnail_data_url: Option<String>,
    pub smtc_sessions: Vec<String>,
    pub active_session_filter: String,
}

fn default_ruby_font_family() -> String {
    "'Yu Gothic UI', 'Hiragino Sans', 'Meiryo', sans-serif".to_string()
}

fn default_romaji_font_family() -> String {
    "'Segoe UI', 'Inter', 'Helvetica Neue', sans-serif".to_string()
}

fn default_translation_font_family() -> String {
    "'Microsoft YaHei UI', 'PingFang SC', 'Noto Sans SC', sans-serif".to_string()
}

fn default_romaji_font_size() -> u32 {
    14
}

fn default_translation_font_size() -> u32 {
    17
}

fn default_next_line_font_size() -> u32 {
    20
}

fn default_position_mode() -> String {
    "custom".to_string()
}

fn default_bottom_margin() -> i32 {
    8
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlaySettings {
    pub visible: bool,
    pub locked: bool,
    pub font_size: u32,
    pub ruby_font_size: u32,
    /// Legacy fallback field kept for backwards compatibility with older settings.json
    #[serde(default = "default_translation_font_size")]
    pub sub_font_size: u32,
    #[serde(default = "default_romaji_font_size")]
    pub romaji_font_size: u32,
    #[serde(default = "default_translation_font_size")]
    pub translation_font_size: u32,
    #[serde(default = "default_next_line_font_size")]
    pub next_line_font_size: u32,
    pub show_ruby: bool,
    pub show_romaji: bool,
    pub show_translation: bool,
    pub dual_line: bool,
    pub active_color: String,
    pub inactive_color: String,
    pub stroke_color: String,
    pub bg_opacity: f32,
    pub font_family: String,
    #[serde(default = "default_ruby_font_family")]
    pub ruby_font_family: String,
    #[serde(default = "default_romaji_font_family")]
    pub romaji_font_family: String,
    #[serde(default = "default_translation_font_family")]
    pub translation_font_family: String,
    #[serde(default)]
    pub window_x: Option<i32>,
    #[serde(default)]
    pub window_y: Option<i32>,
    #[serde(default)]
    pub window_width: Option<u32>,
    #[serde(default)]
    pub window_height: Option<u32>,
    #[serde(default = "default_position_mode")]
    pub position_mode: String,
    #[serde(default = "default_bottom_margin")]
    pub bottom_margin: i32,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        Self {
            visible: true,
            locked: false,
            font_size: 32,
            ruby_font_size: 13,
            sub_font_size: 17,
            romaji_font_size: default_romaji_font_size(),
            translation_font_size: default_translation_font_size(),
            next_line_font_size: default_next_line_font_size(),
            show_ruby: true,
            show_romaji: false,
            show_translation: true,
            dual_line: false,
            active_color: "#38f9d7".to_string(),
            inactive_color: "#f1f5f9".to_string(),
            stroke_color: "#090d16".to_string(),
            bg_opacity: 0.28,
            font_family: "'Yu Gothic UI', 'Hiragino Sans', 'Microsoft YaHei UI', sans-serif"
                .to_string(),
            ruby_font_family: default_ruby_font_family(),
            romaji_font_family: default_romaji_font_family(),
            translation_font_family: default_translation_font_family(),
            window_x: None,
            window_y: None,
            window_width: None,
            window_height: None,
            position_mode: default_position_mode(),
            bottom_margin: default_bottom_margin(),
        }
    }
}

fn default_ui_scale() -> f64 {
    1.0
}

fn default_ui_font_family() -> String {
    "'Microsoft YaHei UI', 'Segoe UI', 'Yu Gothic UI', sans-serif".to_string()
}

fn default_global_shortcut_enabled() -> bool {
    false
}

fn default_close_action() -> String {
    "tray".to_string()
}

fn default_animation_fps_limit() -> u32 {
    120
}

/// Zero retains the legacy native-refresh / unlimited sentinel. The slider
/// accepts 30..=400; anything above 400 represents the rightmost sentinel.
pub(crate) fn normalize_animation_fps_limit(value: u32) -> u32 {
    match value {
        0 => 0,
        1..=29 => 30,
        30..=400 => value,
        _ => 0,
    }
}

fn default_gpu_preference() -> String {
    "primary".to_string()
}

fn default_preferred_lyric_source() -> String {
    "netease".to_string()
}

fn default_language() -> String {
    "auto".to_string()
}

/// Independent global lyric timing offsets (ms) per music player so switching
/// between Apple Music, QQ Music, and NetEase Cloud Music keeps each player's
/// latency compensation intact.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlayerGlobalOffsets {
    #[serde(default)]
    pub qqmusic: i64,
    #[serde(default)]
    pub cloudmusic: i64,
    #[serde(default)]
    pub applemusic: i64,
    #[serde(default)]
    pub other: i64,
}

/// Map a Windows SMTC `SourceAppUserModelId` into a normalized player bucket key.
pub fn detect_player_key(app_id: &str) -> &'static str {
    let lower = app_id.to_ascii_lowercase();
    if lower.contains("qqmusic") {
        "qqmusic"
    } else if lower.contains("cloudmusic") || lower.contains("netease") {
        "cloudmusic"
    } else if lower.contains("applemusic")
        || lower.contains("appleinc.applemusic")
        || lower.contains("itunes")
    {
        "applemusic"
    } else {
        "other"
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiTheme {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub ui_theme: UiTheme,
    #[serde(default)]
    pub force_smtc_seek: bool,
    pub lyrics_dir: String,
    pub preferred_player: String,
    #[serde(default = "default_preferred_lyric_source")]
    pub preferred_lyric_source: String,
    #[serde(default = "default_language")]
    pub language: String,
    pub global_offset_ms: i64,
    #[serde(default)]
    pub player_offsets: PlayerGlobalOffsets,
    pub auto_generate_ruby: bool,
    pub auto_generate_romaji: bool,
    pub toggle_lock_shortcut: String,
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f64,
    #[serde(default = "default_ui_font_family")]
    pub ui_font_family: String,
    #[serde(default = "default_global_shortcut_enabled")]
    pub global_shortcut_enabled: bool,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default)]
    pub start_minimized_to_tray: bool,
    #[serde(default = "default_close_action")]
    pub close_action: String,
    #[serde(default = "default_animation_fps_limit")]
    pub animation_fps_limit: u32,
    #[serde(default = "default_gpu_preference")]
    pub gpu_preference: String,
    #[serde(default)]
    pub overlay: OverlaySettings,
}

impl AppSettings {
    /// Return the active player's global offset (falling back to legacy `global_offset_ms`
    /// for `"other"` if `player_offsets.other` is unset).
    pub fn global_offset_for_key(&self, key: &str) -> i64 {
        match key {
            "qqmusic" => self.player_offsets.qqmusic,
            "cloudmusic" => self.player_offsets.cloudmusic,
            "applemusic" => self.player_offsets.applemusic,
            _ => {
                if self.player_offsets.other != 0 {
                    self.player_offsets.other
                } else {
                    self.global_offset_ms
                }
            }
        }
    }

    pub fn global_offset_for_app(&self, app_id: &str) -> i64 {
        self.global_offset_for_key(detect_player_key(app_id))
    }

    pub fn set_player_offset(&mut self, key: &str, offset_ms: i64) {
        match key {
            "qqmusic" => self.player_offsets.qqmusic = offset_ms,
            "cloudmusic" => self.player_offsets.cloudmusic = offset_ms,
            "applemusic" => self.player_offsets.applemusic = offset_ms,
            _ => {
                self.player_offsets.other = offset_ms;
                self.global_offset_ms = offset_ms;
            }
        }
    }
}
