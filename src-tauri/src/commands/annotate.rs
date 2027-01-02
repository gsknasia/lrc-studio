use std::path::PathBuf;

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::annotator::korean::{contains_hangul, hangul_to_romaji};
use crate::annotator::romaji::contains_kanji;
use crate::annotator::{
    annotate_line, annotate_song_lines_with_options, detect_song_language, generate_line_romaji,
    DetectedLanguage,
};
use crate::commands::{
    load_target_song, mark_internal_write, reload_after_edit, verify_folder_within_library,
    AppState,
};
use crate::model::{LoadedSong, RubySpan, RubyValidationStatus};
use crate::storage::{
    export_ai_translation_template, load_custom_readings, load_song_from_folder, read_optional,
    save_roma_file, save_ruby_and_roma_files, upsert_custom_reading,
    LYRIC_FILE,
};

fn contains_ruby_syntax_chars(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '{' | '}' | '|' | '\r' | '\n'))
}

#[tauri::command]
pub async fn regenerate_ruby(
    app: AppHandle,
    state: State<'_, AppState>,
    force_japanese: bool,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let (initial_song, target_folder) = load_target_song(&state, folder_path.as_deref())?;
    let detected = detect_song_language(&initial_song.lines);
    if !force_japanese && matches!(detected, DetectedLanguage::Chinese | DetectedLanguage::Other) {
        return Err("当前歌曲识别为中文或非日语歌曲，已跳过注音以防误标".to_string());
    }

    if !force_japanese && detected == DetectedLanguage::Korean {
        let lyrics_dir = PathBuf::from(
            &state
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .lyrics_dir,
        );
        let folder = verify_folder_within_library(&lyrics_dir, &target_folder)?;
        let raw_lyric_before = read_optional(&folder.join(LYRIC_FILE))?;
        let mut song = load_song_from_folder(&folder)?;
        let custom_readings = load_custom_readings(&lyrics_dir);
        let lines = tokio::task::spawn_blocking(move || {
            annotate_song_lines_with_options(
                &mut song.lines,
                &custom_readings,
                false,
                false,
                false,
                true,
                true,
            )?;
            Ok::<_, String>(song.lines)
        })
        .await
        .map_err(|e| e.to_string())??;

        let live_dir = PathBuf::from(
            &state
                .settings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .lyrics_dir,
        );
        let folder = verify_folder_within_library(&live_dir, &folder)?;
        if read_optional(&folder.join(LYRIC_FILE))? != raw_lyric_before {
            return Err("原歌词文件已变更，请重试注音刷新".to_string());
        }
        mark_internal_write(&state);
        save_roma_file(&folder, &lines)?;
        return reload_after_edit(&app, &state, &folder);
    }

    crate::annotator::init_annotator_async().await;

    let settings = state
        .settings
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let lyrics_dir = PathBuf::from(&settings.lyrics_dir);
    let folder = verify_folder_within_library(&lyrics_dir, &target_folder)?;
    let raw_lyric_before = read_optional(&folder.join(LYRIC_FILE))?;
    let mut song = load_song_from_folder(&folder)?;
    let custom_readings = load_custom_readings(&lyrics_dir);

    let sync_roma = settings.auto_generate_romaji
        || song.lines.iter().any(|l| {
            l.romaji
                .as_deref()
                .map(contains_kanji)
                .unwrap_or(false)
        });

    let lines = tokio::task::spawn_blocking(move || {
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
        Ok::<_, String>(song.lines)
    })
    .await
    .map_err(|e| e.to_string())??;

    let live_dir = PathBuf::from(
        &state
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .lyrics_dir,
    );
    let folder = verify_folder_within_library(&live_dir, &folder)?;
    if read_optional(&folder.join(LYRIC_FILE))? != raw_lyric_before {
        return Err("原歌词文件已变更，请重试注音刷新".to_string());
    }

    mark_internal_write(&state);
    save_ruby_and_roma_files(&folder, &lines, true, sync_roma)?;
    reload_after_edit(&app, &state, &folder)
}

#[tauri::command]
pub async fn regenerate_single_line_ruby(
    app: AppHandle,
    state: State<'_, AppState>,
    line_index: usize,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let (_, target_folder) = load_target_song(&state, folder_path.as_deref())?;
    crate::annotator::init_annotator_async().await;

    let lyrics_dir = PathBuf::from(
        &state
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .lyrics_dir,
    );
    let folder = verify_folder_within_library(&lyrics_dir, &target_folder)?;
    let song = load_song_from_folder(&folder)?;
    let original_line = song.lines.get(line_index).ok_or("行号越界")?.clone();
    let line_text = original_line.text.clone();
    let custom_readings = load_custom_readings(&lyrics_dir);

    let line_for_worker = line_text.clone();
    let rubies = tokio::task::spawn_blocking(move || annotate_line(&line_for_worker, &custom_readings))
        .await
        .map_err(|e| e.to_string())??;

    let live_dir = PathBuf::from(
        &state
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .lyrics_dir,
    );
    let folder = verify_folder_within_library(&live_dir, &folder)?;
    let app_bg = app.clone();
    tokio::task::spawn_blocking(move || {
        let st = app_bg.state::<AppState>();
        mark_internal_write(&st);
        crate::storage::edit_single_line_ruby(&folder, line_index, |line| {
            if line.text != line_text || line.rubies != original_line.rubies || line.ruby_status != original_line.ruby_status {
                return Err("原歌词或注音已变更，请重试单行修复".into());
            }
            line.rubies = rubies;
            line.ruby_status = if line.rubies.is_empty() { RubyValidationStatus::None } else { RubyValidationStatus::Verified };
            Ok(())
        })?;
        reload_after_edit(&app_bg, &st, &folder)
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn regenerate_romaji(
    app: AppHandle,
    state: State<'_, AppState>,
    folder_path: Option<String>,
) -> Result<LoadedSong, String> {
    let (initial_song, target_folder) = load_target_song(&state, folder_path.as_deref())?;

    let lang = detect_song_language(&initial_song.lines);
    let has_ruby = initial_song.lines.iter().any(|l| !l.rubies.is_empty());
    if !matches!(lang, DetectedLanguage::Korean | DetectedLanguage::Japanese) && !has_ruby {
        return Err("当前歌曲识别为中文或非日/韩语歌曲，无需生成罗马音".to_string());
    }

    let needs_transient_ruby = lang == DetectedLanguage::Japanese
        && initial_song.lines.iter().any(|l| {
            !l.text.trim().is_empty()
                && contains_kanji(&l.text)
                && (l.rubies.is_empty()
                    || !matches!(l.ruby_status, RubyValidationStatus::Verified))
        });

    if needs_transient_ruby {
        crate::annotator::init_annotator_async().await;
    }

    let lyrics_dir = PathBuf::from(
        &state
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .lyrics_dir,
    );
    let folder = verify_folder_within_library(&lyrics_dir, &target_folder)?;
    let raw_lyric_before = read_optional(&folder.join(LYRIC_FILE))?;
    let mut song = load_song_from_folder(&folder)?;
    let custom_readings = if needs_transient_ruby {
        load_custom_readings(&lyrics_dir)
    } else {
        Default::default()
    };

    let lines = tokio::task::spawn_blocking(move || -> Result<Vec<_>, String> {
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
        Ok(song.lines)
    })
    .await
    .map_err(|e| e.to_string())??;

    let live_dir = PathBuf::from(
        &state
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .lyrics_dir,
    );
    let folder = verify_folder_within_library(&live_dir, &folder)?;
    if read_optional(&folder.join(LYRIC_FILE))? != raw_lyric_before {
        return Err("原歌词文件已变更，请重试生成罗马音".to_string());
    }

    mark_internal_write(&state);
    save_roma_file(&folder, &lines)?;
    reload_after_edit(&app, &state, &folder)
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
