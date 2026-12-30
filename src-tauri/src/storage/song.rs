use super::library::exact_folder;
use super::library::next_song_number;
use super::migration::ensure_numbered_folders_once;
use super::{
    atomic_write, format_numbered_folder, parse_folder_number, sanitize_folder_name, transaction,
    write_library_index, LYRIC_FILE, META_FILE, ROMA_FILE, RUBY_FILE, TRANS_FILE,
};
use crate::model::lrc::{
    apply_ruby_lrc_strict, merge_companion_lines, parse_companion_lrc, parse_lrc,
    parse_ruby_companion_lrc, patch_single_line_ruby_lrc, serialize_companion_lrc, serialize_elrc,
    serialize_ruby_lrc,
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
    if content.len() > 4 * 1024 * 1024 || content.trim().is_empty() {
        return Err("Empty file or size exceeds 4 MiB".into());
    }
    let mut updated_offset = None;
    if path.ends_with(LYRIC_FILE) {
        let parsed = parse_lrc(content);
        let orig_parsed = parse_lrc(original);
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
        updated_offset = Some((orig_parsed.offset_ms, parsed.offset_ms, parsed.lyric_type));
    } else if path.ends_with(RUBY_FILE) {
        let pairs = parse_ruby_companion_lrc(content);
        if pairs.is_empty() {
            return Err("No timestamped text".into());
        }
        for (_, text) in pairs {
            crate::model::lrc::parse_inline_ruby_expr(&text)?;
        }
    } else {
        let pairs = parse_companion_lrc(content);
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
            Some(text) => serde_json::from_str::<serde_json::Value>(&text)
                .map_err(|e| format!("meta.json: {e}"))?,
            None => serde_json::to_value(load_song_locked(parent)?.meta).map_err(|e| e.to_string())?,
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
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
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
    super::ensure_regular(&folder.join(META_FILE))?;
    super::ensure_regular(&folder.join(LYRIC_FILE))?;
    let lyric_path = folder.join(LYRIC_FILE);
    let raw_lyric = fs::read_to_string(&lyric_path)
        .map_err(|e| format!("读取 {} 失败: {e}", lyric_path.display()))?;

    let parsed = parse_lrc(&raw_lyric);
    let mut lines = parsed.lines;
    let folder_name = folder
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();

    let mut meta = fs::read_to_string(folder.join(META_FILE))
        .ok()
        .and_then(|s| serde_json::from_str::<SongMeta>(&s).ok())
        .unwrap_or_else(|| SongMeta {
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
        });

    meta.lyric_type = parsed.lyric_type.unwrap_or(meta.lyric_type);
    meta.song_number = parse_folder_number(&folder_name).or(meta.song_number);
    meta.folder_name = folder_name;

    let trans_path = folder.join(TRANS_FILE);
    let ruby_path = folder.join(RUBY_FILE);
    let roma_path = folder.join(ROMA_FILE);

    let mut read_warnings = Vec::new();
    let mut companion = |path: &Path| {
        read_optional(path).unwrap_or_else(|err| {
            read_warnings.push(err);
            None
        })
    };
    if let Some(trans_text) = companion(&trans_path) {
        let pairs = parse_companion_lrc(&trans_text);
        merge_companion_lines(&mut lines, &pairs, true);
    }

    if let Some(roma_text) = companion(&roma_path) {
        let pairs = parse_companion_lrc(&roma_text);
        merge_companion_lines(&mut lines, &pairs, false);
    }

    if let Some(ruby_text) = companion(&ruby_path) {
        apply_ruby_lrc_strict(&mut lines, &ruby_text);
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
    Import { trans: bool, roma: bool },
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
        SaveMode::Import { trans, roma } => (*trans, *roma, false),
        _ => (false, false, false),
    };
    fs::create_dir_all(lyrics_dir).map_err(|e| e.to_string())?;
    ensure_numbered_folders_once(lyrics_dir);
    if lines.is_empty() {
        return Err("No lyric lines".into());
    }
    let allocation = transaction::ALLOCATOR.lock().unwrap_or_else(|e| e.into_inner());
    if let SaveMode::Auto(current) | SaveMode::Search { current, .. } = mode {
        if !current() {
            return Err("Track changed".into());
        }
    }

    // Reuse existing numbered folder if this song is already in the local library!
    let existing = exact_folder(lyrics_dir, &meta.artist, &meta.title)?;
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

    let previous = lyrics_dir.join(&folder_name).join(META_FILE);
    if let Some(json) = read_optional(&previous)? {
        let old: SongMeta = serde_json::from_str(&json).map_err(|e| format!("meta.json: {e}"))?;
        // Legacy metadata stored only the total. Recover its base from the original LRC.
        let legacy = serde_json::from_str::<serde_json::Value>(&json).map_err(|e| e.to_string())?
            .get("embedded_offset_ms").is_none();
        let old_tag = if legacy {
            read_optional(&lyrics_dir.join(&folder_name).join(LYRIC_FILE))?
                .as_deref()
                .and_then(crate::model::lrc::extract_lrc_offset_ms)
        } else { old.embedded_offset_ms };
        let incoming = meta.embedded_offset_ms;
        meta.offset_ms = old.offset_ms;
        replace_embedded_offset(meta, old_tag, incoming);
    }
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

    let files: Vec<_> = writes
        .iter()
        .map(|(path, text)| (path.clone(), text.as_bytes()))
        .collect();
    if let SaveMode::Auto(current) | SaveMode::Search { current, .. } = mode {
        if !current() {
            return Err("Track changed".into());
        }
    }
    commit_folder(&folder, new_folder, &files)?;
    drop(guard);
    drop(allocation);
    write_library_index(lyrics_dir);
    Ok(folder)
}

/// Write only `ruby.lrc` for a song folder.
pub fn save_ruby_file(folder: &Path, lines: &[LyricLine]) -> Result<(), String> {
    let content = serialize_ruby_lrc(lines);
    atomic_write(folder.join(RUBY_FILE), content).map_err(|e| format!("写入 ruby.lrc 失败: {e}"))
}

/// Update ONLY `line_index` inside an existing `ruby.lrc` atomically under `WRITER`, preserving
/// all other lines (including lines with unresolved `Mismatch` status).
pub fn save_single_line_ruby_file(
    folder: &Path,
    lines: &[LyricLine],
    line_index: usize,
) -> Result<(), String> {
    let ruby_path = folder.join(RUBY_FILE);
    let _guard = transaction::WRITER
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    transaction::recover(folder).map_err(|e| e.to_string())?;
    let existing = read_optional(&ruby_path)?;
    let content = patch_single_line_ruby_lrc(existing.as_deref(), lines, line_index);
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
    atomic_write(folder.join(ROMA_FILE), content).map_err(|e| format!("写入 roma.lrc 失败: {e}"))
}

/// Atomically write `ruby.lrc` and/or `roma.lrc` in one journaled transaction.
pub fn save_ruby_and_roma_files(
    folder: &Path,
    lines: &[LyricLine],
    save_ruby: bool,
    save_roma: bool,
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
    let refs: Vec<(PathBuf, &[u8])> = writes.iter().map(|(p, s)| (p.clone(), s.as_bytes())).collect();
    let _guard = transaction::WRITER
        .lock()
        .unwrap_or_else(|e| e.into_inner());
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
    let mut meta: SongMeta = match fs::read_to_string(&meta_path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("meta.json: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => load_song_locked(folder)?.meta,
        Err(e) => return Err(e.to_string()),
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

    let existing = exact_folder(lyrics_dir, artist, title)?;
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
            serde_json::from_str::<SongMeta>(&json).map_err(|e| format!("meta.json: {e}"))?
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
