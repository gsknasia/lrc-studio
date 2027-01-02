use super::annotate_off_thread;
use crate::annotator::{detect_song_language, DetectedLanguage};
use crate::commands::{mark_internal_write, publish_selection_if, refresh_library, AppState};
use crate::model::lrc::{
    extract_lrc_offset_ms, map_companion_pairs_offset, merge_companion_lines,
    parse_companion_lrc_checked, parse_lrc_checked, MAX_LYRIC_FILE_BYTES,
};
use crate::model::{LoadedSong, LyricType, SongMeta};
use crate::sources::qqmusic::{
    extract_qrc_lyric_content, extract_qrc_meta_tags, looks_like_qrc, parse_qrc_content_checked,
    sanitize_qq_qrc_text,
};
use crate::sources::qrc_decrypt::{decrypt_qrc_bytes, decrypt_qrc_hex};
use crate::storage::{load_song_from_folder, sanitize_folder_name, save_bundle, SaveMode};
use chrono::Utc;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager, State};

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
        let lines = parse_qrc_content_checked(&content)?;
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
        parse_qrc_content_checked(&content)?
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

#[derive(Debug, Clone, Serialize)]
pub struct ImportLocalResult {
    pub song: LoadedSong,
    pub published: bool,
}

fn import_album(same: bool, player_album: &str, imported_album: Option<String>) -> String {
    if same && !player_album.trim().is_empty() {
        player_album.to_owned()
    } else {
        imported_album.filter(|s| !s.trim().is_empty()).unwrap_or_default()
    }
}

fn same_import_context(
    initial_connected: bool,
    initial_key: &crate::player::RecordingKey,
    live_connected: bool,
    live_key: &crate::player::RecordingKey,
) -> bool {
    live_connected == initial_connected && live_key == initial_key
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
) -> Result<ImportLocalResult, String> {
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
    let (mut lines, lyric_type, source_name, imported_offset_ms, untimed_count, imported_album) =
        if looks_like_qrc(&unwrapped) {
            let parsed_qrc = parse_qrc_content_checked(&unwrapped)?;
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
                extract_qrc_meta_tags(&unwrapped).2,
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
                parsed.album,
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

    if (settings.auto_generate_ruby || settings.auto_generate_romaji)
        && detect_song_language(&lines) == DetectedLanguage::Japanese
    {
        crate::annotator::init_annotator_async().await;
    }

    lines = annotate_off_thread(
        lines,
        lyrics_dir.clone(),
        settings.auto_generate_ruby,
        settings.auto_generate_romaji && !roma,
    )
    .await?;

    let final_title = if title.trim().is_empty() && snap.connected {
        snap.title.clone()
    } else {
        title.trim().to_owned()
    };
    if final_title.trim().is_empty() {
        return Err("Missing title".into());
    }
    let same_title = snap.connected && final_title.trim().eq_ignore_ascii_case(snap.title.trim());
    let final_artist = if artist.trim().is_empty() && same_title {
        snap.artist.clone()
    } else {
        artist.trim().to_owned()
    };
    let same = same_title && final_artist.trim().eq_ignore_ascii_case(snap.artist.trim());
    let folder_name = sanitize_folder_name(&final_artist, &final_title);
    let meta = SongMeta {
        title: final_title,
        artist: final_artist,
        album: import_album(same, &snap.album, imported_album),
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
    let publish_dir = expected_lyrics_dir.clone();
    let publish_track = crate::player::RecordingKey::from(&snap);
    let publish_connected = snap.connected;
    let mut loaded = tokio::task::spawn_blocking(move || -> Result<LoadedSong, String> {
        let st = app_bg.state::<AppState>();
        let current = || {
            st
                    .settings
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .lyrics_dir
                    == expected_lyrics_dir
                && (!same || (st.track_generation.load(Ordering::SeqCst) == generation
                    && st.player.still_playing_track(&snap.app_id, &snap.title, &snap.artist, &snap.album)))
        };
        if !current() {
            return Err("Track or library changed".into());
        }
        let mut meta_bg = meta;
        mark_internal_write(&st);
        let folder = save_bundle(
            &lyrics_dir,
            &mut meta_bg,
            &lines,
            SaveMode::Import {
                trans,
                roma,
                current: &current,
            },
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
    // The imported song is durable even when the user changed the active track
    // while saving. Return whether we actually published; the frontend can
    // show an independent editor without falsely entering manual-playing mode.
    let published = publish_selection_if(&app, &state, generation, "ready", Some(loaded.clone()), true, || {
        let live = state.player.snapshot_light();
        state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir == publish_dir
            && same_import_context(publish_connected, &publish_track, live.connected, &crate::player::RecordingKey::from(&live))
    }).is_ok();
    Ok(ImportLocalResult { song: loaded, published })
}

#[cfg(test)]
mod import_tests {
    use super::*;

    #[test]
    fn imported_album_uses_current_release_only_for_the_active_recording() {
        assert_eq!(import_album(true, "Playing release", Some("File release".into())), "Playing release");
        assert_eq!(import_album(true, "", Some("File release".into())), "File release");
        assert_eq!(import_album(false, "Playing release", Some("File release".into())), "File release");
        assert_eq!(import_album(false, "Playing release", None), "");
        assert_eq!(parse_lrc_checked("\u{feff}[AL:File release]\n[00:01]test").unwrap().album.as_deref(), Some("File release"));
    }

    #[test]
    fn import_publication_checks_connection_even_when_key_is_unchanged() {
        let key = crate::player::RecordingKey { title: "same".into(), ..Default::default() };
        assert!(!same_import_context(false, &key, true, &key));
        assert!(!same_import_context(true, &key, false, &key));
        assert!(same_import_context(true, &key, true, &key));
        assert!(same_import_context(false, &key, false, &key));
        assert!(!same_import_context(true, &key, true, &Default::default()));
    }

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
        let mut lines = parse_lrc_checked("[offset:0]\n[00:10.000]Example")
            .unwrap()
            .lines;
        let trans = "[offset:500]\n[00:10.500]示例";
        let res = merge_imports(&mut lines, Some(trans), None, Some(0), false).unwrap();
        assert_eq!(res, (true, false));
        assert_eq!(lines[0].translation.as_deref(), Some("示例"));
    }
}
