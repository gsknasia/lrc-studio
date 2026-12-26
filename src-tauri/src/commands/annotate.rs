use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, State};

use crate::annotator::korean::{contains_hangul, hangul_to_romaji};
use crate::annotator::{
    annotate_line, annotate_song_lines_with_options, detect_song_language, generate_line_romaji,
    DetectedLanguage,
};
use crate::commands::{load_target_song, mark_internal_write, reload_after_edit, AppState};
use crate::model::{LoadedSong, RubySpan, RubyValidationStatus};
use crate::storage::{
    export_ai_translation_template, load_custom_readings, save_roma_file, save_ruby_file,
    upsert_custom_reading,
};

#[tauri::command]
pub async fn regenerate_ruby(
    app: AppHandle,
    state: State<'_, AppState>,
    force_japanese: bool,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let settings = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let lyrics_dir = PathBuf::from(&settings.lyrics_dir);
    let (mut song, folder) = load_target_song(&state, folder_path.as_deref())?;

    let detected = detect_song_language(&song.lines);
    if !force_japanese && matches!(detected, DetectedLanguage::Chinese | DetectedLanguage::Other) {
        return Err("当前歌曲识别为中文或非日语歌曲，已跳过注音以防误标".to_string());
    }

    let custom_readings = load_custom_readings(&lyrics_dir);
    if !force_japanese && detected == DetectedLanguage::Korean {
        // Korean songs only generate clean romaji (no top ruby)
        annotate_song_lines_with_options(
            &mut song.lines,
            &custom_readings,
            false,
            false,
            false,
            true,
            true,
        )?;
        save_roma_file(&folder, &song.lines)?;
        return reload_after_edit(&app, &state, &folder);
    }

    crate::annotator::init_annotator_async().await;

    let sync_roma = settings.auto_generate_romaji
        || song.lines.iter().any(|l| {
            l.romaji
                .as_deref()
                .map(crate::annotator::romaji::contains_kanji)
                .unwrap_or(false)
        });

    // Explicit user refresh/calibration overwrites ruby with latest dictionary & custom readings
    annotate_song_lines_with_options(
        &mut song.lines,
        &custom_readings,
        force_japanese,
        true,
        true,
        sync_roma,
        sync_roma,
    )?;

    mark_internal_write(&state);
    save_ruby_file(&folder, &song.lines)?;
    if sync_roma {
        save_roma_file(&folder, &song.lines)?;
    }
    reload_after_edit(&app, &state, &folder)
}

#[tauri::command]
pub async fn regenerate_single_line_ruby(
    app: AppHandle,
    state: State<'_, AppState>,
    line_index: usize,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let settings = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let lyrics_dir = PathBuf::from(&settings.lyrics_dir);
    let (mut song, folder) = load_target_song(&state, folder_path.as_deref())?;

    crate::annotator::init_annotator_async().await;

    let custom_readings = load_custom_readings(&lyrics_dir);
    let line = song
        .lines
        .get_mut(line_index)
        .ok_or_else(|| "行号越界".to_string())?;
    let rubies = annotate_line(&line.text, &custom_readings)?;
    line.rubies = rubies;
    line.ruby_status = if line.rubies.is_empty() {
        RubyValidationStatus::None
    } else {
        RubyValidationStatus::Verified
    };

    mark_internal_write(&state);
    save_ruby_file(&folder, &song.lines)?;
    reload_after_edit(&app, &state, &folder)
}

#[tauri::command]
pub fn regenerate_romaji(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let (mut song, folder) = load_target_song(&state, folder_path.as_deref())?;

    let lang = detect_song_language(&song.lines);
    let has_ruby = song.lines.iter().any(|l| !l.rubies.is_empty());

    match lang {
        DetectedLanguage::Korean => {
            for line in &mut song.lines {
                if !line.text.trim().is_empty() && contains_hangul(&line.text) {
                    line.romaji = Some(hangul_to_romaji(&line.text));
                }
            }
        }
        DetectedLanguage::Japanese => {
            for line in &mut song.lines {
                if !line.text.trim().is_empty() {
                    line.romaji = Some(generate_line_romaji(&line.text, &line.rubies));
                }
            }
        }
        _ if has_ruby => {
            for line in &mut song.lines {
                if !line.text.trim().is_empty() {
                    line.romaji = Some(generate_line_romaji(&line.text, &line.rubies));
                }
            }
        }
        _ => {
            return Err("当前歌曲识别为中文或非日/韩语歌曲，无需生成罗马音".to_string());
        }
    }

    mark_internal_write(&state);
    save_roma_file(&folder, &song.lines)?;
    reload_after_edit(&app, &state, &folder)
}

#[tauri::command]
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
    let settings = state.settings.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let lyrics_dir = PathBuf::from(&settings.lyrics_dir);
    let (mut song, folder) = load_target_song(&state, folder_path.as_deref())?;

    let line = song
        .lines
        .get_mut(line_index)
        .ok_or_else(|| "行号越界".to_string())?;

    let chars: Vec<char> = line.text.chars().collect();
    if char_start >= char_end || char_end > chars.len() {
        return Err("注音字符索引越界".to_string());
    }
    let base: String = chars[char_start..char_end].iter().collect();

    // Remove overlapping spans in this range
    line.rubies
        .retain(|r| r.char_end <= char_start || r.char_start >= char_end);

    if !new_reading.trim().is_empty() {
        line.rubies.push(RubySpan {
            char_start,
            char_end,
            base: base.clone(),
            reading: new_reading.trim().to_string(),
        });
        line.rubies.sort_by_key(|r| r.char_start);
        if save_to_global_dict {
            upsert_custom_reading(&lyrics_dir, &base, new_reading.trim())?;
        }
    }

    mark_internal_write(&state);
    save_ruby_file(&folder, &song.lines)?;
    reload_after_edit(&app, &state, &folder)
}

#[derive(Debug, Clone, Serialize)]
pub struct ExportTemplateResult {
    pub path: String,
    pub content: String,
    pub song: Option<LoadedSong>,
}

#[tauri::command]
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
