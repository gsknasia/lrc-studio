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
        current: &|| true,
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
    assert_eq!(settings.animation_fps_limit, 42);
    assert_eq!(settings.global_offset_for_key("qqmusic"), -125);
    assert_eq!(settings.global_offset_for_key("applemusic"), 0);
    assert_eq!(Path::new(&settings.lyrics_dir), root.join("lyrics"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn fps_slider_values_survive_settings_reload() {
    let root = fixture("fps-slider");
    for (raw, expected) in [("0", 0), ("30", 30), ("239", 239), ("400", 400), ("401", 0), ("3", 30), ("-2", 120), ("999999999999", 0)] {
        fs::write(root.join("settings.json"), format!(r#"{{"animation_fps_limit":{raw},"language":"ja"}}"#)).unwrap();
        let setting = load_settings(&root);
        assert_eq!(setting.animation_fps_limit, expected);
        assert_eq!(setting.language, "ja");
    }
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
        SaveMode::Import {trans: true, roma: false, current: &|| true}).is_err());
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

#[test]
fn distinct_recordings_with_same_title_and_artist_get_separate_folders_and_no_lyrics_isolation() {
    // Audit H1: Studio (180s) vs Live (260s) share title & artist but must never overwrite each other.
    use crate::model::{LyricType, SongMeta};
    let root = fixture("audit_h1_distinct_recordings");
    let studio_lines = parse_lrc("[00:01.000]original studio\n").lines;
    let mut studio_meta = SongMeta {
        title: "Same Title".into(),
        artist: "Artist".into(),
        album: "Studio".into(),
        duration_ms: 180_000,
        source: "netease".into(),
        source_id: Some("1001".into()),
        offset_ms: 150,
        embedded_offset_ms: Some(0),
        lyric_type: LyricType::Line,
        folder_name: String::new(),
        song_number: None,
        updated_at: String::new(),
        cover_url: None,
        no_lyrics: false,
    };
    let studio_dir = save_song_bundle(&root, &mut studio_meta, &studio_lines).unwrap();

    let live_lines = parse_lrc("[00:01.000]live lyrics\n").lines;
    let mut live_meta = SongMeta {
        title: "Same Title".into(),
        artist: "Artist".into(),
        album: "Live".into(),
        duration_ms: 260_000,
        source: "netease".into(),
        source_id: Some("2002".into()),
        offset_ms: 0,
        embedded_offset_ms: Some(0),
        lyric_type: LyricType::Line,
        folder_name: String::new(),
        song_number: None,
        updated_at: String::new(),
        cover_url: None,
        no_lyrics: false,
    };
    let live_dir = save_song_bundle(&root, &mut live_meta, &live_lines).unwrap();
    assert_ne!(studio_dir, live_dir, "Studio and Live must use distinct song folders");
    assert_eq!(load_song_from_folder(&studio_dir).unwrap().lines[0].text, "original studio");
    assert_eq!(load_song_from_folder(&live_dir).unwrap().lines[0].text, "live lyrics");

    // Marking a 3rd acoustic/instrumental version as no-lyrics must not overwrite Studio or Live.
    let inst_dir = create_no_lyrics_song(&root, "Same Title", "Artist", "Instrumental EP", 310_000).unwrap();
    assert_ne!(inst_dir, studio_dir);
    assert_ne!(inst_dir, live_dir);
    assert!(!load_song_from_folder(&studio_dir).unwrap().meta.no_lyrics);
    assert!(load_song_from_folder(&inst_dir).unwrap().meta.no_lyrics);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn external_offset_edit_and_companion_offset_sync_on_hot_reload() {
    // Audit M3 + M6
    use crate::model::{LyricType, SongMeta};
    let root = fixture("audit_m3_m6_offset_reload");
    let lines = parse_lrc("[offset:100]\n[00:10.000]Example\n").lines;
    let mut meta = SongMeta {
        title: "Offset Song".into(),
        artist: "Tester".into(),
        album: String::new(),
        duration_ms: 180_000,
        source: "local".into(),
        source_id: None,
        offset_ms: 300,
        embedded_offset_ms: Some(100),
        lyric_type: LyricType::Line,
        folder_name: String::new(),
        song_number: None,
        updated_at: String::new(),
        cover_url: None,
        no_lyrics: false,
    };
    let dir = save_song_bundle(&root, &mut meta, &lines).unwrap();

    // Externally change `[offset:100]` -> `[offset:500]` (manual calibration +200ms preserved -> 700ms).
    fs::write(dir.join(LYRIC_FILE), "[offset:500]\n[00:10.000]Example\n").unwrap();
    // Companion trans.lrc has independent `[offset:1000]` (+500ms relative to lyric's 500ms -> 10.5s matches 10.0s).
    fs::write(dir.join(TRANS_FILE), "[offset:1000]\n[00:10.500]示例\n").unwrap();

    let reloaded = load_song_from_folder(&dir).unwrap();
    assert_eq!(reloaded.meta.embedded_offset_ms, Some(500));
    assert_eq!(reloaded.meta.offset_ms, 700);
    assert_eq!(reloaded.lines[0].translation.as_deref(), Some("示例"));

    // Explicit `[offset:0]` restores manual calibration +200ms -> 200ms.
    fs::write(dir.join(LYRIC_FILE), "[offset:0]\n[00:10.000]Example\n").unwrap();
    let zeroed = load_song_from_folder(&dir).unwrap();
    assert_eq!(zeroed.meta.embedded_offset_ms, Some(0));
    assert_eq!(zeroed.meta.offset_ms, 200);

    // Removing `[offset]` tag also leaves manual calibration +200ms intact.
    fs::write(dir.join(LYRIC_FILE), "[00:10.000]Example\n").unwrap();
    let removed = load_song_from_folder(&dir).unwrap();
    assert_eq!(removed.meta.embedded_offset_ms, None);
    assert_eq!(removed.meta.offset_ms, 200);

    fs::remove_dir_all(root).unwrap();
}

#[test]
fn corrupt_meta_json_emits_warning_recovers_backup_and_preserves_original() {
    // Audit M8
    use crate::model::{LyricType, SongMeta};
    let root = fixture("audit_m8_corrupt_meta");
    let lines = parse_lrc("[00:01.000]Hello\n").lines;
    let mut meta = SongMeta {
        title: "Meta Song".into(),
        artist: "Tester".into(),
        album: "Album A".into(),
        duration_ms: 215_000,
        source: "netease".into(),
        source_id: Some("999".into()),
        offset_ms: 250,
        embedded_offset_ms: Some(0),
        lyric_type: LyricType::Line,
        folder_name: String::new(),
        song_number: None,
        updated_at: String::new(),
        cover_url: None,
        no_lyrics: false,
    };
    let dir = save_song_bundle(&root, &mut meta, &lines).unwrap();
    // Create a `.bak` via an offset update, then corrupt `meta.json`.
    super::update_song_offset(&dir, 350).unwrap();
    fs::write(dir.join(META_FILE), "{corrupt json!!!").unwrap();

    let loaded = load_song_from_folder(&dir).unwrap();
    assert!(!loaded.read_warnings.is_empty(), "corrupt meta.json must produce a read warning");
    assert_eq!(loaded.meta.duration_ms, 215_000, "backup meta.json should restore duration_ms");
    assert_eq!(fs::read_to_string(dir.join(META_FILE)).unwrap(), "{corrupt json!!!", "original corrupt file must not be silently overwritten");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn provider_ids_separate_near_identical_recordings_but_lyric_formats_do_not() {
    let root = fixture("provider_ids");
    let dir = create_no_lyrics_song(&root, "Same", "Artist", "Album", 180_000).unwrap();
    let mut a = load_song_from_folder(&dir).unwrap().meta;
    a.no_lyrics = false;
    a.source = "qqmusic-lrc".into();
    a.source_id = Some("101:AAA".into());
    let original = parse_lrc("[00:01]original").lines;
    let first = save_song_bundle(&root, &mut a, &original).unwrap();
    let mut b = a.clone();
    b.source = "qqmusic-qrc".into();
    b.source_id = Some("102:BBB".into());
    b.duration_ms += 800;
    let other = save_song_bundle(&root, &mut b, &parse_lrc("[00:01]other").lines).unwrap();
    assert_ne!(first, other);
    assert_eq!(load_song_from_folder(&first).unwrap().lines[0].text, "original");
    a.source = "qqmusic-qrc".into();
    assert_eq!(save_song_bundle(&root, &mut a, &original).unwrap(), first);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn generated_companions_share_main_timeline_with_nonzero_offset() {
    let root = fixture("generated_companions");
    let dir = create_no_lyrics_song(&root, "Example", "Artist", "", 0).unwrap();
    let mut meta = load_song_from_folder(&dir).unwrap().meta;
    meta.no_lyrics = false;
    meta.offset_ms = 500;
    meta.embedded_offset_ms = Some(500);
    let mut lines = parse_lrc("[00:10.000]漢字").lines;
    lines[0].translation = Some("译文".into());
    lines[0].romaji = Some("kanji".into());
    crate::model::lrc::apply_ruby_lrc_strict(&mut lines, "[00:10.000]{漢字|かんじ}");
    save_song_bundle(&root, &mut meta, &lines).unwrap();
    let loaded = load_song_from_folder(&dir).unwrap();
    assert_eq!(loaded.lines[0].translation.as_deref(), Some("译文"));
    assert_eq!(loaded.lines[0].romaji.as_deref(), Some("kanji"));
    assert!(!loaded.lines[0].rubies.is_empty());
    // Explicit zero is independent; it must be remapped exactly once.
    fs::write(dir.join(TRANS_FILE), "[offset:0]\n[00:09.500]独立译文").unwrap();
    assert_eq!(load_song_from_folder(&dir).unwrap().lines[0].translation.as_deref(), Some("独立译文"));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn settings_revision_is_process_local_even_for_legacy_files() {
    let root = fixture("settings_revision");
    let mut settings = load_settings(&root);
    settings.revision = 16;
    save_settings(&root, &settings).unwrap();
    let path = root.join("settings.json");
    let mut json: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert!(json.get("revision").is_none());
    json["revision"] = 16.into();
    fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    assert_eq!(load_settings(&root).revision, 0);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn recoverable_metadata_is_used_for_lookup_and_not_overwritten() {
    let root = fixture("backup_lookup");
    let dir = create_no_lyrics_song(&root, "Song", "Artist", "Album", 180_000).unwrap();
    let mut meta = load_song_from_folder(&dir).unwrap().meta;
    meta.no_lyrics = false;
    let lines = parse_lrc("[00:01]original").lines;
    save_song_bundle(&root, &mut meta, &lines).unwrap();
    update_song_offset(&dir, 250).unwrap();
    fs::write(dir.join(META_FILE), "{broken").unwrap();
    assert_eq!(find_local_song_folder(&root, "Artist", "Song"), Some(dir.clone()));
    assert!(load_local_recording(&root, "Artist", "Song", "Album", 180_000).unwrap().is_some());
    assert!(save_song_bundle(&root, &mut meta, &parse_lrc("[00:01]new").lines).is_err());
    assert_eq!(fs::read_to_string(dir.join(META_FILE)).unwrap(), "{broken");
    assert_eq!(load_song_from_folder(&dir).unwrap().lines[0].text, "original");
    assert_eq!(list_local_songs(&root).len(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn generated_bundle_rejects_unreadable_output_before_writing() {
    let root = fixture("oversized_generated_bundle");
    let dir = create_no_lyrics_song(&root, "Song", "Artist", "", 0).unwrap();
    let mut meta = load_song_from_folder(&dir).unwrap().meta;
    meta.no_lyrics = false;
    let good = parse_lrc("[00:01]original").lines;
    save_song_bundle(&root, &mut meta, &good).unwrap();
    let mut bad = good.clone();
    bad[0].text = "x".repeat(crate::model::lrc::MAX_LRC_LINE_BYTES + 1);
    assert!(save_song_bundle(&root, &mut meta, &bad).is_err());
    assert_eq!(load_song_from_folder(&dir).unwrap().lines[0].text, "original");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn oversized_existing_song_file_and_backup_are_not_replaced() {
    let dir = fixture("oversized_transaction_input");
    let path = dir.join(LYRIC_FILE);
    fs::write(&path, "original").unwrap();
    let backup = dir.join("lyric.lrc.bak");
    let file = fs::File::create(&backup).unwrap();
    file.set_len((crate::model::lrc::MAX_LYRIC_FILE_BYTES + 1) as u64).unwrap();
    drop(file);
    assert!(atomic_write(&path, "new").is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "original");
    assert_eq!(fs::metadata(&backup).unwrap().len(), (crate::model::lrc::MAX_LYRIC_FILE_BYTES + 1) as u64);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn import_checks_target_again_at_commit_boundary() {
    use std::cell::Cell;
    let root = fixture("import-target-changed");
    let dir = create_no_lyrics_song(&root, "First", "A", "", 0).unwrap();
    let mut meta = load_song_from_folder(&dir).unwrap().meta;
    let before = [META_FILE, LYRIC_FILE].map(|name| fs::read(dir.join(name)).unwrap());
    let calls = Cell::new(0);
    let current = || {
        calls.set(calls.get() + 1);
        calls.get() < 3
    };
    let lines = parse_lrc("[00:01.000]new").lines;
    assert!(save_bundle(&root, &mut meta, &lines, SaveMode::Import {
        trans: false, roma: false, current: &current,
    }).is_err());
    assert_eq!(calls.get(), 3);
    assert_eq!([META_FILE, LYRIC_FILE].map(|name| fs::read(dir.join(name)).unwrap()), before);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn companion_offset_preservation_uses_disk_base_and_equivalent_zero() {
    let root = fixture("companion_offset_disk");
    let folder = create_no_lyrics_song(&root, "Song", "Artist", "", 0).unwrap();
    let mut meta = load_song_from_folder(&folder).unwrap().meta;
    meta.no_lyrics = false;
    let mut lines = parse_lrc("[00:01.000]line").lines;
    lines[0].translation = Some("translation".into());
    save_song_bundle(&root, &mut meta, &lines).unwrap();
    let trans = folder.join(TRANS_FILE);
    let original_trans = fs::read_to_string(&trans).unwrap();

    // Missing and explicit zero are the same effective timeline: keep the
    // untagged companion linked to the main lyric instead of pinning a new tag.
    meta.embedded_offset_ms = Some(0);
    save_song_bundle(&root, &mut meta, &lines).unwrap();
    assert_eq!(fs::read_to_string(&trans).unwrap(), original_trans);

    // Metadata has deliberately not caught up with the external edit.
    let lyric_file = folder.join(LYRIC_FILE);
    let lyric = fs::read_to_string(&lyric_file).unwrap();
    fs::write(&lyric_file, lyric.replace("[offset:0]", "[offset:700]")).unwrap();
    fs::write(folder.join(ROMA_FILE), [0xff]).unwrap();
    fs::write(folder.join(RUBY_FILE), "bad draft without timestamp").unwrap();

    meta.embedded_offset_ms = None;
    save_song_bundle(&root, &mut meta, &lines).unwrap();
    assert!(fs::read_to_string(&trans).unwrap().starts_with("[offset:700]\n"));
    assert_eq!(fs::read(folder.join(ROMA_FILE)).unwrap(), vec![0xff]);
    assert_eq!(fs::read_to_string(folder.join(RUBY_FILE)).unwrap(), "bad draft without timestamp");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn retained_oversized_companion_does_not_prevent_main_replacement() {
    use crate::model::lrc::MAX_LYRIC_FILE_BYTES;
    let root = fixture("retained_oversized_companion");
    let folder = create_no_lyrics_song(&root, "Song", "Artist", "", 0).unwrap();
    let mut meta = load_song_from_folder(&folder).unwrap().meta;
    meta.no_lyrics = false;
    meta.embedded_offset_ms = Some(500);
    let lines = parse_lrc("[00:01]old").lines;
    save_song_bundle(&root, &mut meta, &lines).unwrap();
    let companion = folder.join(TRANS_FILE);
    let text = format!("[00:01]original\n#{}", "x".repeat(MAX_LYRIC_FILE_BYTES - 17));
    assert!(text.len() <= MAX_LYRIC_FILE_BYTES);
    fs::write(&companion, &text).unwrap();
    meta.embedded_offset_ms = None;
    let new = parse_lrc("[00:01]replaced").lines;
    save_song_bundle(&root, &mut meta, &new).unwrap();
    assert_eq!(fs::read_to_string(&companion).unwrap(), text);
    assert_eq!(load_song_from_folder(&folder).unwrap().lines[0].text, "replaced");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn missing_metadata_still_preserves_old_disk_companion_offset() {
    let root = fixture("missing_metadata_offset");
    let folder = root.join("00001");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join(LYRIC_FILE), "[ti:Song]\n[ar:Artist]\n[offset:900]\n[00:01]old").unwrap();
    fs::write(folder.join(TRANS_FILE), "[00:01]retained").unwrap();
    let mut incoming = load_song_from_folder(&folder).unwrap().meta;
    incoming.embedded_offset_ms = Some(0);
    incoming.offset_ms = 0;
    assert_eq!(save_song_bundle(&root, &mut incoming, &parse_lrc("[00:01]new").lines).unwrap(), folder);
    assert_eq!(fs::read_to_string(folder.join(TRANS_FILE)).unwrap(), "[offset:900]\n[00:01]retained");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn bom_metadata_supports_calibration_and_no_lyrics_reuse() {
    let root = fixture("bom_metadata_updates");
    let folder = create_no_lyrics_song(&root, "Song", "Artist", "", 0).unwrap();
    let mut meta = load_song_from_folder(&folder).unwrap().meta;
    meta.no_lyrics = false;
    meta.embedded_offset_ms = Some(150);
    save_song_bundle(&root, &mut meta, &parse_lrc("[00:01]line").lines).unwrap();
    let path = folder.join(META_FILE);
    let add_bom = || {
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("\u{feff}{text}")).unwrap();
    };
    add_bom();
    update_song_offset(&folder, 500).unwrap();
    add_bom();
    let result = reset_library_offsets(&root).unwrap();
    assert!(result.skipped.is_empty());
    assert_eq!(result.changed.get("00001"), Some(&Some(150)));
    assert_eq!(load_song_from_folder(&folder).unwrap().meta.offset_ms, 150);
    add_bom();
    assert_eq!(create_no_lyrics_song(&root, "Song", "Artist", "", 0).unwrap(), folder);
    assert!(load_song_from_folder(&folder).unwrap().meta.no_lyrics);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn raw_main_lyric_repair_without_metadata_does_not_need_old_parser() {
    use crate::model::lrc::MAX_LRC_LINE_BYTES;
    let folder = fixture("raw_repair_without_meta");
    let path = folder.join(LYRIC_FILE);
    let broken = format!("[offset:500]\n[00:01]{}", "x".repeat(MAX_LRC_LINE_BYTES));
    fs::write(&path, &broken).unwrap();
    assert!(load_song_from_folder(&folder).is_err());
    let draft = "[ti:Fixed]\n[ar:Artist]\n[offset:100]\n[00:01]repaired";
    save_checked(&path, &broken, draft).unwrap();
    let song = load_song_from_folder(&folder).unwrap();
    assert_eq!(song.lines[0].text, "repaired");
    assert_eq!(song.meta.title, "Fixed");
    assert_eq!(song.meta.offset_ms, 100);
    assert_eq!(song.meta.embedded_offset_ms, Some(100));
    assert_eq!(fs::read_to_string(folder.join("lyric.lrc.bak")).unwrap(), broken);
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn generated_annotation_snapshot_mismatch_never_overwrites_recent_change() {
    let folder = fixture("annotation_snapshot");
    let lyric = folder.join(LYRIC_FILE);
    let ruby = folder.join(RUBY_FILE);
    let roma = folder.join(ROMA_FILE);
    fs::write(&lyric, "[00:01]line").unwrap();
    fs::write(&ruby, "[00:01]old").unwrap();
    let snapshot = vec![
        (lyric, Some("[00:01]line".into())),
        (ruby.clone(), Some("[00:01]old".into())),
        (roma.clone(), None),
    ];
    let mut lines = parse_lrc("[00:01]line").lines;
    lines[0].romaji = Some("generated".into());
    fs::write(&ruby, "[00:01]manual change").unwrap();
    assert!(save_ruby_and_roma_files_checked(&folder, &lines, true, true, &snapshot).is_err());
    assert_eq!(fs::read_to_string(&ruby).unwrap(), "[00:01]manual change");
    assert!(!roma.exists());
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn oversized_roma_generation_does_not_replace_existing_file() {
    use crate::model::lrc::MAX_LRC_LINE_BYTES;
    let folder = fixture("oversized_roma");
    let path = folder.join(ROMA_FILE);
    fs::write(&path, "[00:01]old").unwrap();
    let mut lines = parse_lrc("[00:01]new").lines;
    lines[0].romaji = Some("x".repeat(MAX_LRC_LINE_BYTES));
    assert!(save_roma_file(&folder, &lines).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "[00:01]old");
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn export_template_escapes_artist_newlines_and_sanitizes_truncated_names() {
    let folder = fixture("export_artist_escape");
    fs::write(folder.join(LYRIC_FILE), "[ti:Song]\n[00:01]line").unwrap();
    let mut song = load_song_from_folder(&folder).unwrap();
    song.meta.artist = "Artist\r\n[00:00]do not add a row".into();
    let (_, template) = export_ai_translation_template(&folder, &song.meta, &song.lines).unwrap();
    assert!(template.contains("# 歌曲: Song - Artist  [00:00]do not add a row\n"));
    assert!(!template.contains("\n[00:00]"));
    assert_eq!(sanitize_folder_name("", &format!("{}x", ".".repeat(100))), "Unknown Song");
    assert_eq!(sanitize_folder_name("", "CON .txt"), "_CON .txt");
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn invalid_old_lyric_can_be_replaced_when_saved_metadata_defines_offset() {
    let root = fixture("replace_invalid_old_lyric");
    let folder = create_no_lyrics_song(&root, "Song", "Artist", "", 0).unwrap();
    let mut meta = load_song_from_folder(&folder).unwrap().meta;
    meta.no_lyrics = false;
    meta.embedded_offset_ms = Some(200);
    let mut lines = parse_lrc("[00:01]old").lines;
    lines[0].translation = Some("retained".into());
    save_song_bundle(&root, &mut meta, &lines).unwrap();
    fs::write(folder.join(LYRIC_FILE), [0xff]).unwrap();
    meta.embedded_offset_ms = Some(0);
    let replacement = parse_lrc("[00:01]new").lines;
    assert_eq!(save_song_bundle(&root, &mut meta, &replacement).unwrap(), folder);
    assert_eq!(fs::read(folder.join("lyric.lrc.bak")).unwrap(), vec![0xff]);
    assert!(fs::read_to_string(folder.join(TRANS_FILE)).unwrap().starts_with("[offset:200]\n"));
    assert_eq!(load_song_from_folder(&folder).unwrap().lines[0].text, "new");
    fs::remove_dir_all(root).unwrap();
}
