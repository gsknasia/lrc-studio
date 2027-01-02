use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::annotator::korean::{contains_hangul, hangul_to_romaji};
use crate::annotator::romaji::contains_kanji;
use crate::annotator::{
    annotate_line, annotate_song_lines_with_options, detect_song_language, generate_line_romaji,
    DetectedLanguage,
};
use crate::commands::{
    load_target_song, mark_internal_write, reload_after_edit, resolve_target_folder, verify_folder_within_library,
    AppState,
};
use crate::model::{LoadedSong, RubySpan, RubyValidationStatus};
use crate::storage::{
    export_ai_translation_template, load_custom_readings, load_song_from_folder, read_optional,
    save_ruby_and_roma_files_checked, upsert_custom_reading,
    LYRIC_FILE, RUBY_FILE, ROMA_FILE,
};

fn contains_ruby_syntax_chars(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '{' | '}' | '|' | '\r' | '\n'))
}

/// A consistent pre-generation snapshot. Keep the writer locked through recovery,
/// raw file reads and parsing so no internal edit can interleave those operations.
struct AnnotationSnapshot {
    settings: crate::model::AppSettings,
    folder: PathBuf,
    song: LoadedSong,
    before: Vec<(PathBuf, Option<String>)>,
}

fn annotation_snapshot(state: &AppState, target: &Path) -> Result<AnnotationSnapshot, String> {
    let settings = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let folder = verify_folder_within_library(Path::new(&settings.lyrics_dir), target)?;
    let _guard = crate::storage::transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
    crate::storage::transaction::recover(&folder).map_err(|e| e.to_string())?;
    let before = [LYRIC_FILE, RUBY_FILE, ROMA_FILE].into_iter().map(|name| {
        let path = folder.join(name);
        let raw = read_optional(&path)?;
        Ok::<_, String>((path, raw))
    }).collect::<Result<Vec<_>, _>>()?;
    let song = crate::storage::load_song_locked(&folder)?;
    Ok(AnnotationSnapshot { settings, folder, song, before })
}

/// All disk writes and the final check happen on the blocking pool. The checked
/// storage helper compares all input/output files under the same writer lock
/// as the actual transaction, including concurrent single-line ruby edits.
fn commit_annotation(
    app: &AppHandle,
    snapshot: &AnnotationSnapshot,
    save_ruby: bool,
    save_roma: bool,
) -> Result<LoadedSong, String> {
    let state = app.state::<AppState>();
    let live_dir = state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir.clone();
    if live_dir != snapshot.settings.lyrics_dir {
        return Err("歌词库目录已变更，请重试".into());
    }
    let folder = verify_folder_within_library(Path::new(&live_dir), &snapshot.folder)?;
    mark_internal_write(&state);
    save_ruby_and_roma_files_checked(
        &folder, &snapshot.song.lines, save_ruby, save_roma, &snapshot.before,
    )?;
    reload_after_edit(app, &state, &folder)
}

#[tauri::command]
pub async fn regenerate_ruby(
    app: AppHandle,
    force_japanese: bool,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    // Resolve the selected song before the asynchronous model initialization.
    // Filesystem verification, parsing and generation are blocking work.
    let app_bg = app.clone();
    let mut snapshot = tokio::task::spawn_blocking(move || {
        let state = app_bg.state::<AppState>();
        let target = resolve_target_folder(&state, folder_path.as_deref())?;
        annotation_snapshot(&state, &target)
    }).await.map_err(|e| e.to_string())??;
    let detected = detect_song_language(&snapshot.song.lines);
    if !force_japanese && matches!(detected, DetectedLanguage::Chinese | DetectedLanguage::Other) {
        return Err("当前歌曲识别为中文或非日语歌曲，已跳过注音以防误标".into());
    }
    let korean = !force_japanese && detected == DetectedLanguage::Korean;
    if !korean {
        crate::annotator::init_annotator_async().await;
    }
    tokio::task::spawn_blocking(move || {
        let custom_readings = load_custom_readings(Path::new(&snapshot.settings.lyrics_dir));
        let sync_roma = korean || snapshot.settings.auto_generate_romaji
            || snapshot.song.lines.iter().any(|l| {
                l.romaji.as_deref().map(contains_kanji).unwrap_or(false)
            });
        annotate_song_lines_with_options(
            &mut snapshot.song.lines,
            &custom_readings,
            force_japanese && !korean,
            !korean,
            !korean,
            sync_roma,
            sync_roma,
        )?;
        commit_annotation(&app, &snapshot, !korean, sync_roma)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn regenerate_single_line_ruby(
    app: AppHandle,
    line_index: usize,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    // Resolve and capture the selected line before model initialization, without
    // performing filesystem I/O on the Tokio worker or parsing the song twice.
    let app_bg = app.clone();
    let (lyrics_dir, folder, original_line) = tokio::task::spawn_blocking(move || {
        let state = app_bg.state::<AppState>();
        let lyrics_dir = PathBuf::from(
            &state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir,
        );
        let target = resolve_target_folder(&state, folder_path.as_deref())?;
        let folder = verify_folder_within_library(&lyrics_dir, &target)?;
        let song = load_song_from_folder(&folder)?;
        let original_line = song.lines.get(line_index).ok_or("行号越界")?.clone();
        Ok::<_, String>((lyrics_dir, folder, original_line))
    }).await.map_err(|e| e.to_string())??;
    crate::annotator::init_annotator_async().await;

    tokio::task::spawn_blocking(move || {
        let custom_readings = load_custom_readings(&lyrics_dir);
        let rubies = annotate_line(&original_line.text, &custom_readings)?;
        let state = app.state::<AppState>();
        let live_dir = PathBuf::from(
            &state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir,
        );
        if live_dir != lyrics_dir {
            return Err("歌词库目录已变更，请重试".into());
        }
        let folder = verify_folder_within_library(&live_dir, &folder)?;
        mark_internal_write(&state);
        // Re-check the selected line while committing under the writer lock.
        crate::storage::edit_single_line_ruby(&folder, line_index, |line| {
            if line.start_ms != original_line.start_ms || line.text != original_line.text
                || line.rubies != original_line.rubies || line.ruby_status != original_line.ruby_status {
                return Err("原歌词或注音已变更，请重试单行修复".into());
            }
            line.rubies = rubies;
            line.ruby_status = if line.rubies.is_empty() { RubyValidationStatus::None } else { RubyValidationStatus::Verified };
            Ok(())
        })?;
        reload_after_edit(&app, &state, &folder)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn regenerate_romaji(
    app: AppHandle,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let app_bg = app.clone();
    let mut snapshot = tokio::task::spawn_blocking(move || {
        let state = app_bg.state::<AppState>();
        let target = resolve_target_folder(&state, folder_path.as_deref())?;
        annotation_snapshot(&state, &target)
    }).await.map_err(|e| e.to_string())??;

    let lang = detect_song_language(&snapshot.song.lines);
    let has_ruby = snapshot.song.lines.iter().any(|l| !l.rubies.is_empty());
    if !matches!(lang, DetectedLanguage::Korean | DetectedLanguage::Japanese) && !has_ruby {
        return Err("当前歌曲识别为中文或非日/韩语歌曲，无需生成罗马音".into());
    }

    let needs_transient_ruby = lang == DetectedLanguage::Japanese
        && snapshot.song.lines.iter().any(|l| {
            !l.text.trim().is_empty() && contains_kanji(&l.text)
                && (l.rubies.is_empty()
                    || !matches!(l.ruby_status, RubyValidationStatus::Verified))
        });
    if needs_transient_ruby {
        crate::annotator::init_annotator_async().await;
    }

    tokio::task::spawn_blocking(move || {
        let custom_readings = if needs_transient_ruby {
            load_custom_readings(Path::new(&snapshot.settings.lyrics_dir))
        } else {
            Default::default()
        };
        match lang {
            DetectedLanguage::Korean => {
                for line in &mut snapshot.song.lines {
                    if !line.text.trim().is_empty() && contains_hangul(&line.text) {
                        line.romaji = Some(hangul_to_romaji(&line.text));
                    }
                }
            }
            DetectedLanguage::Japanese => {
                for line in &mut snapshot.song.lines {
                    if line.text.trim().is_empty() {
                        continue;
                    }
                    let has_verified_ruby = !line.rubies.is_empty()
                        && matches!(line.ruby_status, RubyValidationStatus::Verified);
                    let rubies = if !has_verified_ruby && contains_kanji(&line.text) {
                        annotate_line(&line.text, &custom_readings)?
                    } else {
                        line.rubies.clone()
                    };
                    line.romaji = Some(generate_line_romaji(&line.text, &rubies));
                }
            }
            _ => {
                for line in &mut snapshot.song.lines {
                    if !line.text.trim().is_empty() {
                        line.romaji = Some(generate_line_romaji(&line.text, &line.rubies));
                    }
                }
            }
        }
        commit_annotation(&app, &snapshot, false, true)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command(async)]
pub fn update_ruby_span(
    app: AppHandle,
    state: State<'_, AppState>,
    line_index: usize,
    char_start: usize,
    char_end: usize,
    new_reading: String,
    save_to_global_dict: bool,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let trimmed_reading = new_reading.trim();
    if contains_ruby_syntax_chars(trimmed_reading) {
        return Err("注音读音不能包含 {、}、| 或换行符".to_string());
    }

    let (_, folder) = load_target_song(&state, folder_path.as_deref())?;
    let lyrics_dir = folder.parent().ok_or("Invalid lyrics directory")?;
    mark_internal_write(&state);
    let base = crate::storage::edit_single_line_ruby(&folder, line_index, |line| {
        let chars: Vec<char> = line.text.chars().collect();
        if char_start >= char_end || char_end > chars.len() { return Err("注音字符索引越界".into()); }
        let base: String = chars[char_start..char_end].iter().collect();
        if contains_ruby_syntax_chars(&base) { return Err("所选歌词片段包含特殊符号".into()); }
        line.rubies.retain(|r| r.char_end <= char_start || r.char_start >= char_end);
        if !trimmed_reading.is_empty() {
            line.rubies.push(RubySpan { char_start, char_end, base: base.clone(), reading: trimmed_reading.to_string() });
            line.rubies.sort_by_key(|r| r.char_start);
        }
        Ok(base)
    })?;
    if !trimmed_reading.is_empty() && save_to_global_dict {
        if let Err(err) = upsert_custom_reading(lyrics_dir, &base, trimmed_reading) {
            // The lyric edit is already durable; reload it even if the dictionary failed.
            let _ = reload_after_edit(&app, &state, &folder);
            return Err(format!("注音已保存，但词典更新失败: {err}"));
        }
    }
    reload_after_edit(&app, &state, &folder)
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportTemplateResult {
    pub path: String,
    pub content: String,
    pub song: Option<LoadedSong>,
}

#[tauri::command(async)]
pub fn export_translation_template(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_path: Option<String>,
) -> Result<ExportTemplateResult, String> {
    let (song, folder) = load_target_song(&state, folder_path.as_deref())?;
    mark_internal_write(&state);
    let (path, content) = export_ai_translation_template(&folder, &song.meta, &song.lines)?;
    let reloaded = reload_after_edit(&app, &state, &folder).ok();
    Ok(ExportTemplateResult {
        path: path.to_string_lossy().to_string(),
        content,
        song: reloaded,
    })
}
