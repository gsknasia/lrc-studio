export type LyricType = "verbatim" | "line" | "plain";

export interface WordSpan {
  start_ms: number;
  duration_ms: number;
  text: string;
  char_start: number;
  char_end: number;
}

export interface RubySpan {
  char_start: number;
  char_end: number;
  base: string;
  reading: string;
}

export type RubyValidationStatus =
  | { status: "verified" }
  | { status: "none" }
  | { status: "mismatch"; expected: string; actual: string };

export interface LyricLine {
  index: number;
  start_ms: number;
  duration_ms: number | null;
  text: string;
  words: WordSpan[];
  translation: string | null;
  romaji: string | null;
  rubies: RubySpan[];
  ruby_status: RubyValidationStatus;
}

export interface SongMeta {
  title: string;
  artist: string;
  album: string;
  duration_ms: number;
  source: string;
  source_id: string | null;
  offset_ms: number;
  embedded_offset_ms?: number | null;
  lyric_type: LyricType;
  folder_name: string;
  song_number?: number | null;
  updated_at: string;
  cover_url?: string | null;
  no_lyrics?: boolean;
}

export interface RawFilesPresent {
  lyric: boolean;
  trans: boolean;
  ruby: boolean;
  roma: boolean;
}

export interface LoadedSong {
  read_warnings?: string[];
  meta: SongMeta;
  folder_path: string;
  lines: LyricLine[];
  has_ruby_warnings: boolean;
  raw_files_present: RawFilesPresent;
}

export interface SearchCandidate {
  source: string;
  source_id: string;
  title: string;
  artist: string;
  album: string;
  duration_ms: number;
  has_verbatim_hint: boolean;
  title_aliases?: string[];
  artist_aliases?: string[];
  score: number;
  cover_url?: string | null;
}

export interface LyricPreviewLine {
  start_ms: number;
  text: string;
  translation: string | null;
}

export interface LyricPreviewPayload {
  source: string;
  lyric_type: LyricType;
  quality_issue: "ok" | "empty" | "instrumental" | "credits_only" | "unsynced" | string;
  has_translation: boolean;
  line_count: number;
  lines: LyricPreviewLine[];
}

export interface PlayerSnapshot {
  connected: boolean;
  app_id: string;
  title: string;
  artist: string;
  album: string;
  is_playing: boolean;
  position_ms: number;
  duration_ms: number;
  has_timeline: boolean;
  seek_id: number | null;
  thumbnail_data_url: string | null;
  smtc_sessions: string[];
  active_session_filter: string;
}

export interface OverlaySettings {
  visible: boolean;
  locked: boolean;
  font_size: number;
  ruby_font_size: number;
  sub_font_size: number;
  romaji_font_size: number;
  translation_font_size: number;
  next_line_font_size: number;
  show_ruby: boolean;
  show_romaji: boolean;
  show_translation: boolean;
  dual_line: boolean;
  active_color: string;
  inactive_color: string;
  stroke_color: string;
  bg_opacity: number;
  font_family: string;
  ruby_font_family: string;
  romaji_font_family: string;
  translation_font_family: string;
  window_x?: number | null;
  window_y?: number | null;
  window_width?: number | null;
  window_height?: number | null;
  position_mode: "custom" | "bottom_center" | "top_center" | string;
  bottom_margin: number;
}

export interface PlayerGlobalOffsets {
  qqmusic: number;
  cloudmusic: number;
  applemusic: number;
  other: number;
}

export interface GpuAdapterInfo {
  id: string;
  name: string;
  vram_mb: number;
  is_primary: boolean;
}

export interface AppSettings {
  revision?: number;
  ui_theme: "dark" | "light" | "system";
  force_smtc_seek: boolean;
  lyrics_dir: string;
  preferred_player: string;
  preferred_lyric_source: "netease" | "qqmusic" | string;
  language: "auto" | "zh-Hans" | "zh-Hant" | "ja" | "en" | string;
  global_offset_ms: number;
  player_offsets?: PlayerGlobalOffsets;
  auto_generate_ruby: boolean;
  auto_generate_romaji: boolean;
  toggle_lock_shortcut: string;
  ui_scale: number;
  ui_font_family: string;
  global_shortcut_enabled?: boolean;
  auto_start?: boolean;
  start_minimized_to_tray?: boolean;
  close_action: "tray" | "exit" | string;
  animation_fps_limit?: number;
  gpu_preference?: string;
  overlay: OverlaySettings;
}

export interface InitialStatePayload {
  settings: AppSettings;
  player: PlayerSnapshot;
  current_song: LoadedSong | null;
  fetch_status: string;
  local_songs: SongMeta[];
}

export interface OverlayInitialStatePayload {
  settings: AppSettings;
  connected: boolean;
  app_id: string;
  title: string;
  artist: string;
  album: string;
  is_playing: boolean;
  position_ms: number;
  duration_ms: number;
  current_song: LoadedSong | null;
}

export interface PlayerTickPayload {
  connected: boolean;
  app_id: string;
  active_player_key: string;
  title: string;
  artist: string;
  album: string;
  is_playing: boolean;
  position_ms: number;
  duration_ms: number;
  has_timeline: boolean;
  seek_id: number | null;
  player_global_offset_ms: number;
  effective_offset_ms: number;
}

export interface CoverSearchCandidate {
  source: "netease" | "qqmusic" | string;
  title: string;
  artist: string;
  album: string;
  cover_url: string;
  kind: "track" | "album" | string;
}

export interface CoverResolutionInfo {
  cover_url: string;
  hd_url: string;
  width: number;
  height: number;
}

export interface CachedCoverPayload {
  data_url: string;
  source_label: string;
  width: number;
  height: number;
  cached: boolean;
  manual: boolean;
  source_url?: string | null;
}
