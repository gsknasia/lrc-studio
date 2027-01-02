use crate::annotator::{annotate_song_lines, detect_song_language, DetectedLanguage};
use crate::commands::wait_while_current;
use crate::commands::{
    emit_main, mark_internal_write, publish_selection, refresh_library, AppState,
};
use crate::model::{LoadedSong, SongMeta};
use crate::sources;
use crate::storage::{
    append_search_log, load_custom_readings, load_local_recording, load_song_from_folder,
    sanitize_folder_name, save_bundle, SaveMode,
};
use chrono::Utc;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager};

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
    let is_current = || {
        if state.track_generation.load(Ordering::SeqCst) != generation {
            return false;
        }
        if state
            .player
            .still_playing_track(&source_app_id, &title, &artist, &album)
        {
            return true;
        }
        // Allow a retry if the player returns to A before B settles.
        let mut last = state
            .last_loaded_track_key
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if state.track_generation.load(Ordering::SeqCst) == generation {
            *last = Default::default();
        }
        false
    };
    let settings = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let lyrics_dir = PathBuf::from(&settings.lyrics_dir);

    // 1. Always check local library first (user/AI edits take highest priority!) off async workers.
    let dir_local = lyrics_dir.clone();
    let artist_local = artist.clone();
    let title_local = title.clone();
    let album_local = album.clone();
    let local = tokio::task::spawn_blocking(move || {
        load_local_recording(
            &dir_local,
            &artist_local,
            &title_local,
            &album_local,
            duration_ms,
        )
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|res| res);
    if !is_current() {
        return;
    }
    match local {
        Ok(Some(loaded)) => {
            let _ = publish_selection(app, &state, generation, "ready", Some(loaded), false);
            return;
        }
        Err(err) => {
            let root_log = state.data_root.clone();
            let msg_log = format!("Local match rejected: {artist:?} / {title:?}: {err}");
            let _ =
                tokio::task::spawn_blocking(move || append_search_log(&root_log, &msg_log)).await;
            let _ = publish_selection(
                app,
                &state,
                generation,
                &format!("error: {err}"),
                None,
                false,
            );
            return;
        }
        Ok(None) => {}
    }

    // 2. Clear previous song's lyrics immediately so old lyrics NEVER keep playing on the new track!
    if publish_selection(app, &state, generation, "loading", None, false).is_err() {
        return;
    }

    let Some(outcome) = wait_while_current(
        sources::auto_fetch_best_with_options(
            &state.http,
            &title,
            &artist,
            &album,
            duration_ms,
            &source_app_id,
            &settings.preferred_lyric_source,
        ),
        &is_current,
    )
    .await
    else {
        return;
    };
    let root_log = state.data_root.clone();
    let diag_log = outcome.diagnostic_log;
    tokio::task::spawn_blocking(move || append_search_log(&root_log, &diag_log));

    if !is_current() {
        return;
    }

    match outcome.result {
        Ok(mut fetched) => {
            // Only automatic results carry the original catalog album here.
            // A manual import can relabel a different release with playback metadata.
            let album_norm = crate::matching::normalize::normalize_album_key(&album);
            let title_norm = crate::matching::normalize::normalize_key(
                &crate::matching::normalize::clean_title_for_search(&title),
            );
            if is_current()
                && !album_norm.is_empty()
                && !title_norm.is_empty()
                && crate::matching::normalize::normalize_album_key(&fetched.album) == album_norm
                && crate::matching::normalize::normalize_key(
                    &crate::matching::normalize::clean_title_for_search(&fetched.title),
                ) == title_norm
                && crate::matching::artist::same_artist(&artist, &fetched.artist)
            {
                if let Some(url) = fetched.cover_url.as_deref().and_then(crate::sources::safe_cover_url) {
                    emit_main(
                        app,
                        "auto-cover",
                        (&source_app_id, &title, &artist, &album, url),
                    );
                }
            }
            if (settings.auto_generate_ruby || settings.auto_generate_romaji)
                && detect_song_language(&fetched.lines) == DetectedLanguage::Japanese
            {
                crate::annotator::init_annotator_async().await;
                if !is_current() {
                    return;
                }
            }
            // Load custom readings & run CPU-bound Lindera/JMdict annotation off async worker thread
            let lines_in = std::mem::take(&mut fetched.lines);
            let dir_ann = lyrics_dir.clone();
            let auto_ruby = settings.auto_generate_ruby;
            let auto_roma = settings.auto_generate_romaji;
            let annotated_lines = tokio::task::spawn_blocking(move || {
                let custom_readings = load_custom_readings(&dir_ann);
                let mut l = lines_in;
                let _ = annotate_song_lines(
                    &mut l,
                    &custom_readings,
                    false,
                    auto_ruby,
                    auto_roma,
                    false,
                );
                l
            })
            .await;
            fetched.lines = match annotated_lines {
                Ok(lines) => lines,
                Err(err) => {
                    if is_current() {
                        let msg = format!("error: annotation failed: {err}");
                        let _ = publish_selection(app, &state, generation, &msg, None, false);
                    }
                    return;
                }
            };

            let folder_name = sanitize_folder_name(&artist, &title);
            let meta = SongMeta {
                title: title.clone(),
                artist: artist.clone(),
                album: if album.is_empty() {
                    fetched.album
                } else {
                    album.clone()
                },
                duration_ms: if duration_ms > 0 {
                    duration_ms
                } else {
                    fetched.duration_ms
                },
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

            if !is_current() {
                return;
            }
            let expected_lyrics_dir = settings.lyrics_dir.clone();
            let app_bg = app.clone();
            let app_id_bg = source_app_id.clone();
            let title_bg = title.clone();
            let artist_bg = artist.clone();
            let album_bg = album.clone();
            let lines_bg = fetched.lines;
            let saved = tokio::task::spawn_blocking(move || -> Result<LoadedSong, String> {
                let st = app_bg.state::<AppState>();
                let bg_current = || {
                    st.track_generation.load(Ordering::SeqCst) == generation
                        && st
                            .settings
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .lyrics_dir
                            == expected_lyrics_dir
                        && st
                            .player
                            .still_playing_track(&app_id_bg, &title_bg, &artist_bg, &album_bg)
                };
                if !bg_current() {
                    return Err("Track changed".into());
                }
                let mut meta_bg = meta;
                mark_internal_write(&st);
                let out = save_bundle(
                    &lyrics_dir,
                    &mut meta_bg,
                    &lines_bg,
                    SaveMode::Auto(&bg_current),
                )
                .and_then(|folder| load_song_from_folder(&folder));
                mark_internal_write(&st);
                out
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|res| res);

            if !is_current() {
                return;
            }

            match saved {
                Ok(loaded) => {
                    if publish_selection(app, &state, generation, "ready", Some(loaded), false)
                        .is_ok()
                    {
                        refresh_library(app);
                    }
                }
                Err(err) => {
                    let _ = publish_selection(
                        app,
                        &state,
                        generation,
                        &format!("error: {err}"),
                        None,
                        false,
                    );
                }
            }
        }
        Err(_) => {
            let status = outcome
                .failure_kind
                .unwrap_or(sources::FetchFailureKind::NotFound)
                .as_status();
            let _ = publish_selection(app, &state, generation, status, None, false);
        }
    }
}
