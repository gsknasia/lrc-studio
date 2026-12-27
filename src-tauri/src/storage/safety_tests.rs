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
    let folder = create_no_lyrics_song(&root, "Instrumental Theme", "Composer", "OST", 180_000).unwrap();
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
