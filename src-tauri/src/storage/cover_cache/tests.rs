use super::*;

fn make_png(width: u32, height: u32) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    v.extend_from_slice(&13u32.to_be_bytes());
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&width.to_be_bytes());
    v.extend_from_slice(&height.to_be_bytes());
    v.extend_from_slice(&[8, 2, 0, 0, 0]);
    v
}

fn make_jpeg(width: u16, height: u16) -> Vec<u8> {
    let mut v = vec![0xff, 0xd8];
    v.extend_from_slice(&[0xff, 0xe0, 0x00, 0x10]);
    v.extend_from_slice(&[0u8; 14]);
    v.extend_from_slice(&[0xff, 0xc0, 0x00, 0x0b, 0x08]);
    v.extend_from_slice(&height.to_be_bytes());
    v.extend_from_slice(&width.to_be_bytes());
    v.extend_from_slice(&[1, 1, 0x11, 0]);
    v.extend_from_slice(&[0xff, 0xd9]);
    v
}

fn make_webp_vp8x(width: u32, height: u32) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&22u32.to_le_bytes());
    v.extend_from_slice(b"WEBP");
    v.extend_from_slice(b"VP8X");
    v.extend_from_slice(&10u32.to_le_bytes());
    v.extend_from_slice(&[0u8; 4]);
    let w = width - 1;
    let h = height - 1;
    v.push((w & 0xff) as u8);
    v.push(((w >> 8) & 0xff) as u8);
    v.push(((w >> 16) & 0xff) as u8);
    v.push((h & 0xff) as u8);
    v.push(((h >> 8) & 0xff) as u8);
    v.push(((h >> 16) & 0xff) as u8);
    v
}

#[test]
fn sha256_matches_nist_vectors() {
    assert_eq!(
        hex::encode(sha256(b"")),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        hex::encode(sha256(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn inspect_image_bytes_parses_jpeg_png_and_webp() {
    assert_eq!(
        inspect_image_bytes(&make_jpeg(1600, 1600)),
        Some(ImageInfo {
            format: ImageFormat::Jpeg,
            width: 1600,
            height: 1600
        })
    );
    assert_eq!(
        inspect_image_bytes(&make_png(1200, 1200)),
        Some(ImageInfo {
            format: ImageFormat::Png,
            width: 1200,
            height: 1200
        })
    );
    assert_eq!(
        inspect_image_bytes(&make_webp_vp8x(800, 800)),
        Some(ImageInfo {
            format: ImageFormat::Webp,
            width: 800,
            height: 800
        })
    );
    assert_eq!(inspect_image_bytes(&make_png(16, 16)), None);
    assert_eq!(inspect_image_bytes(b"<html>not an image</html>"), None);
}

#[test]
fn manual_binding_survives_thumbnail_changes_and_reset_restores_auto() {
    let base = std::env::temp_dir().join(format!("lrc_manual_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let manual = manual_cover_id("netease", "Song", "Artist", "");
    assert_ne!(manual, manual_cover_id("netease", "Other", "Artist", ""));
    assert_ne!(manual, manual_cover_id("netease", "Song", "Artist", "Live"));
    write_cached_cover(&base, &manual, "qq", &make_jpeg(800, 800), true).unwrap();
    for fp in [None, Some("first"), Some("changed")] {
        let auto = cover_cache_id("netease", "Song", "Artist", "", fp);
        write_cached_cover(&base, &auto, "ncm", &make_png(900, 900), false).unwrap();
        assert!(read_track_cover(&base, &manual, &auto).unwrap().manual);
    }
    remove_cached_cover(&base, &manual).unwrap();
    let auto = cover_cache_id("netease", "Song", "Artist", "", Some("changed"));
    assert!(!read_track_cover(&base, &manual, &auto).unwrap().manual);
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn cover_cache_roundtrip_content_dedup_manual_priority_and_clear() {
    let base =
        std::env::temp_dir().join(format!("lrcstudio_cover_cache_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();

    let id1 = cover_cache_id("qqmusic", "夜に駆ける", "YOASOBI", "THE BOOK", Some("fp1"));
    let id2 = cover_cache_id("netease", "夜に駆ける", "YOASOBI", "", Some("fp1"));
    assert!(read_cached_cover(&base, &id1).is_none());
    assert_eq!(get_cover_cache_stats(&base).file_count, 0);

    let qq_img = make_jpeg(800, 800);
    let written_qq = write_cached_cover(&base, &id1, "qq", &qq_img, false).unwrap();
    assert_eq!(written_qq.source_label, "QQ Music");
    assert_eq!(written_qq.width, 800);
    assert!(!written_qq.manual);
    assert_eq!(get_cover_cache_stats(&base).file_count, 1);

    // Upgrading id1 to NetEase garbage-collects the unreferenced QQ blob cleanly.
    let ncm_img = make_png(1600, 1600);
    let written_ncm = write_cached_cover(&base, &id1, "ncm", &ncm_img, false).unwrap();
    assert_eq!(written_ncm.source_label, "NetEase");
    assert_eq!(written_ncm.width, 1600);
    assert_eq!(get_cover_cache_stats(&base).file_count, 1);

    // Writing the EXACT SAME image bytes under a DIFFERENT cache key deduplicates to 1 blob on disk!
    write_cached_cover(&base, &id2, "ncm", &ncm_img, false).unwrap();
    let stats = get_cover_cache_stats(&base);
    assert_eq!(stats.file_count, 1);
    assert_eq!(stats.total_bytes, ncm_img.len() as u64);

    // Removing id2 must NOT delete the shared blob still referenced by id1.
    assert!(remove_cached_cover(&base, &id2).unwrap());
    assert_eq!(get_cover_cache_stats(&base).file_count, 1);
    assert!(read_cached_cover(&base, &id1).is_some());

    // Manual cover wins and cannot be overwritten by a subsequent automatic write.
    let manual_img = make_jpeg(1000, 1000);
    let written_manual = write_cached_cover(&base, &id1, "qq", &manual_img, true).unwrap();
    assert!(written_manual.manual);
    assert_eq!(written_manual.width, 1000);
    let auto_attempt = write_cached_cover(&base, &id1, "ncm", &ncm_img, false).unwrap();
    assert!(auto_attempt.manual);
    assert_eq!(auto_attempt.source_label, "QQ Music");
    assert_eq!(auto_attempt.width, 1000);
    assert_eq!(get_cover_cache_stats(&base).file_count, 1);

    let cleared = clear_cover_cache(&base).unwrap();
    assert_eq!(cleared.removed_files, 1);
    assert_eq!(cleared.freed_bytes, manual_img.len() as u64);
    assert_eq!(get_cover_cache_stats(&base).file_count, 0);
    assert_eq!(get_cover_cache_stats(&base).total_bytes, 0);

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn cache_key_deduplicates_multi_artist_compilation_albums_and_separates_distinct_art() {
    // Different character singers on the same anime compilation album (`超かぐや姫！`)
    // with the same SMTC cover art share ONE cache key -> instant hit, 0 API calls!
    let va1 = cover_cache_id(
        "qqmusic",
        "Track 1",
        "声優A",
        "超かぐや姫！",
        Some("kaguya_fp"),
    );
    let va2 = cover_cache_id(
        "qqmusic",
        "ray (超かぐや姫！ Version)",
        "夏吉ゆうこ / 早見沙織",
        "超かぐや姫！",
        Some("kaguya_fp"),
    );
    assert_eq!(va1, va2);

    // Two unrelated albums sharing a common title ("LOVE") stay separated by thumbnail fp.
    let love1 = cover_cache_id("qqmusic", "A", "Artist 1", "LOVE", Some("fp_love_1"));
    let love2 = cover_cache_id("qqmusic", "B", "Artist 2", "LOVE", Some("fp_love_2"));
    assert_ne!(love1, love2);

    // Release suffix normalization matches `- Single` with bare album name.
    let a1 = cover_cache_id("qqmusic", "Show", "Ado", "Show - Single", Some("fp_show"));
    let a2 = cover_cache_id("qqmusic", "Show", "Ado", "Show", Some("fp_show"));
    assert_eq!(a1, a2);

    // M9: albumless tracks by the same artist stay separated by title even on matching flat fp.
    let s1 = cover_cache_id("netease", "Track A", "Ado", "", Some("flat_fp"));
    let s2 = cover_cache_id("netease", "Track B", "Ado", "", Some("flat_fp"));
    assert_ne!(s1, s2);

    // M9: Apple Music player scope is independent of preferred lyric source.
    assert_eq!(
        canonical_cover_player_scope(Some("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"), "netease"),
        canonical_cover_player_scope(Some("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"), "qqmusic")
    );
}

#[test]
fn corrupt_index_is_quarantined_and_manual_source_url_and_protection_work() {
    let base = std::env::temp_dir().join(format!(
        "lrcstudio_cover_corrupt_test_{}_{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    let _ = fs::remove_dir_all(&base);
    let dir = covers_cache_dir(&base);
    fs::create_dir_all(&dir).unwrap();

    // H5: corrupt index.json is quarantined instead of silently overwritten.
    fs::write(dir.join(COVER_INDEX_FILE), b"{broken json").unwrap();
    let manual_id = manual_cover_id("applemusic", "Show", "Ado", "Show");
    let auto_id = cover_cache_id("netease", "Show", "Ado", "Show", Some("fp1"));
    let qq_img = make_jpeg(800, 800);
    let ncm_img = make_jpeg(1600, 1600);
    let src_url = "https://y.gtimg.cn/music/photo_new/T002R300x300M000abc.jpg";

    let saved_manual =
        write_cached_cover_with_options(&base, &manual_id, "qq", &qq_img, true, Some(src_url), &[])
            .unwrap();
    assert_eq!(saved_manual.source_url.as_deref(), Some(src_url));
    let quarantined = fs::read_dir(&dir).unwrap().flatten().any(|e| {
        e.file_name()
            .to_string_lossy()
            .starts_with("index.json.corrupt-")
    });
    assert!(
        quarantined,
        "corrupt index.json must be preserved as backup"
    );

    // M4: source_url survives disk roundtrip.
    let reloaded = read_cached_cover(&base, &manual_id).unwrap();
    assert_eq!(reloaded.source_url.as_deref(), Some(src_url));
    assert!(reloaded.manual);

    // M3: automatic write under a separate `auto_id` respects `protect_manual_ids`.
    let auto_res = write_cached_cover_with_options(
        &base,
        &auto_id,
        "ncm",
        &ncm_img,
        false,
        None,
        &[manual_id.as_str()],
    )
    .unwrap();
    assert!(auto_res.manual);
    assert_eq!(auto_res.source_url.as_deref(), Some(src_url));
    assert!(read_cached_cover(&base, &auto_id).is_none());

    // Low #2: complete-file validation rejects truncated JPEG/PNG/WebP payloads.
    let mut complete_png = make_png(800, 800);
    assert!(validate_complete_image_bytes(&complete_png).is_none());
    complete_png.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0, 0, 0, 0]);
    assert!(validate_complete_image_bytes(&complete_png).is_some());

    let trunc_jpg = &qq_img[..qq_img.len() - 2];
    assert!(inspect_image_bytes(trunc_jpg).is_some());
    assert!(validate_complete_image_bytes(trunc_jpg).is_none());
    assert!(validate_complete_image_bytes(&qq_img).is_some());

    let webp = make_webp_vp8x(800, 800);
    assert!(validate_complete_image_bytes(&webp).is_some());
    assert!(validate_complete_image_bytes(&webp[..webp.len() - 1]).is_none());

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn corrupted_blob_with_same_length_self_heals_on_read_and_rewrite_and_caps_pixel_area() {
    // Audit M5: pixel-area cap rejects 16384x16384 RGBA bomb (~1 GiB decoded).
    let huge_png = make_png(16384, 16384);
    assert!(inspect_image_bytes(&huge_png).is_none());

    let base = std::env::temp_dir().join(format!(
        "lrcstudio_cover_m5_test_{}_{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    let _ = fs::remove_dir_all(&base);

    let mut good_png = make_png(64, 64);
    good_png.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0, 0, 0, 0]);
    let manual_id = manual_cover_id("netease", "Track", "Artist", "Album");
    let saved = write_cached_cover(&base, &manual_id, "ncm", &good_png, true).unwrap();
    assert_eq!(saved.width, 64);

    // Corrupt the trailing IEND bytes WITHOUT changing file length or IHDR.
    let dir = covers_cache_dir(&base);
    let idx_raw = fs::read_to_string(dir.join(COVER_INDEX_FILE)).unwrap();
    let idx: BTreeMap<String, CoverIndexEntry> = serde_json::from_str(&idx_raw).unwrap();
    let blob_path = dir.join(&idx[&manual_id].blob);
    let mut corrupt = good_png.clone();
    let n = corrupt.len();
    corrupt[n - 8..n - 4].copy_from_slice(b"XXXX");
    assert_eq!(corrupt.len(), good_png.len());
    fs::write(&blob_path, &corrupt).unwrap();

    // Reading detects SHA-256 mismatch, deletes corrupt blob, and clears dangling index entry.
    assert!(read_cached_cover(&base, &manual_id).is_none());
    assert!(!blob_path.exists());

    // Even if corrupted blob exists on disk right before a re-write of the exact good bytes,
    // byte verification refuses to reuse it and overwrites with the healthy image.
    fs::write(&blob_path, &corrupt).unwrap();
    let healed = write_cached_cover(&base, &manual_id, "ncm", &good_png, true).unwrap();
    assert_eq!(healed.width, 64);
    assert_eq!(fs::read(&blob_path).unwrap(), good_png);
    assert!(read_cached_cover(&base, &manual_id).is_some());

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn oversized_cache_index_is_rejected_without_destroying_original() {
    let base = std::env::temp_dir().join(format!(
        "lrc-cover-index-limit-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    ));
    let dir = covers_cache_dir(&base);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(COVER_INDEX_FILE);
    let file = fs::File::create(&path).unwrap();
    file.set_len(MAX_COVER_INDEX_BYTES as u64 + 1).unwrap();
    drop(file);
    assert!(load_index_locked(&dir).is_err());
    let id = manual_cover_id("netease", "song", "artist", "album");
    assert!(write_cached_cover(&base, &id, "ncm", &make_jpeg(800, 800), true).is_err());
    assert_eq!(
        fs::metadata(&path).unwrap().len(),
        MAX_COVER_INDEX_BYTES as u64 + 1
    );
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn audit_cold_cache_is_a_miss_not_a_transient_failure() {
    let base = std::env::temp_dir().join(format!("lrcstudio-cold-cache-{}", std::process::id()));
    let id = cover_cache_id("qqmusic", "Test", "Artist", "", None);
    assert!(read_cached_covers(&base, &[&id]).unwrap().is_none());
}

#[cfg(unix)]
#[test]
fn dangling_cover_cache_directories_are_rejected_without_mutation() {
    use std::os::unix::fs::symlink;
    let base = std::env::temp_dir().join(format!(
        "lrc-dangling-cover-{}-{}", std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap()
    ));
    fs::create_dir(&base).unwrap();
    let target = base.join("missing-target");
    let root = base.join("data");
    let id = cover_cache_id("qqmusic", "Song", "Artist", "", None);
    symlink(&target, &root).unwrap();
    assert!(write_cached_cover(&root, &id, "qq", &make_jpeg(800, 800), false).is_err());
    assert!(remove_cached_cover(&root, &id).is_err());
    assert!(clear_cover_cache(&root).is_err());
    assert!(!target.exists());
    fs::remove_file(&root).unwrap();
    fs::create_dir(&root).unwrap();

    let cache = root.join("cache");
    symlink(&target, &cache).unwrap();
    assert!(write_cached_cover(&root, &id, "qq", &make_jpeg(800, 800), false).is_err());
    assert!(remove_cached_cover(&root, &id).is_err());
    assert!(clear_cover_cache(&root).is_err());
    assert!(!target.exists());
    fs::remove_file(&cache).unwrap();
    fs::create_dir(&cache).unwrap();

    let covers = cache.join("covers");
    symlink(&target, &covers).unwrap();
    assert!(write_cached_cover(&root, &id, "qq", &make_jpeg(800, 800), false).is_err());
    assert!(remove_cached_cover(&root, &id).is_err());
    assert!(clear_cover_cache(&root).is_err());
    assert!(!target.exists());
    fs::remove_dir_all(base).unwrap();
}

#[test]
fn cover_cache_index_with_bom_is_not_quarantined() {
    let root = std::env::temp_dir().join(format!(
        "lrc-bom-cover-{}-{}", std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap()
    ));
    let id = cover_cache_id("qqmusic", "Song", "Artist", "", None);
    write_cached_cover(&root, &id, "qq", &make_jpeg(800, 800), false).unwrap();
    let index = covers_cache_dir(&root).join(COVER_INDEX_FILE);
    let text = fs::read_to_string(&index).unwrap();
    fs::write(&index, format!("\u{feff}{text}")).unwrap();
    assert!(read_cached_cover(&root, &id).is_some());
    assert!(remove_cached_cover(&root, &id).unwrap());
    assert!(fs::read_dir(covers_cache_dir(&root)).unwrap().all(|entry| {
        !entry.unwrap().file_name().to_string_lossy().contains(".corrupt-")
    }));
    fs::remove_dir_all(root).unwrap();
}
