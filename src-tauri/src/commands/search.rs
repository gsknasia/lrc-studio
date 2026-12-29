use std::path::PathBuf;
use std::sync::atomic::Ordering;

use chrono::Utc;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::annotator::{annotate_song_lines, detect_song_language, DetectedLanguage};
use crate::commands::{
    broadcast_library_and_song, broadcast_song_only, mark_internal_write, AppState,
};
use crate::model::lrc::{
    classify_lyric_quality, extract_lrc_offset_ms, merge_companion_lines, parse_companion_lrc,
    parse_lrc, LyricQualityIssue,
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

// Some CDN responses are displayable in WebView2 but cannot be read by canvas.
// Only accept the two catalog thumbnail formats, never arbitrary image URLs.
fn sample_url(raw: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(raw).ok()?;
    if url.scheme() != "https" || url.port().is_some() || !url.username().is_empty()
        || url.password().is_some() || url.fragment().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    if host == "y.gtimg.cn" {
        let id = url.path().strip_prefix("/music/photo_new/T002R300x300M000")?
            .strip_suffix(".jpg")?;
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) || url.query().is_some() {
            return None;
        }
    } else {
        let server = host.strip_suffix(".music.126.net")?.strip_prefix('p')?;
        if server.is_empty() || !server.bytes().all(|b| b.is_ascii_digit())
            || !url.path().ends_with(".jpg") || url.query() != Some("param=64y64")
        {
            return None;
        }
    }
    Some(url)
}

#[tauri::command]
pub async fn cover_sample(url: String) -> Option<String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use reqwest::Client;
    use std::{sync::OnceLock, time::Duration};
    static HTTP: OnceLock<Option<Client>> = OnceLock::new();
    const LIMIT: usize = 512 * 1024;
    let url = sample_url(&url)?;
    let http = HTTP.get_or_init(|| Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(4))
        .build().ok()).as_ref()?;
    let mut response = http.get(url).send().await.ok()?;
    if !response.status().is_success() || response.content_length().unwrap_or(0) > LIMIT as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > LIMIT { return None; }
        bytes.extend_from_slice(&chunk);
    }
    if !bytes.starts_with(&[0xff, 0xd8, 0xff]) { return None; }
    Some(format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes)))
}

#[test]
fn only_catalog_thumbnails_can_be_sampled() {
    assert!(sample_url("https://p2.music.126.net/abc/123.jpg?param=64y64").is_some());
    assert!(sample_url("https://y.gtimg.cn/music/photo_new/T002R300x300M000abc.jpg").is_some());
    for bad in [
        "https://example.org/abc.jpg?param=64y64",
        "https://p2.music.126.net/abc.jpg?param=1600y1600",
        "https://p2.music.126.net.example.org/abc.jpg?param=64y64",
        "http://p2.music.126.net/abc.jpg?param=64y64",
        "https://y.gtimg.cn/other.jpg",
    ] {
        assert!(sample_url(bad).is_none());
    }
}

#[tauri::command]
pub async fn resolve_album_cover(
    state: State<'_, AppState>,
    source: String,
    title: String,
    artist: String,
    album: String,
    app_id: String,
    has_thumbnail: Option<bool>,
) -> Result<Vec<String>, String> {
    let snap = state.player.snapshot_light();
    let clean_album = album.trim();
    if !snap.connected
        || snap.app_id != app_id
        || snap.title != title
        || snap.artist != artist
        || title.trim().is_empty()
        || artist.trim().is_empty()
    {
        return Ok(Vec::new());
    }
    // Lyric metadata can change when the user switches providers. Only the
    // player identifies the release. Never derive it from a manual lyric edit.
    if snap.album != album {
        return Ok(Vec::new());
    }
    let mut queries = vec![format!("{title} {artist}")];
    // Lyrics already handle featured artists and translated titles. Use the
    // same cleaned queries when the literal SMTC credits return no artwork.
    for q in sources::build_smart_queries(&title, &artist, clean_album) {
        if !queries.contains(&q) { queries.push(q); }
        if queries.len() == 3 { break; }
    }
    let order: [&str; 2] = match source.as_str() {
        "qqmusic" => ["qqmusic", "netease"],
        "netease" => ["netease", "qqmusic"],
        _ => return Ok(Vec::new()),
    };
    let effective_dur = snap.duration_ms;
    for catalog in order {
        for query in &queries {
            let results = match catalog {
                "qqmusic" => sources::qqmusic::search(
                    &state.http, query, &title, &artist, clean_album, effective_dur,
                ).await,
                "netease" => sources::netease::search(
                    &state.http, query, &title, &artist, clean_album, effective_dur,
                ).await,
                _ => continue,
            };
            // Starting a lyric load advances the generation for the same song.
            // Validate the actual recording before returning or trying another source.
            if !state.player.still_playing_track(&app_id, &title, &artist, &snap.album) {
                return Ok(Vec::new());
            }
            let Ok(list) = &results else { break };
            let covers = if !clean_album.is_empty() {
                crate::matching::decision::album_cover(
                    list, catalog, &title, &artist, clean_album, effective_dur,
                )
                .into_iter()
                .collect()
            } else if !has_thumbnail.unwrap_or(false) {
                crate::matching::decision::track_cover_without_album(
                    list, catalog, &title, &artist, effective_dur,
                ).into_iter().collect()
            } else {
                // SMTC omitted AlbumTitle (common on NetEase): return all matching release covers
                // so the frontend can pick the exact release visually matching the SMTC thumbnail.
                crate::matching::decision::track_cover_candidates_without_album(
                    list, catalog, &title, &artist, effective_dur,
                )
            };
            if !covers.is_empty() {
                return Ok(covers);
            }
        }
    }
    Ok(Vec::new())
}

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
    mark_internal_write(&state);
    let folder = save_bundle(
        &lyrics_dir,
        &mut meta,
        &fetched.lines,
        SaveMode::Search {
            trans: replace_trans.unwrap_or_default(),
            roma: replace_roma.unwrap_or_default(),
            ruby: replace_ruby.unwrap_or_default(),
            current: &current,
        },
    )?;
    mark_internal_write(&state);
    let loaded = load_song_from_folder(&folder)?;
    if !current() {
        return Err("Track changed".into());
    }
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
    if bytes.len() > 4 * 1024 * 1024 {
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
        let parsed = parse_lrc(&content);
        let is_v = matches!(parsed.lyric_type, Some(LyricType::Verbatim));
        let cnt = parsed.lines.len().max(parse_companion_lrc(&content).len());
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
    allow_partial: bool,
) -> Result<(bool, bool), String> {
    let mut warnings = Vec::new();
    let mut merge = |raw: Option<&str>, translation: bool| -> Result<bool, String> {
        let Some(raw) = raw.filter(|s| !s.trim().is_empty()) else {
            return Ok(false);
        };
        let pairs = parse_companion_qrc_or_lrc(raw);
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

fn parse_companion_qrc_or_lrc(raw: &str) -> Vec<(u64, String)> {
    let content = unwrap_qrc_or_text(raw);
    let pairs = if looks_like_qrc(&content) {
        parse_qrc_content(&content)
            .into_iter()
            .map(|l| (l.start_ms, l.text))
            .collect::<Vec<_>>()
    } else {
        parse_companion_lrc(&content)
    };
    pairs
        .into_iter()
        .map(|(ts, t)| (ts, sanitize_qq_qrc_text(&t)))
        .filter(|(_, t)| !t.is_empty() && t != "//")
        .collect()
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
    if raw_content.len() > 4 * 1024 * 1024 {
        return Err("File exceeds 4 MiB".into());
    }
    if let Some(ref r) = raw_roma {
        if r.len() > 4 * 1024 * 1024 {
            return Err("Romaji file exceeds 4 MiB".into());
        }
    }
    if let Some(ref tr) = raw_trans {
        if tr.len() > 4 * 1024 * 1024 {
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

    let (mut lines, lyric_type, source_name, imported_offset_ms) = if looks_like_qrc(&unwrapped) {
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
        )
    } else {
        let parsed = parse_lrc(&unwrapped);
        (
            parsed.lines,
            parsed.lyric_type.unwrap_or(LyricType::Line),
            "local-import".to_string(),
            parsed.offset_ms,
        )
    };

    if lines.is_empty() {
        return Err("未能从导入内容中解析出任何歌词行".to_string());
    }

    let (trans, roma) = merge_imports(
        &mut lines,
        raw_trans.as_deref(),
        raw_roma.as_deref(),
        allow_partial.unwrap_or(false),
    )?;

    if settings.auto_generate_ruby && detect_song_language(&lines) == DetectedLanguage::Japanese {
        crate::annotator::init_annotator_async().await;
    }

    let custom_readings = load_custom_readings(&lyrics_dir);
    let _ = annotate_song_lines(
        &mut lines,
        &custom_readings,
        false,
        settings.auto_generate_ruby,
        settings.auto_generate_romaji && !roma,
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
        offset_ms: imported_offset_ms.unwrap_or_default(),
        embedded_offset_ms: imported_offset_ms,
        lyric_type,
        folder_name,
        song_number: None,
        updated_at: Utc::now().to_rfc3339(),
        cover_url: None,
        no_lyrics: false,
    };

    mark_internal_write(&state);
    let folder = save_bundle(
        &lyrics_dir,
        &mut meta,
        &lines,
        SaveMode::Import { trans, roma },
    )?;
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

    // 1. Always check local library first (user/AI edits take highest priority!)
    let local = load_local_recording(&lyrics_dir, &artist, &title, &album, duration_ms);
    if !is_current() {
        return;
    }
    match local {
        Ok(Some(loaded)) => {
            *state.fetch_status.lock().unwrap_or_else(|e| e.into_inner()) = "ready".into();
            let _ = app.emit("song-status", "ready");
            broadcast_song_only(app, &state, Some(loaded));
            return;
        }
        Err(err) => {
            append_search_log(
                &state.data_root,
                &format!("Local match rejected: {artist:?} / {title:?}: {err}"),
            );
            broadcast_song_only(app, &state, None);
            let msg = format!("error: {err}");
            *state.fetch_status.lock().unwrap_or_else(|e| e.into_inner()) = msg.clone();
            let _ = app.emit("song-status", msg);
            return;
        }
        Ok(None) => {}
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
            // Only automatic results carry the original catalog album here.
            // A manual import can relabel a different release with playback metadata.
            if is_current() && !album.trim().is_empty()
                && fetched.album.trim().eq_ignore_ascii_case(album.trim())
                && fetched.title.trim().eq_ignore_ascii_case(title.trim())
                && crate::matching::artist::same_artist(&artist, &fetched.artist)
            {
                if let Some(url) = fetched.cover_url.as_deref().filter(|url| !url.is_empty()) {
                    let _ = app.emit_to("main", "auto-cover", (&source_app_id, &title, &artist, &album, url));
                }
            }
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
                        *state.fetch_status.lock().unwrap_or_else(|e| e.into_inner()) = msg.clone();
                        let _ = app.emit("song-status", msg);
                    }
                    return;
                }
            };

            let folder_name = sanitize_folder_name(&artist, &title);
            let mut meta = SongMeta {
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
            mark_internal_write(&state);
            let saved = save_bundle(
                &lyrics_dir,
                &mut meta,
                &fetched.lines,
                SaveMode::Auto(&is_current),
            )
            .and_then(|folder| load_song_from_folder(&folder));
            mark_internal_write(&state);

            if !is_current() {
                return;
            }

            match saved {
                Ok(loaded) => {
                    *state.fetch_status.lock().unwrap_or_else(|e| e.into_inner()) =
                        "ready".to_string();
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

#[cfg(test)]
mod import_tests {
    use super::*;

    #[test]
    fn refuses_unmatched_or_empty_even_if_partial_allowed() {
        for raw in ["invalid", "[00:01.151]miss"] {
            let mut lines = parse_lrc("[00:01.000]one").lines;
            assert_eq!(
                merge_imports(&mut lines, Some(raw), None, true).unwrap_err(),
                "NO_MATCH:trans.lrc"
            );
        }
    }

    #[test]
    fn requires_confirmation_for_low_coverage() {
        let raw = Some("[00:01.000]one\n[00:10.000]two");
        for allowed in [false, true] {
            let mut lines = parse_lrc("[00:01.000]text").lines;
            let result = merge_imports(&mut lines, None, raw, allowed);
            if allowed {
                assert_eq!(result.unwrap(), (false, true));
            } else {
                assert_eq!(result.unwrap_err(), "PARTIAL:roma.lrc 1/2");
            }
        }
    }
}
