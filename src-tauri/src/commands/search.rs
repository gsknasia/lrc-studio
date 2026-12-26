use std::path::PathBuf;
use std::sync::atomic::Ordering;

use chrono::Utc;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::annotator::{annotate_song_lines, detect_song_language, DetectedLanguage};
use crate::commands::{
    broadcast_library_and_song, broadcast_song_only, mark_internal_write, AppState,
};
use crate::model::lrc::{classify_lyric_quality, parse_lrc, LyricQualityIssue};
use crate::model::{LoadedSong, LyricType, SearchCandidate, SongMeta};
use crate::sources;
use crate::sources::qqmusic::{
    extract_qrc_lyric_content, extract_qrc_meta_tags, looks_like_qrc, parse_qrc_content,
};
use crate::sources::qrc_decrypt::{decrypt_qrc_bytes, decrypt_qrc_hex};
use crate::storage::{
    append_search_log, find_local_song_folder, load_custom_readings, load_song_from_folder,
    sanitize_folder_name, save_song_bundle,
};

#[tauri::command]
pub async fn search_lyrics_online(
    state: State<'_, AppState>,
    query: String,
) -> Result<Vec<SearchCandidate>, String> {
    let snap = state.player.snapshot_light();
    let expected_title = if !snap.title.is_empty() {
        snap.title
    } else {
        query.clone()
    };
    let expected_artist = snap.artist;
    let expected_album = snap.album;
    let candidates = sources::search_all(
        &state.http,
        &query,
        &expected_title,
        &expected_artist,
        &expected_album,
        snap.duration_ms,
    )
    .await;
    Ok(candidates)
}

#[derive(Debug, Clone, Serialize)]
pub struct LyricPreviewLine {
    pub start_ms: u64,
    pub text: String,
    pub translation: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LyricPreviewPayload {
    pub source: String,
    pub lyric_type: LyricType,
    pub quality_issue: String,
    pub has_translation: bool,
    pub line_count: usize,
    pub lines: Vec<LyricPreviewLine>,
}

#[tauri::command]
pub async fn preview_search_candidate(
    state: State<'_, AppState>,
    candidate: SearchCandidate,
) -> Result<LyricPreviewPayload, String> {
    let fetched = sources::fetch_candidate(&state.http, &candidate).await?;
    let issue = classify_lyric_quality(&fetched.lines, fetched.lyric_type.clone());
    let has_translation = fetched
        .lines
        .iter()
        .filter(|l| {
            l.translation
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
        })
        .count()
        >= 2;
    let lines: Vec<LyricPreviewLine> = fetched
        .lines
        .iter()
        .map(|l| LyricPreviewLine {
            start_ms: l.start_ms,
            text: l.text.clone(),
            translation: l.translation.clone(),
        })
        .collect();
    Ok(LyricPreviewPayload {
        source: fetched.source,
        lyric_type: fetched.lyric_type,
        quality_issue: issue.as_str().to_string(),
        has_translation,
        line_count: lines.len(),
        lines,
    })
}

#[tauri::command]
pub async fn apply_search_candidate(
    app: AppHandle,
    state: State<'_, AppState>,
    candidate: SearchCandidate,
    bind_to_current_track: bool,
) -> Result<LoadedSong, String> {
    let mut fetched = sources::fetch_candidate(&state.http, &candidate).await?;
    if classify_lyric_quality(&fetched.lines, fetched.lyric_type.clone()) == LyricQualityIssue::Empty
    {
        return Err("该歌词源仅包含无效元数据或为空，无法导入".to_string());
    }
    let settings = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let lyrics_dir = PathBuf::from(&settings.lyrics_dir);
    let snap = state.player.snapshot_light();

    let (target_title, target_artist, target_album, target_dur) =
        if bind_to_current_track && !snap.title.is_empty() {
            (
                snap.title.clone(),
                snap.artist.clone(),
                if snap.album.is_empty() {
                    fetched.album.clone()
                } else {
                    snap.album.clone()
                },
                if snap.duration_ms > 0 {
                    snap.duration_ms
                } else {
                    fetched.duration_ms
                },
            )
        } else {
            (
                fetched.title.clone(),
                fetched.artist.clone(),
                fetched.album.clone(),
                fetched.duration_ms,
            )
        };

    if settings.auto_generate_ruby
        && detect_song_language(&fetched.lines) == DetectedLanguage::Japanese
    {
        crate::annotator::init_annotator_async().await;
    }

    let custom_readings = load_custom_readings(&lyrics_dir);
    let _ = annotate_song_lines(
        &mut fetched.lines,
        &custom_readings,
        false,
        settings.auto_generate_ruby,
        settings.auto_generate_romaji,
        false,
    );

    let folder_name = sanitize_folder_name(&target_artist, &target_title);
    let mut meta = SongMeta {
        title: target_title,
        artist: target_artist,
        album: target_album,
        duration_ms: target_dur,
        source: fetched.source,
        source_id: Some(fetched.source_id),
        offset_ms: 0,
        lyric_type: fetched.lyric_type,
        folder_name,
        song_number: None,
        updated_at: Utc::now().to_rfc3339(),
        cover_url: fetched.cover_url,
    };

    // Overwrite companions since user explicitly selected a new lyric source
    mark_internal_write(&state);
    let folder = save_song_bundle(&lyrics_dir, &mut meta, &fetched.lines)?;
    mark_internal_write(&state);
    let loaded = load_song_from_folder(&folder)?;
    broadcast_library_and_song(&app, &state, Some(loaded.clone()));
    Ok(loaded)
}

#[derive(Debug, Clone, Serialize)]
pub struct DecryptedQrcPayload {
    pub content: String,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub line_count: usize,
    pub is_verbatim: bool,
}

/// Decrypt a local `.qrc` file (supports QQ Music PC local cache QMC1 + 11B header + 3DES + Zlib,
/// raw 3DES + Zlib, hex-encoded QRC, or plaintext QRC/XML) and extract clean QRC text & metadata.
#[tauri::command]
pub fn decrypt_local_qrc(bytes: Vec<u8>) -> Result<DecryptedQrcPayload, String> {
    if bytes.len() > 4 * 1024 * 1024 { return Err("File exceeds 4 MiB".into()); }
    let decrypted = decrypt_qrc_bytes(&bytes)?;
    let content = extract_qrc_lyric_content(&decrypted);
    let (title, artist, album) = extract_qrc_meta_tags(&content);
    let (line_count, is_verbatim) = if looks_like_qrc(&content) {
        let lines = parse_qrc_content(&content);
        let has_words = lines.iter().any(|l| !l.words.is_empty());
        (lines.len(), has_words)
    } else {
        let parsed = parse_lrc(&content);
        let is_v = matches!(parsed.lyric_type, Some(LyricType::Verbatim));
        (parsed.lines.len(), is_v)
    };
    if line_count == 0 {
        return Err("QRC 解密后未发现有效歌词行，请确认该文件为有效的 QQ 音乐 QRC 歌词".to_string());
    }
    Ok(DecryptedQrcPayload {
        content,
        title,
        artist,
        album,
        line_count,
        is_verbatim,
    })
}

#[tauri::command]
pub async fn import_local_lrc(
    app: AppHandle,
    state: State<'_, AppState>,
    raw_content: String,
    title: String,
    artist: String,
) -> Result<LoadedSong, String> {
    if raw_content.len() > 4 * 1024 * 1024 { return Err("File exceeds 4 MiB".into()); }
    let settings = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let lyrics_dir = PathBuf::from(&settings.lyrics_dir);
    let snap = state.player.snapshot_light();

    // Auto-decrypt hex-encoded QRC and unwrap `<QrcInfos ... LyricContent="..."/>` XML if pasted directly
    let trimmed_raw = raw_content.trim();
    let unwrapped = if trimmed_raw.len() >= 32
        && trimmed_raw.len() % 2 == 0
        && trimmed_raw.bytes().all(|b| b.is_ascii_hexdigit())
    {
        match decrypt_qrc_hex(trimmed_raw) {
            Ok(dec) => extract_qrc_lyric_content(&dec),
            Err(_) => raw_content.clone(),
        }
    } else if trimmed_raw.contains("LyricContent=") {
        extract_qrc_lyric_content(trimmed_raw)
    } else {
        raw_content.clone()
    };

    let (mut lines, lyric_type, source_name) = if looks_like_qrc(&unwrapped) {
        let parsed_qrc = parse_qrc_content(&unwrapped);
        let is_verbatim = parsed_qrc.iter().any(|l| !l.words.is_empty());
        (
            parsed_qrc,
            if is_verbatim {
                LyricType::Verbatim
            } else {
                LyricType::Line
            },
            "local-qrc".to_string(),
        )
    } else {
        let parsed = parse_lrc(&unwrapped);
        (
            parsed.lines,
            parsed.lyric_type.unwrap_or(LyricType::Line),
            "local-import".to_string(),
        )
    };

    if lines.is_empty() {
        return Err("未能从导入内容中解析出任何歌词行".to_string());
    }

    if settings.auto_generate_ruby && detect_song_language(&lines) == DetectedLanguage::Japanese {
        crate::annotator::init_annotator_async().await;
    }

    let custom_readings = load_custom_readings(&lyrics_dir);
    let _ = annotate_song_lines(
        &mut lines,
        &custom_readings,
        false,
        settings.auto_generate_ruby,
        settings.auto_generate_romaji,
        false,
    );

    let final_title = if title.trim().is_empty() {
        snap.title.clone()
    } else {
        title.trim().to_string()
    };
    let final_artist = if artist.trim().is_empty() {
        snap.artist.clone()
    } else {
        artist.trim().to_string()
    };

    let folder_name = sanitize_folder_name(&final_artist, &final_title);
    let mut meta = SongMeta {
        title: final_title,
        artist: final_artist,
        album: snap.album,
        duration_ms: snap.duration_ms,
        source: source_name,
        source_id: None,
        offset_ms: 0,
        lyric_type,
        folder_name,
        song_number: None,
        updated_at: Utc::now().to_rfc3339(),
        cover_url: None,
    };

    mark_internal_write(&state);
    let folder = save_song_bundle(&lyrics_dir, &mut meta, &lines)?;
    mark_internal_write(&state);
    let loaded = load_song_from_folder(&folder)?;
    broadcast_library_and_song(&app, &state, Some(loaded.clone()));
    Ok(loaded)
}

/// Auto-load or auto-fetch lyrics when the monitored player switches to a new track.
/// Guarded by `generation` so slow in-flight network fetches from a previously skipped song
/// can NEVER overwrite the currently playing song!
pub async fn handle_track_changed(
    app: &AppHandle,
    generation: u64,
    source_app_id: String,
    title: String,
    artist: String,
    album: String,
    duration_ms: u64,
) {
    let state = app.state::<AppState>();
    let is_current = || state.track_generation.load(Ordering::SeqCst) == generation;
    let settings = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let lyrics_dir = PathBuf::from(&settings.lyrics_dir);

    // 1. Always check local library first (user/AI edits take highest priority!)
    if let Some(folder) = find_local_song_folder(&lyrics_dir, &artist, &title) {
        if let Ok(loaded) = load_song_from_folder(&folder) {
            if !is_current() {
                return;
            }
            *state.fetch_status.lock().unwrap_or_else(|e| e.into_inner()) = "ready".to_string();
            let _ = app.emit("song-status", "ready");
            broadcast_song_only(app, &state, Some(loaded));
            return;
        }
    }

    if !is_current() {
        return;
    }

    // 2. Clear previous song's lyrics immediately so old lyrics NEVER keep playing on the new track!
    *state.current_song.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let _ = app.emit("song-loaded", &Option::<LoadedSong>::None);
    *state.fetch_status.lock().unwrap_or_else(|e| e.into_inner()) = "loading".to_string();
    let _ = app.emit("song-status", "loading");

    let outcome = sources::auto_fetch_best_with_options(
        &state.http,
        &title,
        &artist,
        &album,
        duration_ms,
        &source_app_id,
        &settings.preferred_lyric_source,
    )
    .await;
    append_search_log(&state.data_root, &outcome.diagnostic_log);

    if !is_current() {
        return;
    }

    match outcome.result {
        Ok(mut fetched) => {
            if settings.auto_generate_ruby
                && detect_song_language(&fetched.lines) == DetectedLanguage::Japanese
            {
                crate::annotator::init_annotator_async().await;
            }
            let custom_readings = load_custom_readings(&lyrics_dir);
            // Run CPU-bound Lindera/JMdict annotation off the async worker thread
            let lines_in = std::mem::take(&mut fetched.lines);
            let auto_ruby = settings.auto_generate_ruby;
            let auto_roma = settings.auto_generate_romaji;
            let annotated_lines = tokio::task::spawn_blocking(move || {
                let mut l = lines_in;
                let _ = annotate_song_lines(&mut l, &custom_readings, false, auto_ruby, auto_roma, false);
                l
            })
            .await
            .unwrap_or_default();
            fetched.lines = annotated_lines;

            let folder_name = sanitize_folder_name(&artist, &title);
            let mut meta = SongMeta {
                title: title.clone(),
                artist: artist.clone(),
                album: if album.is_empty() {
                    fetched.album
                } else {
                    album
                },
                duration_ms: if duration_ms > 0 {
                    duration_ms
                } else {
                    fetched.duration_ms
                },
                source: fetched.source,
                source_id: Some(fetched.source_id),
                offset_ms: 0,
                lyric_type: fetched.lyric_type,
                folder_name,
                song_number: None,
                updated_at: Utc::now().to_rfc3339(),
                cover_url: fetched.cover_url,
            };

            mark_internal_write(&state);
            let saved = save_song_bundle(&lyrics_dir, &mut meta, &fetched.lines)
                .and_then(|folder| load_song_from_folder(&folder));
            mark_internal_write(&state);

            if !is_current() {
                return;
            }

            match saved {
                Ok(loaded) => {
                    *state.fetch_status.lock().unwrap_or_else(|e| e.into_inner()) = "ready".to_string();
                    let _ = app.emit("song-status", "ready");
                    broadcast_library_and_song(app, &state, Some(loaded));
                }
                Err(err) => {
                    let msg = format!("error: {err}");
                    *state.fetch_status.lock().unwrap_or_else(|e| e.into_inner()) = msg.clone();
                    let _ = app.emit("song-status", msg);
                    broadcast_song_only(app, &state, None);
                }
            }
        }
        Err(_) => {
            *state.fetch_status.lock().unwrap_or_else(|e| e.into_inner()) = "not_found".to_string();
            let _ = app.emit("song-status", "not_found");
            broadcast_song_only(app, &state, None);
        }
    }
}
