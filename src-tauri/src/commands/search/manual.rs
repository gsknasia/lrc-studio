use super::annotate_off_thread;
use crate::annotator::{detect_song_language, DetectedLanguage};
use crate::commands::{mark_internal_write, publish_selection, refresh_library, AppState};
use crate::model::lrc::{classify_lyric_quality, LyricQualityIssue};
use crate::model::{LoadedSong, LyricType, SearchCandidate, SongMeta};
use crate::sources;
use crate::storage::{load_song_from_folder, sanitize_folder_name, save_bundle, SaveMode};
use chrono::Utc;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager, State};

#[tauri::command]
pub async fn search_lyrics_online(
    state: State<'_, AppState>,
    query: String,
) -> Result<Vec<SearchCandidate>, String> {
    let snap = state.player.snapshot_light();
    let (expected_title, expected_artist, expected_album, expected_duration_ms) =
        sources::manual_query_expected_meta(
            &query,
            snap.connected,
            &snap.title,
            &snap.artist,
            &snap.album,
            snap.duration_ms,
        );
    sources::search_all(
        &state.http,
        &query,
        &expected_title,
        &expected_artist,
        &expected_album,
        expected_duration_ms,
    )
    .await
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

fn candidate_playing_mismatch(
    cand: &SearchCandidate,
    snap: &crate::player::LightPlayerSnapshot,
) -> Option<&'static str> {
    if !snap.connected || snap.title.trim().is_empty() {
        return None;
    }
    crate::matching::gate::manual_bind_mismatch(
        &snap.title,
        &snap.artist,
        &snap.album,
        snap.duration_ms,
        cand,
    )
}

#[tauri::command]
pub async fn apply_search_candidate(
    app: AppHandle,
    state: State<'_, AppState>,
    candidate: SearchCandidate,
    bind_to_current_track: bool,
    force_bind: Option<bool>,
    expected_track: Option<crate::player::RecordingKey>,
    replace_trans: Option<bool>,
    replace_roma: Option<bool>,
    replace_ruby: Option<bool>,
) -> Result<LoadedSong, String> {
    let generation = state.track_generation.load(Ordering::SeqCst);
    let snap = state.player.snapshot_light();
    if bind_to_current_track
        && expected_track.as_ref() != Some(&crate::player::RecordingKey::from(&snap))
    {
        return Err("Track changed".into());
    }
    if bind_to_current_track && !force_bind.unwrap_or(false) {
        if let Some(reason) = candidate_playing_mismatch(&candidate, &snap) {
            let label = if snap.artist.trim().is_empty() {
                snap.title.clone()
            } else {
                format!("{} — {}", snap.title, snap.artist)
            };
            return Err(format!(
                "MISMATCH_TARGET:{}",
                serde_json::json!({
                    "playing": label,
                    "reason": reason,
                    "playing_album": snap.album,
                    "candidate_album": candidate.album,
                    "playing_duration_ms": snap.duration_ms,
                    "candidate_duration_ms": candidate.duration_ms,
                })
            ));
        }
    }
    let original_dir = state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir.clone();
    let current = || {
        state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir == original_dir
            && (!bind_to_current_track || (state.track_generation.load(Ordering::SeqCst) == generation
                && state.player.still_playing_track(&snap.app_id, &snap.title, &snap.artist, &snap.album)))
    };
    if !current() {
        return Err("Track changed".into());
    }
    let mut fetched = crate::commands::wait_while_current(
        sources::fetch_candidate(&state.http, &candidate), &current
    ).await.ok_or("Track or library changed")??;
    if classify_lyric_quality(&fetched.lines, fetched.lyric_type.clone())
        == LyricQualityIssue::Empty
    {
        return Err("该歌词源仅包含无效元数据或为空，无法导入".to_string());
    }
    let settings = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let lyrics_dir = PathBuf::from(&settings.lyrics_dir);
    if !current() {
        return Err("Track changed".into());
    }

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

    if (settings.auto_generate_ruby || settings.auto_generate_romaji)
        && detect_song_language(&fetched.lines) == DetectedLanguage::Japanese
    {
        crate::annotator::init_annotator_async().await;
        if !current() {
            return Err("Track changed".into());
        }
    }

    fetched.lines = annotate_off_thread(
        fetched.lines,
        lyrics_dir.clone(),
        settings.auto_generate_ruby,
        settings.auto_generate_romaji,
    )
    .await?;

    let folder_name = sanitize_folder_name(&target_artist, &target_title);
    let meta = SongMeta {
        title: target_title,
        artist: target_artist,
        album: target_album,
        duration_ms: target_dur,
        source: fetched.source,
        source_id: Some(fetched.source_id),
        offset_ms: fetched.offset_ms.unwrap_or_default(),
        embedded_offset_ms: fetched.offset_ms,
        lyric_type: fetched.lyric_type,
        folder_name,
        song_number: None,
        updated_at: Utc::now().to_rfc3339(),
        cover_url: fetched.cover_url,
        no_lyrics: false,
    };

    if !current() {
        return Err("Track changed".into());
    }
    let expected_lyrics_dir = settings.lyrics_dir.clone();
    let app_bg = app.clone();
    let snap_app_id = snap.app_id.clone();
    let snap_title = snap.title.clone();
    let snap_artist = snap.artist.clone();
    let snap_album = snap.album.clone();
    let rep_trans = replace_trans.unwrap_or_default();
    let rep_roma = replace_roma.unwrap_or_default();
    let rep_ruby = replace_ruby.unwrap_or_default();
    let lines_bg = fetched.lines;
    let loaded = tokio::task::spawn_blocking(move || -> Result<LoadedSong, String> {
        let st = app_bg.state::<AppState>();
        let bg_current = || {
            st
                    .settings
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .lyrics_dir
                    == expected_lyrics_dir
                && (!bind_to_current_track || (st.track_generation.load(Ordering::SeqCst) == generation
                    && st.player.still_playing_track(&snap_app_id, &snap_title, &snap_artist, &snap_album)))
        };
        if !bg_current() {
            return Err("Track changed".into());
        }
        let mut meta_bg = meta;
        mark_internal_write(&st);
        let folder = save_bundle(
            &lyrics_dir,
            &mut meta_bg,
            &lines_bg,
            SaveMode::Search {
                trans: rep_trans,
                roma: rep_roma,
                ruby: rep_ruby,
                current: &bg_current,
            },
        )?;
        mark_internal_write(&st);
        load_song_from_folder(&folder)
    })
    .await
    .map_err(|e| e.to_string())??;
    refresh_library(&app);
    if current() && state.track_generation.load(Ordering::SeqCst) == generation
        && (bind_to_current_track || (!snap.connected && !state.player.snapshot_light().connected)) {
        // Persistence already succeeded. A concurrent switch only suppresses publication.
        let _ = publish_selection(
            &app,
            &state,
            generation,
            "ready",
            Some(loaded.clone()),
            true,
        );
    }
    Ok(loaded)
}
