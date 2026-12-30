use std::path::PathBuf;
use std::sync::atomic::Ordering;

use chrono::Utc;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::annotator::{annotate_song_lines, detect_song_language, DetectedLanguage};
use crate::commands::{
    publish_selection, refresh_library, mark_internal_write, AppState,
};
use crate::model::lrc::{
    classify_lyric_quality, extract_lrc_offset_ms, map_companion_pairs_offset,
    merge_companion_lines, parse_companion_lrc_checked, parse_lrc_checked, LyricQualityIssue,
    MAX_LYRIC_FILE_BYTES,
};
use crate::model::{LoadedSong, LyricType, SearchCandidate, SongMeta};
use crate::sources;
use crate::sources::qqmusic::{
    extract_qrc_lyric_content, extract_qrc_meta_tags, looks_like_qrc, parse_qrc_content,
    sanitize_qq_qrc_text,
};
use crate::sources::qrc_decrypt::{decrypt_qrc_bytes, decrypt_qrc_hex};
use crate::storage::{
    append_search_log, load_local_recording, load_custom_readings, load_song_from_folder,
    sanitize_folder_name, save_bundle, SaveMode,
};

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

fn candidate_matches_playing_track(
    cand: &SearchCandidate,
    snap: &crate::player::LightPlayerSnapshot,
) -> bool {
    if !snap.connected || snap.title.trim().is_empty() {
        return true;
    }
    let titles = [snap.title.clone()];
    let t_sim = crate::matching::gate::candidate_best_title_sim(&titles, cand);
    if t_sim < 0.55 {
        return false;
    }
    if !snap.artist.trim().is_empty()
        && crate::matching::artist::lead_agreement(&snap.artist, &cand.artist, &cand.artist_aliases)
            == Some(false)
    {
        return false;
    }
    if snap.duration_ms > 0
        && cand.duration_ms > 0
        && snap.duration_ms.abs_diff(cand.duration_ms) > 25_000
    {
        return false;
    }
    true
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
    if bind_to_current_track && expected_track.as_ref() != Some(&crate::player::RecordingKey::from(&snap)) {
        return Err("Track changed".into());
    }
    if bind_to_current_track
        && !force_bind.unwrap_or(false)
        && !candidate_matches_playing_track(&candidate, &snap)
    {
        let label = if snap.artist.trim().is_empty() {
            snap.title.clone()
        } else {
            format!("{} — {}", snap.title, snap.artist)
        };
        return Err(format!("MISMATCH_TARGET:{label}"));
    }
    let current = || {
        state.track_generation.load(Ordering::SeqCst) == generation
            && (!bind_to_current_track || state.player.still_playing_track(
                &snap.app_id, &snap.title, &snap.artist, &snap.album,
            ))
    };
    if !current() {
        return Err("Track changed".into());
    }
    let mut fetched = sources::fetch_candidate(&state.http, &candidate).await?;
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

    fetched.lines = annotate_off_thread(fetched.lines, lyrics_dir.clone(), settings.auto_generate_ruby,
        settings.auto_generate_romaji).await?;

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
            st.track_generation.load(Ordering::SeqCst) == generation
                && (!bind_to_current_track
                    || st.player.still_playing_track(
                        &snap_app_id,
                        &snap_title,
                        &snap_artist,
                        &snap_album,
                    ))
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
    if !current() {
        return Err("Track changed".into());
    }
    if bind_to_current_track || !snap.connected {
        publish_selection(&app, &state, generation, "ready", Some(loaded.clone()), true)?;
    }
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
#[tauri::command(async)]
pub fn decrypt_local_qrc(bytes: Vec<u8>) -> Result<DecryptedQrcPayload, String> {
    if bytes.len() > MAX_LYRIC_FILE_BYTES {
        return Err("File exceeds 4 MiB".into());
    }
    let decrypted = decrypt_qrc_bytes(&bytes)?;
    let content = extract_qrc_lyric_content(&decrypted);
    let (title, artist, album) = extract_qrc_meta_tags(&content);
    let (line_count, is_verbatim) = if looks_like_qrc(&content) {
        let lines = parse_qrc_content(&content);
        let has_words = lines.iter().any(|l| !l.words.is_empty());
        (lines.len(), has_words)
    } else {
        let parsed = parse_lrc_checked(&content)?;
        let is_v = matches!(parsed.lyric_type, Some(LyricType::Verbatim));
        let cnt = parsed
            .lines
            .len()
            .max(parse_companion_lrc_checked(&content)?.len());
        (cnt, is_v)
    };
    if line_count == 0 {
        return Err(
            "QRC 解密后未发现有效歌词行，请确认该文件为有效的 QQ 音乐 QRC 歌词".to_string(),
        );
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

fn unwrap_qrc_or_text(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 32
        && trimmed.len() % 2 == 0
        && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
    {
        match decrypt_qrc_hex(trimmed) {
            Ok(dec) => extract_qrc_lyric_content(&dec),
            Err(_) => raw.to_string(),
        }
    } else if trimmed.contains("LyricContent=") {
        extract_qrc_lyric_content(trimmed)
    } else {
        raw.to_string()
    }
}

fn merge_imports(
    lines: &mut [crate::model::LyricLine],
    raw_trans: Option<&str>,
    raw_roma: Option<&str>,
    target_offset: Option<i64>,
    allow_partial: bool,
) -> Result<(bool, bool), String> {
    let mut warnings = Vec::new();
    let mut merge = |raw: Option<&str>, translation: bool| -> Result<bool, String> {
        let Some(raw) = raw.filter(|s| !s.trim().is_empty()) else {
            return Ok(false);
        };
        let pairs = parse_companion_qrc_or_lrc(raw, target_offset)?;
        let label = if translation { "trans.lrc" } else { "roma.lrc" };
        let matched = merge_companion_lines(lines, &pairs, translation);
        if matched == 0 {
            return Err(format!("NO_MATCH:{label}"));
        }
        if matched * 5 < pairs.len() * 4 {
            warnings.push(format!("{label} {matched}/{}", pairs.len()));
        }
        Ok(true)
    };
    let trans = merge(raw_trans, true)?;
    let roma = merge(raw_roma, false)?;
    if !warnings.is_empty() && !allow_partial {
        return Err(format!("PARTIAL:{}", warnings.join(", ")));
    }

    Ok((trans, roma))
}

fn parse_companion_qrc_or_lrc(
    raw: &str,
    target_offset: Option<i64>,
) -> Result<Vec<(u64, String)>, String> {
    let content = unwrap_qrc_or_text(raw);
    let comp_offset = extract_lrc_offset_ms(&content).or_else(|| extract_lrc_offset_ms(raw));
    let pairs = if looks_like_qrc(&content) {
        parse_qrc_content(&content)
            .into_iter()
            .map(|l| (l.start_ms, l.text))
            .collect::<Vec<_>>()
    } else {
        parse_companion_lrc_checked(&content)?
    };
    let mapped = map_companion_pairs_offset(pairs, comp_offset, target_offset);
    Ok(mapped
        .into_iter()
        .map(|(ts, t)| (ts, sanitize_qq_qrc_text(&t)))
        .filter(|(_, t)| !t.is_empty() && t != "//")
        .collect())
}

#[tauri::command]
pub async fn import_local_lrc(
    app: AppHandle,
    state: State<'_, AppState>,
    raw_content: String,
    title: String,
    artist: String,
    raw_roma: Option<String>,
    raw_trans: Option<String>,
    allow_partial: Option<bool>,
) -> Result<LoadedSong, String> {
    let generation = state.track_generation.load(Ordering::SeqCst);
    if raw_content.len() > MAX_LYRIC_FILE_BYTES {
        return Err("File exceeds 4 MiB".into());
    }
    if let Some(ref r) = raw_roma {
        if r.len() > MAX_LYRIC_FILE_BYTES {
            return Err("Romaji file exceeds 4 MiB".into());
        }
    }
    if let Some(ref tr) = raw_trans {
        if tr.len() > MAX_LYRIC_FILE_BYTES {
            return Err("Translation file exceeds 4 MiB".into());
        }
    }
    let settings = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let lyrics_dir = PathBuf::from(&settings.lyrics_dir);
    let snap = state.player.snapshot_light();

    let unwrapped = unwrap_qrc_or_text(&raw_content);

    let (mut lines, lyric_type, source_name, imported_offset_ms, untimed_count) =
        if looks_like_qrc(&unwrapped) {
            let parsed_qrc = parse_qrc_content(&unwrapped);
            let is_verbatim = parsed_qrc.iter().any(|l| !l.words.is_empty());
            let off = extract_lrc_offset_ms(&unwrapped);
            let off = off.or_else(|| extract_lrc_offset_ms(&raw_content));
            (
                parsed_qrc,
                if is_verbatim {
                    LyricType::Verbatim
                } else {
                    LyricType::Line
                },
                "local-qrc".to_string(),
                off,
                0usize,
            )
        } else {
            let parsed = parse_lrc_checked(&unwrapped)?;
            let untimed = parsed.untimed_lines.len();
            (
                parsed.lines,
                parsed.lyric_type.unwrap_or(LyricType::Line),
                "local-import".to_string(),
                parsed.offset_ms,
                untimed,
            )
        };

    if lines.is_empty() {
        return Err("未能从导入内容中解析出任何歌词行".to_string());
    }

    let (trans, roma) = merge_imports(
        &mut lines,
        raw_trans.as_deref(),
        raw_roma.as_deref(),
        imported_offset_ms,
        allow_partial.unwrap_or(false),
    )?;

    if (settings.auto_generate_ruby || settings.auto_generate_romaji) && detect_song_language(&lines) == DetectedLanguage::Japanese {
        crate::annotator::init_annotator_async().await;
    }

    lines = annotate_off_thread(lines, lyrics_dir.clone(), settings.auto_generate_ruby,
        settings.auto_generate_romaji && !roma).await?;

    let final_title = if title.trim().is_empty() && snap.connected { snap.title.clone() } else { title.trim().to_owned() };
    if final_title.trim().is_empty() { return Err("Missing title".into()); }
    let same_title = snap.connected && final_title.trim().eq_ignore_ascii_case(snap.title.trim());
    let final_artist = if artist.trim().is_empty() && same_title { snap.artist.clone() } else { artist.trim().to_owned() };
    let same = same_title && final_artist.trim().eq_ignore_ascii_case(snap.artist.trim());
    let folder_name = sanitize_folder_name(&final_artist, &final_title);
    let meta = SongMeta {
        title: final_title,
        artist: final_artist,
        album: if same { snap.album.clone() } else { String::new() },
        duration_ms: if same { snap.duration_ms } else { 0 },
        source: source_name,
        source_id: None,
        offset_ms: imported_offset_ms.unwrap_or_default(),
        embedded_offset_ms: imported_offset_ms,
        lyric_type,
        folder_name,
        song_number: None,
        updated_at: Utc::now().to_rfc3339(),
        cover_url: None,
        no_lyrics: false,
    };

    let app_bg = app.clone();
    let expected_lyrics_dir = settings.lyrics_dir.clone();
    let mut loaded = tokio::task::spawn_blocking(move || -> Result<LoadedSong, String> {
        let st = app_bg.state::<AppState>();
        if st.track_generation.load(Ordering::SeqCst) != generation
            || st
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .lyrics_dir
                != expected_lyrics_dir
            || (same
                && !st.player.still_playing_track(
                    &snap.app_id,
                    &snap.title,
                    &snap.artist,
                    &snap.album,
                ))
        {
            return Err("Track or library changed".into());
        }
        let mut meta_bg = meta;
        mark_internal_write(&st);
        let folder = save_bundle(
            &lyrics_dir,
            &mut meta_bg,
            &lines,
            SaveMode::Import { trans, roma },
        )?;
        mark_internal_write(&st);
        load_song_from_folder(&folder)
    })
    .await
    .map_err(|e| e.to_string())??;
    if untimed_count > 0 {
        loaded.read_warnings.push(format!(
            "导入文件包含 {untimed_count} 行无时间戳文本，已忽略未打轴行"
        ));
    }
    refresh_library(&app);
    publish_selection(&app, &state, generation, "ready", Some(loaded.clone()), true)?;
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
    let is_current = || {
        if state.track_generation.load(Ordering::SeqCst) != generation {
            return false;
        }
        if state.player.still_playing_track(&source_app_id, &title, &artist, &album) {
            return true;
        }
        // Allow a retry if the player returns to A before B settles.
        let mut last = state.last_loaded_track_key.lock().unwrap_or_else(|e| e.into_inner());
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
        load_local_recording(&dir_local, &artist_local, &title_local, &album_local, duration_ms)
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
            let _ = tokio::task::spawn_blocking(move || append_search_log(&root_log, &msg_log)).await;
            let _ = publish_selection(app, &state, generation, &format!("error: {err}"), None, false);
            return;
        }
        Ok(None) => {}
    }

    // 2. Clear previous song's lyrics immediately so old lyrics NEVER keep playing on the new track!
    if publish_selection(app, &state, generation, "loading", None, false).is_err() { return; }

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
                if let Some(url) = fetched.cover_url.as_deref().filter(|url| !url.is_empty()) {
                    super::emit_main(app, "auto-cover", (&source_app_id, &title, &artist, &album, url));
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
                        && st.player.still_playing_track(
                            &app_id_bg,
                            &title_bg,
                            &artist_bg,
                            &album_bg,
                        )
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
                    if publish_selection(app, &state, generation, "ready", Some(loaded), false).is_ok() {
                        refresh_library(app);
                    }
                }
                Err(err) => {
                    let _ = publish_selection(app, &state, generation, &format!("error: {err}"), None, false);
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

#[cfg(test)]
mod import_tests {
    use super::*;

    #[test]
    fn refuses_unmatched_or_empty_even_if_partial_allowed() {
        for raw in ["invalid", "[00:01.151]miss"] {
            let mut lines = parse_lrc_checked("[00:01.000]one").unwrap().lines;
            assert_eq!(
                merge_imports(&mut lines, Some(raw), None, None, true).unwrap_err(),
                "NO_MATCH:trans.lrc"
            );
        }
    }

    #[test]
    fn requires_confirmation_for_low_coverage() {
        let raw = Some("[00:01.000]one\n[00:10.000]two");
        for allowed in [false, true] {
            let mut lines = parse_lrc_checked("[00:01.000]text").unwrap().lines;
            let result = merge_imports(&mut lines, None, raw, None, allowed);
            if allowed {
                assert_eq!(result.unwrap(), (false, true));
            } else {
                assert_eq!(result.unwrap_err(), "PARTIAL:roma.lrc 1/2");
            }
        }
    }

    #[test]
    fn import_companion_honors_independent_offset() {
        let mut lines = parse_lrc_checked("[offset:0]\n[00:10.000]Example").unwrap().lines;
        let trans = "[offset:500]\n[00:10.500]示例";
        let res = merge_imports(&mut lines, Some(trans), None, Some(0), false).unwrap();
        assert_eq!(res, (true, false));
        assert_eq!(lines[0].translation.as_deref(), Some("示例"));
    }
}

async fn annotate_off_thread(
    mut lines: Vec<crate::model::LyricLine>, dir: PathBuf, ruby: bool, roma: bool,
) -> Result<Vec<crate::model::LyricLine>, String> {
    tokio::task::spawn_blocking(move || {
        let readings = load_custom_readings(&dir);
        let _ = annotate_song_lines(&mut lines, &readings, false, ruby, roma, false);
        lines
    }).await.map_err(|e| e.to_string())
}
