use super::library::{matching_recording_folder, next_song_number};
use super::migration::ensure_numbered_folders_once;
use super::{
    atomic_write, format_numbered_folder, parse_folder_number, sanitize_folder_name, transaction,
    write_library_index, LYRIC_FILE, META_FILE, ROMA_FILE, RUBY_FILE, TRANS_FILE,
};
use crate::model::lrc::{
    apply_ruby_lrc_strict_with_offset, merge_companion_lines, parse_companion_lrc_checked,
    parse_companion_lrc_for_target, parse_lrc_checked, parse_ruby_companion_lrc_checked,
    patch_single_line_ruby_lrc, serialize_companion_lrc, serialize_elrc, serialize_ruby_lrc,
    MAX_LYRIC_FILE_BYTES,
};
use crate::model::{
    LoadedSong, LyricLine, LyricType, RawFilesPresent, RubyValidationStatus, SongMeta,
};
use chrono::Utc;
use std::fs;
use std::path::{Path, PathBuf};

fn replace_embedded_offset(meta: &mut SongMeta, old_tag: Option<i64>, new_tag: Option<i64>) {
    let adjustment = meta.offset_ms.saturating_sub(old_tag.unwrap_or_default());
    meta.offset_ms = adjustment.saturating_add(new_tag.unwrap_or_default());
    meta.embedded_offset_ms = new_tag;
}

pub fn save_checked(path: &Path, original: &str, content: &str) -> Result<(), String> {
    if content.len() > MAX_LYRIC_FILE_BYTES || content.trim().is_empty() {
        return Err("Empty file or size exceeds 4 MiB".into());
    }
    let mut updated_offset = None;
    if path.ends_with(LYRIC_FILE) {
        let parsed = parse_lrc_checked(content)?;
        let orig_parsed = parse_lrc_checked(original).unwrap_or_default();
        if matches!(parsed.lyric_type, Some(LyricType::Plain))
            && matches!(
                orig_parsed.lyric_type,
                Some(LyricType::Line | LyricType::Verbatim)
            )
        {
            return Err("Cannot replace timed lyrics with untimed text".into());
        }
        if !parsed.lines.iter().any(|line| !line.text.trim().is_empty()) {
            return Err("No valid lyric lines".into());
        }
        updated_offset = Some((
            crate::model::lrc::extract_lrc_offset_ms(original),
            parsed.offset_ms,
            parsed.lyric_type,
        ));
    } else if path.ends_with(RUBY_FILE) {
        let pairs = parse_ruby_companion_lrc_checked(content)?;
        if pairs.is_empty() {
            return Err("No timestamped text".into());
        }
        for (_, text) in pairs {
            crate::model::lrc::parse_inline_ruby_expr(&text)?;
        }
    } else {
        let pairs = parse_companion_lrc_checked(content)?;
        if pairs.is_empty() {
            return Err("No timestamped text".into());
        }
    }
    let _guard = transaction::WRITER
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = path.parent() {
        transaction::recover(parent).map_err(|e| e.to_string())?;
    }
    if read_optional(path)?.unwrap_or_default() != original {
        return Err("File changed on disk. Copy your draft and reload before saving.".into());
    }
    if let (Some((disk_tag, new_tag, lyric_type)), Some(parent)) = (updated_offset, path.parent()) {
        let meta_path = parent.join(META_FILE);
        let mut raw = match read_optional(&meta_path)? {
            Some(text) => serde_json::from_str::<serde_json::Value>(super::strip_bom(&text))
                .map_err(|e| format!("meta.json: {e}"))?,
            None => {
                // A broken original must not prevent repairing it with a valid draft.
                // Recover validated metadata if possible; otherwise derive it from
                // the checked draft while retaining the original disk offset base.
                let fallback = match load_song_locked(parent) {
                    Ok(song) => song.meta,
                    Err(_) => {
                        let parsed = parse_lrc_checked(content)?;
                        let folder_name = parent.file_name()
                            .map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                        SongMeta {
                            title: parsed.title.unwrap_or_else(|| folder_name.clone()),
                            artist: parsed.artist.unwrap_or_default(),
                            album: parsed.album.unwrap_or_default(),
                            duration_ms: 0,
                            source: parsed.by.unwrap_or_else(|| "local".to_string()),
                            source_id: None,
                            offset_ms: disk_tag.unwrap_or_default(),
                            embedded_offset_ms: disk_tag,
                            lyric_type: parsed.lyric_type.unwrap_or(LyricType::Line),
                            song_number: parse_folder_number(&folder_name),
                            folder_name,
                            updated_at: Utc::now().to_rfc3339(),
                            cover_url: None,
                            no_lyrics: false,
                        }
                    }
                };
                serde_json::to_value(fallback).map_err(|e| e.to_string())?
            },
        };
        let mut meta: SongMeta = serde_json::from_value(raw.clone())
            .map_err(|e| format!("meta.json: {e}"))?;
        // The saved total and saved embedded offset form a pair. Only legacy
        // records without the field need the old LRC to reconstruct that pair.
        let old_tag = if raw.get("embedded_offset_ms").is_some() { meta.embedded_offset_ms } else { disk_tag };
        replace_embedded_offset(&mut meta, old_tag, new_tag);
        raw["offset_ms"] = meta.offset_ms.into();
        raw["embedded_offset_ms"] = new_tag.into();
        raw["lyric_type"] = serde_json::to_value(lyric_type.unwrap_or(meta.lyric_type)).map_err(|e| e.to_string())?;
        raw["updated_at"] = Utc::now().to_rfc3339().into();
        let meta_json = serde_json::to_vec_pretty(&raw).map_err(|e| e.to_string())?;
        transaction::commit(&[
            (path.to_owned(), content.as_bytes()),
            (meta_path, &meta_json),
        ]).map_err(|e| e.to_string())?;
        drop(_guard);
        if let Some(root) = parent.parent().filter(|root| root.join(super::INDEX_FILE).is_file()) {
            write_library_index(root);
        }
        return Ok(());
    }
    transaction::commit(&[(path.to_owned(), content.as_bytes())]).map_err(|e| e.to_string())
}

pub fn read_optional(path: &Path) -> Result<Option<String>, String> {
    super::ensure_regular(path)?;
    match fs::metadata(path) {
        Ok(md) if md.len() > MAX_LYRIC_FILE_BYTES as u64 => {
            return Err(format!("{}: 文件超过 4 MiB 安全读取上限", path.display()));
        }
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    }
    use std::io::Read;
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let mut bytes = Vec::new();
    file.take(MAX_LYRIC_FILE_BYTES as u64 + 1).read_to_end(&mut bytes)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() > MAX_LYRIC_FILE_BYTES {
        return Err(format!("{}: 文件超过 4 MiB 安全读取上限", path.display()));
    }
    String::from_utf8(bytes).map(Some).map_err(|e| format!("{}: {e}", path.display()))
}

fn recover_meta_from_backups(
    meta_path: &Path,
    expected_title: Option<&str>,
    expected_artist: Option<&str>,
    expected_album: Option<&str>,
) -> Option<(serde_json::Value, SongMeta)> {
    for suffix in [".bak", ".bak.1", ".bak.2"] {
        let mut os = meta_path.as_os_str().to_owned();
        os.push(suffix);
        let bak_path = PathBuf::from(os);
        let Ok(Some(text)) = read_optional(&bak_path) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(super::strip_bom(&text)) else {
            continue;
        };
        let Ok(meta) = serde_json::from_value::<SongMeta>(val.clone()) else {
            continue;
        };
        if [(expected_title, meta.title.as_str()), (expected_artist, meta.artist.as_str()),
            (expected_album, meta.album.as_str())].iter().any(|(expected, actual)|
                expected.filter(|s| !s.trim().is_empty())
                    .is_some_and(|exp| !actual.trim().eq_ignore_ascii_case(exp.trim())))
        {
            continue;
        }
        // Backups must belong to this directory, not to an unrelated recording.
        if let Some(folder) = meta_path.parent().and_then(Path::file_name).and_then(|s| s.to_str()) {
            if !meta.folder_name.is_empty() && meta.folder_name != folder {
                continue;
            }
        }
        return Some((val, meta));
    }
    None
}

/// Load the song and validate companion files against the original lyrics.
pub fn load_song_from_folder(folder: &Path) -> Result<LoadedSong, String> {
    let _guard = transaction::WRITER
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    transaction::recover(folder).map_err(|e| e.to_string())?;
    load_song_locked(folder)
}

pub(crate) fn load_song_locked(folder: &Path) -> Result<LoadedSong, String> {
    if !transaction::safe_dir(folder) { return Err("Invalid song directory".into()); }
    let meta_path = folder.join(META_FILE);
    let lyric_path = folder.join(LYRIC_FILE);
    super::ensure_regular(&meta_path)?;
    super::ensure_regular(&lyric_path)?;
    let raw_lyric = read_optional(&lyric_path)?
        .ok_or_else(|| format!("读取 {} 失败: 文件不存在", lyric_path.display()))?;

    let parsed = parse_lrc_checked(&raw_lyric)?;
    let mut lines = parsed.lines;
    let folder_name = folder
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();

    let mut read_warnings = Vec::new();
    if !parsed.untimed_lines.is_empty() {
        read_warnings.push(format!(
            "lyric.lrc 包含 {} 行无时间戳文本，已忽略未打轴行",
            parsed.untimed_lines.len()
        ));
    }

    let fallback_meta = || SongMeta {
        title: parsed.title.clone().unwrap_or_else(|| folder_name.clone()),
        artist: parsed.artist.clone().unwrap_or_default(),
        album: parsed.album.clone().unwrap_or_default(),
        duration_ms: 0,
        source: parsed.by.clone().unwrap_or_else(|| "local".to_string()),
        source_id: None,
        offset_ms: parsed.offset_ms.unwrap_or_default(),
        embedded_offset_ms: parsed.offset_ms,
        lyric_type: parsed.lyric_type.unwrap_or(LyricType::Line),
        folder_name: folder_name.clone(),
        song_number: parse_folder_number(&folder_name),
        updated_at: Utc::now().to_rfc3339(),
        cover_url: None,
        no_lyrics: false,
    };

    let (mut meta, has_embedded_field) = match read_optional(&meta_path) {
        Ok(Some(raw_meta)) => {
            match serde_json::from_str::<serde_json::Value>(super::strip_bom(&raw_meta)).and_then(|val| {
                let has_field = val.get("embedded_offset_ms").is_some();
                serde_json::from_value::<SongMeta>(val).map(|m| (m, has_field))
            }) {
                Ok((m, has_field)) => (m, has_field),
                Err(err) => {
                    if let Some((bak_val, bak_meta)) =
                        recover_meta_from_backups(&meta_path, parsed.title.as_deref(),
                            parsed.artist.as_deref(), parsed.album.as_deref())
                    {
                        read_warnings.push(format!(
                            "meta.json 已损坏（{err}），已临时从备份恢复元数据，原文件未覆盖"
                        ));
                        (bak_meta, bak_val.get("embedded_offset_ms").is_some())
                    } else {
                        read_warnings.push(format!(
                            "meta.json 已损坏（{err}），已回退使用歌词内嵌信息，原文件未覆盖"
                        ));
                        (fallback_meta(), true)
                    }
                }
            }
        }
        Ok(None) => (fallback_meta(), true),
        Err(err) => {
            read_warnings.push(format!("读取 meta.json 失败：{err}"));
            if let Some((bak_val, bak_meta)) = recover_meta_from_backups(&meta_path,
                parsed.title.as_deref(), parsed.artist.as_deref(), parsed.album.as_deref())
            {
                read_warnings.push("已临时从备份恢复元数据，原文件未覆盖".into());
                (bak_meta, bak_val.get("embedded_offset_ms").is_some())
            } else {
                (fallback_meta(), true)
            }
        }
    };

    meta.cover_url = meta.cover_url.as_deref().and_then(crate::sources::safe_cover_url);
    // Reconcile external `[offset]` edits in `lyric.lrc` while preserving the user's manual
    // calibration delta (`offset_ms - previous_embedded_offset`).
    if has_embedded_field {
        if parsed.offset_ms != meta.embedded_offset_ms {
            let old_tag = meta.embedded_offset_ms;
            replace_embedded_offset(&mut meta, old_tag, parsed.offset_ms);
        }
    } else {
        meta.embedded_offset_ms = parsed.offset_ms;
    }

    meta.lyric_type = parsed.lyric_type.unwrap_or(meta.lyric_type);
    meta.song_number = parse_folder_number(&folder_name).or(meta.song_number);
    meta.folder_name = folder_name;

    let trans_path = folder.join(TRANS_FILE);
    let ruby_path = folder.join(RUBY_FILE);
    let roma_path = folder.join(ROMA_FILE);

    let trans_text = match read_optional(&trans_path) {
        Ok(v) => v,
        Err(err) => {
            read_warnings.push(err);
            None
        }
    };
    if let Some(trans_text) = trans_text {
        match parse_companion_lrc_for_target(&trans_text, parsed.offset_ms) {
            Ok(pairs) => {
                merge_companion_lines(&mut lines, &pairs, true);
            }
            Err(err) => read_warnings.push(format!("trans.lrc: {err}")),
        }
    }

    let roma_text = match read_optional(&roma_path) {
        Ok(v) => v,
        Err(err) => {
            read_warnings.push(err);
            None
        }
    };
    if let Some(roma_text) = roma_text {
        match parse_companion_lrc_for_target(&roma_text, parsed.offset_ms) {
            Ok(pairs) => {
                merge_companion_lines(&mut lines, &pairs, false);
            }
            Err(err) => read_warnings.push(format!("roma.lrc: {err}")),
        }
    }

    let ruby_text = match read_optional(&ruby_path) {
        Ok(v) => v,
        Err(err) => {
            read_warnings.push(err);
            None
        }
    };
    if let Some(ruby_text) = ruby_text {
        match parse_ruby_companion_lrc_checked(&ruby_text) {
            Ok(_) => apply_ruby_lrc_strict_with_offset(&mut lines, &ruby_text, parsed.offset_ms),
            Err(err) => read_warnings.push(format!("ruby.lrc: {err}")),
        }
    }

    let has_ruby_warnings = lines
        .iter()
        .any(|l| matches!(l.ruby_status, RubyValidationStatus::Mismatch { .. }));

    Ok(LoadedSong {
        read_warnings,
        meta,
        folder_path: folder.to_string_lossy().to_string(),
        lines,
        has_ruby_warnings,
        raw_files_present: RawFilesPresent {
            lyric: lyric_path.exists(),
            trans: trans_path.exists(),
            ruby: ruby_path.exists(),
            roma: roma_path.exists(),
        },
    })
}

/// Save a song bundle to disk (`meta.json`, `lyric.lrc`, and companion `trans.lrc` / `ruby.lrc` / `roma.lrc`).
/// Existing user-edited `trans.lrc` / `ruby.lrc` / `roma.lrc` files are preserved.
pub fn save_song_bundle(
    lyrics_dir: &Path,
    meta: &mut SongMeta,
    lines: &[LyricLine],
) -> Result<PathBuf, String> {
    save_bundle(lyrics_dir, meta, lines, SaveMode::Manual)
}

pub enum SaveMode<'a> {
    Manual,
    Search { trans: bool, roma: bool, ruby: bool, current: &'a dyn Fn() -> bool },
    Import { trans: bool, roma: bool, current: &'a dyn Fn() -> bool },
    Auto(&'a dyn Fn() -> bool),
}

pub fn save_bundle(
    lyrics_dir: &Path,
    meta: &mut SongMeta,
    lines: &[LyricLine],
    mode: SaveMode<'_>,
) -> Result<PathBuf, String> {
    let (replace_trans, replace_roma, replace_ruby) = match &mode {
        SaveMode::Search { trans, roma, ruby, .. } => (*trans, *roma, *ruby),
        SaveMode::Import { trans, roma, .. } => (*trans, *roma, false),
        _ => (false, false, false),
    };
    let current = match &mode {
        SaveMode::Manual => None,
        SaveMode::Auto(current) | SaveMode::Search { current, .. } | SaveMode::Import { current, .. } => Some(*current),
    };
    let check_current = || {
        if current.is_some_and(|guard| !guard()) {
            Err("Track or library changed".to_string())
        } else {
            Ok(())
        }
    };
    check_current()?;
    fs::create_dir_all(lyrics_dir).map_err(|e| e.to_string())?;
    ensure_numbered_folders_once(lyrics_dir);
    if lines.is_empty() {
        return Err("No lyric lines".into());
    }
    let allocation = transaction::ALLOCATOR.lock().unwrap_or_else(|e| e.into_inner());
    check_current()?;

    // Reuse existing numbered folder ONLY if this exact recording is already in the local library!
    let existing = matching_recording_folder(lyrics_dir, meta)?;
    let new_folder = existing.is_none();
    let next = if new_folder { next_song_number(lyrics_dir)? } else { 0 };
    let guard = transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
    let (folder_name, song_num) =
        if let Some(existing) = existing {
            if matches!(mode, SaveMode::Auto(_)) {
                let saved = load_song_locked(&existing)?;
                if !crate::matching::gate::local_match(&meta.title, &meta.artist, &meta.album, meta.duration_ms, &saved.meta) {
                    return Err("本地歌词与当前版本冲突，请手动选择".into());
                }
                return Ok(existing);
            }
            let fname = existing
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let num = parse_folder_number(&fname);
            (fname, num)
        } else {
            let num = next;
            (format_numbered_folder(num), Some(num))
        };

    let existing_folder = lyrics_dir.join(&folder_name);
    // The actual lyric on disk determines the old companion timeline, even when
    // metadata is absent or the user has externally changed the main offset.
    let disk_old_offset = if new_folder {
        Ok(None)
    } else {
        read_optional(&existing_folder.join(LYRIC_FILE))
            .map(|text| text.as_deref().and_then(crate::model::lrc::extract_lrc_offset_ms))
    };
    let incoming = meta.embedded_offset_ms;
    let mut old_companion_offset = disk_old_offset.as_ref().ok().copied().flatten();
    let previous = existing_folder.join(META_FILE);
    if let Some(json) = read_optional(&previous)? {
        let saved: serde_json::Value = serde_json::from_str(super::strip_bom(&json)).map_err(|e|
            format!("meta.json 已损坏；请先恢复备份，原歌词未覆盖: {e}"))?;
        let old: SongMeta = serde_json::from_value(saved.clone()).map_err(|e|
            format!("meta.json 已损坏；请先恢复备份，原歌词未覆盖: {e}"))?;
        // The metadata's stored total and embedded tag form a pair for recovering
        // manual calibration; legacy metadata did not store the second value.
        let old_tag = if saved.get("embedded_offset_ms").is_none() {
            // Legacy metadata cannot reconstruct calibration if the original
            // lyric is unreadable. Do not guess in that case.
            disk_old_offset.as_ref().map_err(|err| err.clone()).copied()?
        } else {
            old.embedded_offset_ms
        };
        if let Err(err) = &disk_old_offset {
            // An explicit replacement can repair unreadable original lyric content
            // when valid metadata still records its old offset. Commit checks
            // continue to reject unsafe paths and journal the original file.
            eprintln!("Using saved offset for unreadable old lyric: {err}");
            old_companion_offset = old_tag;
        }
        if meta.album.trim().is_empty() { meta.album = old.album.clone(); }
        if meta.duration_ms == 0 { meta.duration_ms = old.duration_ms; }
        if meta.cover_url.is_none() && meta.album == old.album { meta.cover_url = old.cover_url.clone(); }
        meta.offset_ms = old.offset_ms;
        replace_embedded_offset(meta, old_tag, incoming);
    } else if let Err(err) = disk_old_offset {
        return Err(err);
    }
    let preserve_old_offset = (!new_folder
        && old_companion_offset.unwrap_or_default() != incoming.unwrap_or_default())
        .then_some(old_companion_offset.unwrap_or_default());
    meta.cover_url = meta.cover_url.as_deref().and_then(crate::sources::safe_cover_url);
    meta.folder_name = folder_name.clone();
    meta.song_number = song_num;
    meta.updated_at = Utc::now().to_rfc3339();

    let folder = lyrics_dir.join(&folder_name);


    // 1. Write meta.json
    let meta_json = serde_json::to_string_pretty(meta).map_err(|e| e.to_string())?;
    let mut writes = vec![(folder.join(META_FILE), meta_json)];

    // 2. Write lyric.lrc (standard Enhanced LRC / LRC)
    let lyric_content = serialize_elrc(meta, lines);
    writes.push((folder.join(LYRIC_FILE), lyric_content));

    // 3. Write trans.lrc (clean line-level LRC for AI translation)
    let trans_path = folder.join(TRANS_FILE);
    let has_any_trans = lines.iter().any(|l| {
        l.translation
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
    });
    if matches!(mode, SaveMode::Import { .. }) && replace_trans && !has_any_trans {
        return Err("No matching translations".into());
    }
    if has_any_trans && (replace_trans || !trans_path.try_exists().map_err(|e| e.to_string())?) {
        let trans_content = serialize_companion_lrc(
            "LrcStudio 歌词翻译文件 (纯净逐行时间戳，可直接交由 AI 翻译或润色，不影响原逐字时间轴)",
            lines,
            |l| l.translation.as_deref(),
        );
        writes.push((trans_path, trans_content));
    }

    // 4. Write ruby.lrc (inline `{漢字|かんじ}` format)
    let ruby_path = folder.join(RUBY_FILE);
    let has_any_ruby = lines.iter().any(|l| !l.rubies.is_empty());
    if has_any_ruby && (replace_ruby || !ruby_path.try_exists().map_err(|e| e.to_string())?) {
        let ruby_content = serialize_ruby_lrc(lines);
        writes.push((ruby_path, ruby_content));
    }

    // 5. Write roma.lrc (transliteration / romaji)
    let roma_path = folder.join(ROMA_FILE);
    let has_any_roma = lines.iter().any(|l| {
        l.romaji
            .as_deref()
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false)
    });
    if matches!(mode, SaveMode::Import { .. }) && replace_roma && !has_any_roma {
        return Err("No matching romaji".into());
    }
    if has_any_roma && (replace_roma || !roma_path.try_exists().map_err(|e| e.to_string())?) {
        let roma_content = serialize_companion_lrc(
            "LrcStudio 音译 / 罗马音文件 (可直接修改，保存后自动热重载)",
            lines,
            |l| l.romaji.as_deref(),
        );
        writes.push((roma_path, roma_content));
    }

    if let Some(old_offset) = preserve_old_offset {
        for file in [TRANS_FILE, ROMA_FILE, RUBY_FILE] {
            let path = folder.join(file);
            if writes.iter().any(|(p, _)| p == &path) {
                continue;
            }
            // A retained companion may be a broken external draft or exceed the
            // parser limits. Do not overwrite it, and don't prevent replacing a
            // valid main lyric solely because an unrelated file cannot be parsed.
            let content = match read_optional(&path) {
                Ok(Some(content)) => content,
                Ok(None) => continue,
                Err(err) => {
                    eprintln!("Retaining unreadable companion unchanged: {err}");
                    continue;
                }
            };
            if crate::model::lrc::extract_lrc_offset_ms(&content).is_some() {
                continue;
            }
            let patched = format!("[offset:{old_offset}]\n{}", super::strip_bom(&content));
            let valid = if file == RUBY_FILE {
                parse_ruby_companion_lrc_checked(&patched).is_ok_and(|pairs| {
                    !pairs.is_empty()
                        && pairs.iter().all(|(_, body)| crate::model::lrc::parse_inline_ruby_expr(body).is_ok())
                })
            } else {
                parse_companion_lrc_checked(&patched).is_ok_and(|pairs| !pairs.is_empty())
            };
            if patched.len() <= MAX_LYRIC_FILE_BYTES && valid {
                writes.push((path, patched));
            } else {
                eprintln!("Retaining invalid or oversized companion unchanged: {}", path.display());
            }
        }
    }

    // Never persist a generated bundle that our own strict loader cannot read.
    // Validate all serialized output before staging any writes or backups.
    for (path, text) in &writes {
        if text.len() > MAX_LYRIC_FILE_BYTES {
            return Err(format!("{} exceeds 4 MiB", path.display()));
        }
        match path.file_name().and_then(|name| name.to_str()) {
            Some(LYRIC_FILE) => { parse_lrc_checked(text)?; }
            Some(TRANS_FILE | ROMA_FILE) => { parse_companion_lrc_checked(text)?; }
            Some(RUBY_FILE) => { parse_ruby_companion_lrc_checked(text)?; }
            _ => {}
        }
    }

    let files: Vec<_> = writes
        .iter()
        .map(|(path, text)| (path.clone(), text.as_bytes()))
        .collect();
    check_current()?;
    commit_folder(&folder, new_folder, &files)?;
    drop(guard);
    drop(allocation);
    write_library_index(lyrics_dir);
    Ok(folder)
}

/// Write only `ruby.lrc` for a song folder.
pub fn save_ruby_file(folder: &Path, lines: &[LyricLine]) -> Result<(), String> {
    let content = serialize_ruby_lrc(lines);
    for (_, body) in parse_ruby_companion_lrc_checked(&content)? {
        crate::model::lrc::parse_inline_ruby_expr(&body)?;
    }
    atomic_write(folder.join(RUBY_FILE), content).map_err(|e| format!("写入 ruby.lrc 失败: {e}"))
}

/// Update ONLY `line_index` inside an existing `ruby.lrc` atomically under `WRITER`, preserving
/// all other lines (including lines with unresolved `Mismatch` status).
pub fn save_single_line_ruby_file(
    folder: &Path,
    lines: &[LyricLine],
    line_index: usize,
) -> Result<(), String> {
    let _guard = transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
    transaction::recover(folder).map_err(|e| e.to_string())?;
    save_single_line_ruby_locked(folder, lines, line_index)
}
pub fn edit_single_line_ruby<T>(
    folder: &Path, line_index: usize, edit: impl FnOnce(&mut LyricLine) -> Result<T, String>,
) -> Result<T, String> {
    let _guard = transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
    transaction::recover(folder).map_err(|e| e.to_string())?;
    let mut song = load_song_locked(folder)?;
    let line = song.lines.get_mut(line_index).ok_or("Invalid lyric line index")?;
    let result = edit(line)?;
    save_single_line_ruby_locked(folder, &song.lines, line_index)?;
    Ok(result)
}
fn save_single_line_ruby_locked(folder: &Path, lines: &[LyricLine], line_index: usize) -> Result<(), String> {
    let ruby_path = folder.join(RUBY_FILE);
    let existing = read_optional(&ruby_path)?;
    let target_offset = read_optional(&folder.join(LYRIC_FILE))?
        .as_deref().and_then(crate::model::lrc::extract_lrc_offset_ms);
    let content = patch_single_line_ruby_lrc(existing.as_deref(), lines, line_index, target_offset)?;
    transaction::commit(&[(ruby_path, content.as_bytes())])
        .map_err(|e| format!("写入 ruby.lrc 失败: {e}"))
}

/// Write only `roma.lrc` for a song folder.
pub fn save_roma_file(folder: &Path, lines: &[LyricLine]) -> Result<(), String> {
    let content = serialize_companion_lrc(
        "LrcStudio 音译 / 罗马音文件 (可直接修改，保存后自动热重载)",
        lines,
        |l| l.romaji.as_deref(),
    );
    parse_companion_lrc_checked(&content)?;
    atomic_write(folder.join(ROMA_FILE), content).map_err(|e| format!("写入 roma.lrc 失败: {e}"))
}

/// Atomically write `ruby.lrc` and/or `roma.lrc` in one journaled transaction.
pub fn save_ruby_and_roma_files(
    folder: &Path,
    lines: &[LyricLine],
    save_ruby: bool,
    save_roma: bool,
) -> Result<(), String> {
    save_ruby_and_roma_files_checked(folder, lines, save_ruby, save_roma, &[])
}

/// Commit generated annotations only if their input snapshots have not changed.
/// The caller captures these snapshots under WRITER before generating off-lock.
pub fn save_ruby_and_roma_files_checked(
    folder: &Path,
    lines: &[LyricLine],
    save_ruby: bool,
    save_roma: bool,
    before: &[(PathBuf, Option<String>)],
) -> Result<(), String> {
    let mut writes: Vec<(PathBuf, String)> = Vec::new();
    if save_ruby {
        writes.push((folder.join(RUBY_FILE), serialize_ruby_lrc(lines)));
    }
    if save_roma {
        writes.push((
            folder.join(ROMA_FILE),
            serialize_companion_lrc(
                "LrcStudio 音译 / 罗马音文件 (可直接修改，保存后自动热重载)",
                lines,
                |l| l.romaji.as_deref(),
            ),
        ));
    }
    if writes.is_empty() {
        return Ok(());
    }
    for (path, content) in &writes {
        if path.file_name().and_then(|s|s.to_str()) == Some(RUBY_FILE) {
            for (_, body) in parse_ruby_companion_lrc_checked(content)? {
                crate::model::lrc::parse_inline_ruby_expr(&body)?;
            }
        } else {
            parse_companion_lrc_checked(content)?;
        }
    }
    let refs: Vec<(PathBuf, &[u8])> = writes.iter().map(|(p, s)| (p.clone(), s.as_bytes())).collect();
    let _guard = transaction::WRITER
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    transaction::recover(folder).map_err(|e| e.to_string())?;
    for (path, snapshot) in before {
        if &read_optional(path)? != snapshot {
            return Err("Lyric or annotation changed on disk. Please regenerate again.".into());
        }
    }
    transaction::commit(&refs).map_err(|e| format!("写入伴生歌词文件失败: {e}"))
}

/// Update `no_lyrics` flag in `meta.json` atomically.
pub fn update_song_no_lyrics(folder: &Path, no_lyrics: bool) -> Result<(), String> {
    let meta_path = folder.join(META_FILE);
    let _guard = transaction::WRITER
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    transaction::recover(folder).map_err(|e| e.to_string())?;
    super::ensure_regular(&meta_path)?;
    let mut meta: SongMeta = match read_optional(&meta_path)? {
        Some(text) => serde_json::from_str(super::strip_bom(&text)).map_err(|e| format!("meta.json: {e}"))?,
        None => load_song_locked(folder)?.meta,
    };
    meta.no_lyrics = no_lyrics;
    meta.updated_at = Utc::now().to_rfc3339();
    let json = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;
    transaction::commit(&[(meta_path, &json)]).map_err(|e| e.to_string())
}

/// Create (or reuse) a local song folder marked as `no_lyrics = true` (e.g. instrumental tracks
/// that have no lyrics online), so future plays recognize it locally without redundant searches.
pub fn create_no_lyrics_song(
    lyrics_dir: &Path,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
) -> Result<PathBuf, String> {
    fs::create_dir_all(lyrics_dir).map_err(|e| e.to_string())?;
    ensure_numbered_folders_once(lyrics_dir);
    let allocation = transaction::ALLOCATOR.lock().unwrap_or_else(|e| e.into_inner());

    let probe_meta = SongMeta {
        title: title.trim().to_string(),
        artist: artist.trim().to_string(),
        album: album.trim().to_string(),
        duration_ms,
        source: "no-lyrics".to_string(),
        source_id: None,
        offset_ms: 0,
        embedded_offset_ms: None,
        lyric_type: LyricType::Plain,
        folder_name: String::new(),
        song_number: None,
        updated_at: String::new(),
        cover_url: None,
        no_lyrics: true,
    };
    let existing = matching_recording_folder(lyrics_dir, &probe_meta)?;
    let new_folder = existing.is_none();
    let next = if new_folder { next_song_number(lyrics_dir)? } else { 0 };
    let guard = transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
    let (folder_name, song_num) = if let Some(existing) = existing {
        let existing_name = existing
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| sanitize_folder_name(artist, title));
        let num = parse_folder_number(&existing_name);
        (existing_name, num)
    } else {
        let num = next;
        (format_numbered_folder(num), Some(num))
    };

    let folder = lyrics_dir.join(&folder_name);


    let meta_path = folder.join(META_FILE);
    let mut meta = match read_optional(&meta_path)? {
        Some(json) => {
            serde_json::from_str::<SongMeta>(super::strip_bom(&json)).map_err(|e| format!("meta.json: {e}"))?
        }
        None => SongMeta {
            title: title.trim().to_string(),
            artist: artist.trim().to_string(),
            album: album.trim().to_string(),
            duration_ms,
            source: "no-lyrics".to_string(),
            source_id: None,
            offset_ms: 0,
            embedded_offset_ms: None,
            lyric_type: LyricType::Plain,
            folder_name: folder_name.clone(),
            song_number: song_num,
            updated_at: Utc::now().to_rfc3339(),
            cover_url: None,
            no_lyrics: true,
        },
    };
    meta.no_lyrics = true;
    meta.folder_name = folder_name;
    meta.song_number = song_num;
    meta.updated_at = Utc::now().to_rfc3339();

    let meta_json = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?;
    let mut writes: Vec<(PathBuf, Vec<u8>)> = vec![(meta_path, meta_json.into_bytes())];
    let lyric_path = folder.join(LYRIC_FILE);
    if !lyric_path.try_exists().map_err(|e| e.to_string())? {
        let safe_title = meta.title.replace(['\r', '\n'], " ");
        let safe_artist = meta.artist.replace(['\r', '\n'], " ");
        let placeholder = format!(
            "[ti:{}]\n[ar:{}]\n# LrcStudio: marked as no-lyrics / instrumental\n",
            safe_title, safe_artist
        );
        writes.push((lyric_path, placeholder.into_bytes()));
    }
    let refs: Vec<(PathBuf, &[u8])> = writes
        .iter()
        .map(|(p, b)| (p.clone(), b.as_slice()))
        .collect();
    commit_folder(&folder, new_folder, &refs)?;
    drop(guard);
    drop(allocation);
    write_library_index(lyrics_dir);
    Ok(folder)
}

fn commit_folder(folder: &Path, create: bool, files: &[(PathBuf, &[u8])]) -> Result<(), String> {
    if create {
        fs::create_dir(folder).map_err(|e| e.to_string())?;
    }
    if let Err(err) = transaction::commit(files) {
        if create {
            // Never remove anything concurrently added by the user.
            let _ = fs::remove_dir(folder);
        }
        return Err(err.to_string());
    }
    Ok(())
}
