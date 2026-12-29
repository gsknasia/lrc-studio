use super::*;

fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "lrc-{name}-{}-{}",
        std::process::id(),
        Utc::now().timestamp_nanos_opt().unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    dir
}

#[test]
fn missing_invalid_and_stale_files_are_distinct() {
    let dir = fixture("edit");
    let path = dir.join(TRANS_FILE);
    assert_eq!(read_optional(&path).unwrap(), None);
    fs::write(&path, [255]).unwrap();
    assert!(read_optional(&path).is_err());
    let old = "[00:01.000]old";
    let new = "[00:01.000]new";
    fs::write(&path, old).unwrap();
    for invalid in ["", "   ", "no timestamp"] {
        assert!(save_checked(&path, old, invalid).is_err());
    }
    assert!(save_checked(&path, "", new).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), old);
    save_checked(&path, old, new).unwrap();
    assert_eq!(fs::read_to_string(dir.join("trans.lrc.bak")).unwrap(), old);
    assert_eq!(fs::read_to_string(&path).unwrap(), new);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reimport_and_template_preserve_companions() {
    let root = fixture("import");
    let dir = root.join("00001");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join(LYRIC_FILE), "[00:01.000]text").unwrap();
    let files = [TRANS_FILE, RUBY_FILE, ROMA_FILE];
    let body = "# keep comment\n[00:01.000]text";
    for name in files {
        fs::write(dir.join(name), body).unwrap();
    }
    let mut song = load_song_from_folder(&dir).unwrap();
    export_ai_translation_template(&dir, &song.meta, &song.lines).unwrap();
    let lines = parse_lrc("[00:02.000]new").lines;
    assert_eq!(
        save_song_bundle(&root, &mut song.meta, &lines).unwrap(),
        dir
    );
    for name in files {
        assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), body);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn missing_metadata_rebuilt_but_invalid_metadata_preserved() {
    let dir = fixture("offset");
    fs::write(dir.join(LYRIC_FILE), "[00:01.000]text").unwrap();
    update_song_offset(&dir, -321).unwrap();
    assert_eq!(load_song_from_folder(&dir).unwrap().meta.offset_ms, -321);
    fs::write(dir.join(META_FILE), "{").unwrap();
    assert!(update_song_offset(&dir, 12).is_err());
    assert_eq!(fs::read_to_string(dir.join(META_FILE)).unwrap(), "{");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn staging_failure_leaves_original_untouched() {
    let dir = fixture("stage");
    let path = dir.join(LYRIC_FILE);
    fs::write(&path, "old").unwrap();
    assert!(
        transaction::commit(&[(path.clone(), b"new"), (dir.join("absent/file"), b"bad")]).is_err()
    );
    assert_eq!(fs::read_to_string(path).unwrap(), "old");
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(windows)]
#[test]
fn locked_second_file_rolls_back_first() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = fixture("rollback");
    let a = dir.join(LYRIC_FILE);
    let b = dir.join(TRANS_FILE);
    fs::write(&a, "first").unwrap();
    fs::write(&b, "second").unwrap();
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&b)
        .unwrap();
    assert!(transaction::commit(&[(a.clone(), b"new"), (b.clone(), b"new")]).is_err());
    drop(held);
    assert_eq!(fs::read_to_string(a).unwrap(), "first");
    assert_eq!(fs::read_to_string(b).unwrap(), "second");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn invalid_edit_cannot_strip_timestamps() {
    let dir = fixture("timestamps");
    let path = dir.join(LYRIC_FILE);
    let timed = "[00:01.000]text";
    fs::write(&path, timed).unwrap();
    assert!(save_checked(&path, timed, "untimed").is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), timed);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn no_lyrics_marker_roundtrip_and_toggle() {
    let root = fixture("nolyrics");
    let folder =
        create_no_lyrics_song(&root, "Instrumental Theme", "Composer", "OST", 180_000).unwrap();
    let loaded = load_song_from_folder(&folder).unwrap();
    assert!(loaded.meta.no_lyrics);
    assert!(loaded.lines.is_empty());

    let listed = list_local_songs(&root);
    assert_eq!(listed.len(), 1);
    assert!(listed[0].no_lyrics);

    update_song_no_lyrics(&folder, false).unwrap();
    let reloaded = load_song_from_folder(&folder).unwrap();
    assert!(!reloaded.meta.no_lyrics);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn similar_artist_does_not_claim_existing_song() {
    let root = fixture("identity");
    let first = create_no_lyrics_song(&root, "Echo", "Alpha", "", 0).unwrap();
    let mut meta = load_song_from_folder(&first).unwrap().meta;
    meta.artist = "Alpha Duo".into();
    let lines = parse_lrc("[00:01.000]other").lines;
    let second = save_song_bundle(&root, &mut meta, &lines).unwrap();
    assert_ne!(first, second);
    assert_eq!(load_song_from_folder(&first).unwrap().meta.artist, "Alpha");
    assert_eq!(
        create_no_lyrics_song(&root, "Echo", "Alpha Duo", "", 0).unwrap(),
        second
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn exhausted_numbers_fail_cleanly() {
    let root = fixture("full");
    fs::create_dir(root.join(u32::MAX.to_string())).unwrap();
    assert!(create_no_lyrics_song(&root, "Echo", "Alpha", "", 0).is_err());
    assert!(!root.join("00000").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn broken_translation_does_not_hide_lyrics() {
    let dir = fixture("broken");
    fs::write(dir.join(LYRIC_FILE), "[00:01.000]text").unwrap();
    fs::write(dir.join(ROMA_FILE), "[00:01.000]roman").unwrap();
    fs::write(dir.join(TRANS_FILE), [255]).unwrap();
    let song = load_song_from_folder(&dir).unwrap();
    assert_eq!(song.lines[0].romaji.as_deref(), Some("roman"));
    assert_eq!(song.read_warnings.len(), 1);
    assert!(read_optional(&dir.join(TRANS_FILE)).is_err());
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(windows)]
#[test]
fn locked_roma_rolls_back_entire_import() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = fixture("three");
    let dir = create_no_lyrics_song(&root, "Echo", "Alpha", "", 0).unwrap();
    let mut meta = load_song_from_folder(&dir).unwrap().meta;
    let names = [META_FILE, LYRIC_FILE, TRANS_FILE, ROMA_FILE];
    for name in &names[1..] {
        fs::write(dir.join(name), "[00:01.000]old").unwrap();
    }
    let before = names.map(|n| fs::read(dir.join(n)).unwrap());
    let mut lines = parse_lrc("[00:01.000]new").lines;
    lines[0].translation = Some("new".into());
    lines[0].romaji = Some("new".into());
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(dir.join(ROMA_FILE))
        .unwrap();
    let opts = SaveMode::Import {
        trans: true,
        roma: true,
    };
    assert!(save_bundle(&root, &mut meta, &lines, opts).is_err());
    drop(lock);
    assert_eq!(before, names.map(|n| fs::read(dir.join(n)).unwrap()));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn interrupted_bundle_recovers_before_read_and_preserves_external_changes() {
    let dir = fixture("crash");
    let marker = dir.join(".lrcstudio-pending.json");
    let main = dir.join(LYRIC_FILE);
    fs::write(dir.join("lyric.lrc.bak"), "[00:01.000]old").unwrap();
    fs::write(&main, "[00:01.000]external").unwrap();
    fs::write(&marker,r#"[{"name":"lyric.lrc","existed":true,"replacement":"[00:01.000]new"},{"name":"trans.lrc","existed":false,"replacement":"new"}]"#).unwrap();
    fs::write(dir.join(TRANS_FILE), "new").unwrap();
    assert!(load_song_from_folder(&dir).is_err());
    assert!(marker.exists());
    assert_eq!(fs::read_to_string(dir.join(TRANS_FILE)).unwrap(), "new");
    assert_eq!(fs::read_to_string(&main).unwrap(), "[00:01.000]external");
    fs::write(&main, "[00:01.000]new").unwrap();
    let song = load_song_from_folder(&dir).unwrap();
    assert_eq!(song.lines[0].text, "old");
    assert!(!marker.exists() && !dir.join(TRANS_FILE).exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn duplicate_bundle_paths_are_rejected_before_backup_or_recovery() {
    let dir = fixture("duplicates");
    let path = dir.join(LYRIC_FILE);
    fs::write(&path, "original").unwrap();
    let _guard = transaction::WRITER.lock().unwrap_or_else(|e| e.into_inner());
    assert!(transaction::commit(&[(path.clone(), b"a"), (path.clone(), b"b")]).is_err());
    assert!(!dir.join("lyric.lrc.bak").exists());
    let entry = r#"{"name":"lyric.lrc","existed":false,"replacement":"original"}"#;
    let marker = dir.join(".lrcstudio-pending.json");
    fs::write(&marker, format!("[{entry},{entry}]")).unwrap();
    assert!(transaction::recover(&dir).is_err());
    assert!(marker.exists());
    assert_eq!(fs::read_to_string(path).unwrap(), "original");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn backups_retain_three_previous_versions() {
    let dir = fixture("history");
    for body in ["a", "b", "c", "d", "e", "e"] {
        atomic_write(dir.join(LYRIC_FILE), body).unwrap();
    }
    for (suffix, expected) in [(".bak", "d"), (".bak.1", "c"), (".bak.2", "b")] {
        assert_eq!(
            fs::read_to_string(dir.join(format!("lyric.lrc{suffix}"))).unwrap(),
            expected
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn stale_fetch_or_late_result_cannot_replace_local_song() {
    let root = fixture("fetch");
    let dir = create_no_lyrics_song(&root, "Echo", "Alpha", "", 0).unwrap();
    let mut meta = load_song_from_folder(&dir).unwrap().meta;
    let lines = parse_lrc("[00:01.000]fetched").lines;
    let before = fs::read(dir.join(LYRIC_FILE)).unwrap();
    assert_eq!(
        save_bundle(&root, &mut meta, &lines, SaveMode::Auto(&|| true)).unwrap(),
        dir
    );
    assert_eq!(fs::read(dir.join(LYRIC_FILE)).unwrap(), before);
    meta.title = "Next".into();
    assert!(save_bundle(&root, &mut meta, &lines, SaveMode::Auto(&|| false)).is_err());
    assert!(find_local_song_folder(&root, "Alpha", "Next").is_none());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn another_songs_recovery_conflict_does_not_block_a_save() {
    let root = fixture("isolation");
    let first = create_no_lyrics_song(&root, "One", "Artist", "", 0).unwrap();
    fs::write(first.join(".lrcstudio-pending.json"), "invalid").unwrap();
    assert!(load_song_from_folder(&first).is_err());
    assert!(create_no_lyrics_song(&root, "One", "Artist", "", 0).is_err());
    let second = create_no_lyrics_song(&root, "Two", "Artist", "", 0).unwrap();
    assert_ne!(first, second);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn import_replaces_embedded_offset_without_losing_calibration() {
    let root = fixture("reimport-offset");
    let dir = create_no_lyrics_song(&root, "Echo", "Alpha", "", 0).unwrap();
    let mut meta = load_song_from_folder(&dir).unwrap().meta;
    meta.no_lyrics = false;
    let path = dir.join(LYRIC_FILE);
    for (tag, expected, base) in [
        (Some(175), 175, 175),
        (Some(-50), 50, -50),
        (None, 100, 0),
        (Some(0), 100, 0),
    ] {
        meta.embedded_offset_ms = tag;
        meta.offset_ms = tag.unwrap_or_default();
        let lines = parse_lrc("[00:01.00]text").lines;
        save_song_bundle(&root, &mut meta, &lines).unwrap();
        let loaded = load_song_from_folder(&dir).unwrap();
        assert_eq!(loaded.meta.offset_ms, expected);
        assert_eq!(
            parse_lrc(&fs::read_to_string(&path).unwrap()).offset_ms,
            tag.map(|_| base)
        );
        if tag == Some(175) {
            update_song_offset(&dir, 275).unwrap();
            // Simulate a library written before the embedded offset field existed.
            let mut json: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(dir.join(META_FILE)).unwrap()).unwrap();
            json.as_object_mut().unwrap().remove("embedded_offset_ms");
            fs::write(dir.join(META_FILE), json.to_string()).unwrap();
        }
    }
    let original = fs::read_to_string(&path).unwrap();
    let edited = original.replace("[offset:0]", "[offset : +200]");
    save_checked(&path, &original, &edited).unwrap();
    assert_eq!(load_song_from_folder(&dir).unwrap().meta.offset_ms, 300);
    save_checked(&path, &edited, "[00:01.00]text").unwrap();
    assert_eq!(load_song_from_folder(&dir).unwrap().meta.offset_ms, 100);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn reset_calibration_preserves_embedded_offsets_and_skips_corruption() {
    let root = fixture("reset-library");
    for (name, text, expected) in [
        ("positive", "[offset:175]\n[00:01.00]row", 175),
        ("negative", "[offset:-75]\n[00:01.00]row", -75),
        ("plain", "[00:01.00]row", 0),
    ] {
        let dir = create_no_lyrics_song(&root, name, "A", "", 0).unwrap();
        fs::write(dir.join(LYRIC_FILE), text).unwrap();
        update_song_offset(&dir, if expected == 175 {0} else {800}).unwrap();
        let result = reset_library_offsets(&root).unwrap();
        assert_eq!(result.changed.len(), 1);
        assert_eq!(load_song_from_folder(&dir).unwrap().meta.offset_ms, expected);
        assert_eq!(fs::read_to_string(dir.join(LYRIC_FILE)).unwrap(), text);
        assert!(dir.join("meta.json.bak").exists());
    }
    let broken = create_no_lyrics_song(&root, "broken", "A", "", 0).unwrap();
    fs::write(broken.join(META_FILE), "{").unwrap();
    let result = reset_library_offsets(&root).unwrap();
    assert!(result.changed.is_empty());
    assert_eq!(result.skipped.len(), 1);
    assert_eq!(fs::read_to_string(broken.join(META_FILE)).unwrap(), "{");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn corrupt_settings_fall_back_without_overwriting_original() {
    let root = fixture("config-backup");
    let mut expected = load_settings(&root);
    expected.language = "ja".into();
    save_settings(&root, &expected).unwrap();
    fs::write(root.join("settings.json.bak.1"), fs::read(root.join("settings.json")).unwrap()).unwrap();
    fs::write(root.join("settings.json.bak"), "{}").unwrap();
    fs::write(root.join("settings.json"), "{").unwrap();
    assert_eq!(load_settings(&root).language, "ja");
    assert_eq!(fs::read_to_string(root.join("settings.json")).unwrap(), "{");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn older_settings_keep_user_fields_and_fill_defaults() {
    let root = fixture("config-legacy");
    fs::write(root.join("settings.json"), "\u{feff}{\"ui_scale\":9,\"animation_fps_limit\":42,\"overlay\":{\"visible\":false},\"player_offsets\":{\"qqmusic\":-125}}").unwrap();
    let settings = load_settings(&root);
    assert!(!settings.overlay.visible);
    assert_eq!(settings.ui_scale, 1.8);
    assert_eq!(settings.animation_fps_limit, 120);
    assert_eq!(settings.global_offset_for_key("qqmusic"), -125);
    assert_eq!(settings.global_offset_for_key("applemusic"), 0);
    assert_eq!(Path::new(&settings.lyrics_dir), root.join("lyrics"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn local_artist_and_duration_are_checked_with_or_without_index() {
    let root = fixture("local-identity");
    for (i, (artist, wrong)) in [
        ("AIKA", "Maika"),
        ("Eve", "Steve"),
        ("Ado", "Shadow"),
        ("AIKA", ""),
    ]
    .into_iter()
    .enumerate()
    {
        let title = format!("Blush {i}");
        create_no_lyrics_song(&root, &title, wrong, "", 180000).unwrap();
        assert!(find_local_song_folder(&root, artist, &title).is_none());
        fs::remove_file(root.join(INDEX_FILE)).unwrap();
        assert!(find_local_song_folder(&root, artist, &title).is_none());
    }
    let path = create_no_lyrics_song(&root, "Blush", "AIKA", "", 180000).unwrap();
    assert_eq!(
        find_local_song_folder(&root, "aika", "Blush"),
        Some(path.clone())
    );
    assert!(find_local_recording(&root, "AIKA", "Blush", "", 220000).is_err());
    let before = fs::read(path.join(META_FILE)).unwrap();
    assert!(find_local_song_folder(&root, "Maika", "Blush").is_none());
    assert_eq!(fs::read(path.join(META_FILE)).unwrap(), before);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn local_index_cannot_override_metadata_or_choose_between_duplicates() {
    let root = fixture("local-ambiguity");
    let first = create_no_lyrics_song(&root, "Echo", "Alpha", "", 180000).unwrap();
    let second = create_no_lyrics_song(&root, "Echo", "Beta", "", 180000).unwrap();
    let stale = fs::read(root.join(INDEX_FILE)).unwrap();
    fs::copy(first.join(META_FILE), second.join(META_FILE)).unwrap();
    assert!(find_local_song_folder(&root, "Beta", "Echo").is_none());
    assert!(find_local_recording(&root, "Alpha", "Echo", "", 180000).is_err());
    assert_eq!(fs::read(root.join(INDEX_FILE)).unwrap(), stale);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn search_replaces_only_selected_nonempty_companions() {
    let root = fixture("search-options");
    let folder = create_no_lyrics_song(&root, "Echo", "Alpha", "", 0).unwrap();
    let mut meta = load_song_from_folder(&folder).unwrap().meta;
    let mut lines = parse_lrc("[00:01.000]歌").lines;
    let mode = |trans, roma, ruby| SaveMode::Search {
        trans, roma, ruby, current: &|| true,
    };
    for (value, options) in [
        ("old", mode(false, false, false)),
        ("new", mode(true, false, true)),
    ] {
        lines[0].translation = Some(value.into());
        lines[0].romaji = Some(value.into());
        lines[0].rubies = vec![crate::model::RubySpan {
            char_start: 0,
            char_end: 1,
            base: "歌".into(),
            reading: value.into(),
        }];
        save_bundle(&root, &mut meta, &lines, options).unwrap();
    }
    let read = |file: &str| fs::read_to_string(folder.join(file)).unwrap();
    assert!(read(TRANS_FILE).contains("new"));
    assert!(read(ROMA_FILE).contains("old"));
    assert!(read(RUBY_FILE).contains("new"));
    save_bundle(&root, &mut meta, &lines, mode(false, true, false)).unwrap();
    let files = [TRANS_FILE, ROMA_FILE, RUBY_FILE];
    let saved = files.map(read);
    assert!(saved[1].contains("new"));
    let empty = parse_lrc("[00:01.000]other").lines;
    save_bundle(&root, &mut meta, &empty, mode(true, true, true)).unwrap();
    assert_eq!(files.map(read), saved);
    assert!(read(LYRIC_FILE).contains("other"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn theme_and_force_seek_are_opt_in_for_existing_settings() {
    use crate::model::UiTheme;
    let root = fixture("seek-theme");
    let mut old = serde_json::to_value(load_settings(&root)).unwrap();
    old.as_object_mut().unwrap().remove("ui_theme");
    old.as_object_mut().unwrap().remove("force_smtc_seek");
    fs::write(root.join("settings.json"), old.to_string()).unwrap();
    let mut settings = load_settings(&root);
    assert!(!settings.force_smtc_seek);
    assert_eq!(settings.ui_theme, UiTheme::Dark);
    settings.force_smtc_seek = true;
    for theme in [UiTheme::Light, UiTheme::System] {
        settings.ui_theme = theme;
        save_settings(&root, &settings).unwrap();
        let loaded = load_settings(&root);
        assert!(loaded.force_smtc_seek);
        assert_eq!(loaded.ui_theme, settings.ui_theme);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn stale_index_title_and_mixed_case_import_use_the_same_folder() {
    let root = fixture("renamed");
    let dir = create_no_lyrics_song(&root, "Before", "Artist", "", 0).unwrap();
    let path = dir.join(META_FILE);
    let mut meta = load_song_from_folder(&dir).unwrap().meta;
    meta.title = "After".into();
    fs::write(&path, serde_json::to_vec(&meta).unwrap()).unwrap();
    assert_eq!(find_local_song_folder(&root, "Artist", "After"), Some(dir.clone()));
    assert_eq!(create_no_lyrics_song(&root, "after", "artist", "", 0).unwrap(), dir);
    assert_eq!(list_local_songs(&root).len(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn migration_preserves_invalid_metadata_and_derives_offset_from_lyrics() {
    let root = fixture("legacy");
    let broken = root.join("Credit - Broken");
    let good = root.join("Credit - Song");
    for dir in [&good, &broken] {
        fs::create_dir(dir).unwrap();
        fs::write(dir.join(LYRIC_FILE), "[offset:-25]\n[00:01.000]line").unwrap();
    }
    fs::write(broken.join(META_FILE), "{").unwrap();
    ensure_numbered_folders(&root);
    assert_eq!(fs::read_to_string(broken.join(META_FILE)).unwrap(), "{");
    let songs = list_local_songs(&root);
    let meta = songs.iter().find(|s| s.title == "Song").unwrap();
    assert_eq!((meta.offset_ms, meta.embedded_offset_ms), (-25, Some(-25)));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn raw_save_reconciles_external_offset_and_lyric_type() {
    let root = fixture("raw-calibration");
    let folder = create_no_lyrics_song(&root, "Song", "Artist", "", 0).unwrap();
    let file = folder.join(LYRIC_FILE);
    let original = "[offset:100]\n[00:01.000]a";
    fs::write(&file, original).unwrap();
    update_song_offset(&folder, 150).unwrap();
    let edited = "[offset:500]\n[00:01.000]a";
    fs::write(&file, edited).unwrap();
    save_checked(&file, edited, "[offset:500]\n[00:01.000]b").unwrap();
    let meta = load_song_from_folder(&folder).unwrap().meta;
    assert_eq!((meta.offset_ms, meta.embedded_offset_ms), (550, Some(500)));
    let index: BTreeMap<String, LibraryIndexEntry> =
        serde_json::from_slice(&fs::read(root.join(INDEX_FILE)).unwrap()).unwrap();
    assert!(matches!(index["00001"].lyric_type, crate::model::LyricType::Line));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn corrupt_settings_survive_repeated_geometry_saves() {
    let root = fixture("quarantine");
    let config = load_settings(&root);
    fs::write(root.join("settings.json"), [0xff, 0x80]).unwrap();
    for _ in 0..5 { save_settings(&root, &config).unwrap(); }
    let copy = fs::read_dir(&root).unwrap().flatten().find(|e|
        e.file_name().to_string_lossy().starts_with("settings.json.corrupt-")).unwrap();
    assert_eq!(fs::read(copy.path()).unwrap(), [0xff, 0x80]);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn stale_probe_and_parallel_dictionary_updates() {
    let root = fixture("dictionary");
    fs::write(root.join(format!(".lrcstudio_write_probe_{}.tmp", std::process::id())), "hold").unwrap();
    assert!(dir_is_writable(&root));
    std::thread::scope(|scope| {
        for surface in ["花", "月", "風", "桜"] {
            let root = &root;
            scope.spawn(move || upsert_custom_reading(root, surface, surface).unwrap());
        }
    });
    let dict = load_custom_readings(&root);
    for surface in ["花", "月", "風", "桜"] { assert_eq!(dict[surface], surface); }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn failed_import_without_translation_does_not_allocate_a_folder() {
    let root = fixture("failed-import");
    let dir = create_no_lyrics_song(&root, "First", "A", "", 0).unwrap();
    let mut meta = load_song_from_folder(&dir).unwrap().meta;
    meta.title = "Second".into();
    assert!(save_bundle(&root, &mut meta, &parse_lrc("[00:01.00]a").lines,
        SaveMode::Import {trans: true, roma: false}).is_err());
    assert!(!root.join("00002").exists());
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn atomic_ruby_and_roma_rolls_back_when_second_file_is_locked() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = fixture("ruby-roma-atomic");
    let dir = create_no_lyrics_song(&root, "Song", "Artist", "", 0).unwrap();
    fs::write(dir.join(LYRIC_FILE), "[00:01.000]漢字\n").unwrap();
    fs::write(dir.join(RUBY_FILE), "[00:01.000]{漢字|ふるい}\n").unwrap();
    fs::write(dir.join(ROMA_FILE), "[00:01.000]furui\n").unwrap();

    let mut lines = parse_lrc("[00:01.000]漢字\n").lines;
    lines[0].rubies.push(crate::model::RubySpan {
        char_start: 0,
        char_end: 2,
        base: "漢字".into(),
        reading: "かんじ".into(),
    });
    lines[0].romaji = Some("kanji".into());

    let hold = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(dir.join(ROMA_FILE))
        .unwrap();
    assert!(save_ruby_and_roma_files(&dir, &lines, true, true).is_err());
    drop(hold);
    assert_eq!(
        fs::read_to_string(dir.join(RUBY_FILE)).unwrap(),
        "[00:01.000]{漢字|ふるい}\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join(ROMA_FILE)).unwrap(),
        "[00:01.000]furui\n"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn elrc_roundtrip_strips_header_newlines_and_preserves_word_pauses() {
    let mut song = parse_lrc("[00:01.000]<00:01.000>A<00:01.300><00:02.000>B<00:02.500>\n");
    let mut meta = crate::model::SongMeta {
        title: "Line1\nLine2".into(),
        artist: "Art\rist".into(),
        album: "Alb\r\num".into(),
        duration_ms: 0,
        source: "local".into(),
        source_id: None,
        offset_ms: 0,
        embedded_offset_ms: None,
        lyric_type: crate::model::LyricType::Verbatim,
        folder_name: "00001".into(),
        song_number: Some(1),
        updated_at: String::new(),
        cover_url: None,
        no_lyrics: false,
    };
    let serialized = crate::model::lrc::serialize_elrc(&meta, &song.lines);
    assert!(serialized.contains("[ti:Line1 Line2]\n"));
    assert!(serialized.contains("[ar:Art ist]\n"));
    let reparsed = parse_lrc(&serialized);
    assert_eq!(reparsed.lines.len(), 1);
    assert_eq!(reparsed.lines[0].words.len(), 2);
    assert_eq!(reparsed.lines[0].words[0].duration_ms, 300);
    assert_eq!(reparsed.lines[0].words[1].start_ms, 2000);
    assert_eq!(reparsed.lines[0].words[1].duration_ms, 500);
    meta.title = "ok".into();
    song.lines.clear();
    let _ = (meta, song);
}
