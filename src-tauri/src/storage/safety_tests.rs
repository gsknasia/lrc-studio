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
    assert!(load_song_from_folder(&dir).is_err());
    assert_eq!(fs::read_to_string(&main).unwrap(), "[00:01.000]external");
    fs::write(&main, "[00:01.000]new").unwrap();
    fs::write(dir.join(TRANS_FILE), "new").unwrap();
    let song = load_song_from_folder(&dir).unwrap();
    assert_eq!(song.lines[0].text, "old");
    assert!(!marker.exists() && !dir.join(TRANS_FILE).exists());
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
