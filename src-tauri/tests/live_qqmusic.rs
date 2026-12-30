use std::collections::BTreeMap;

use lrc_studio_lib::annotator::{annotate_song_lines, init_annotator_async};
use lrc_studio_lib::model::lrc::render_inline_ruby;
use lrc_studio_lib::model::{LyricType, RubyValidationStatus};
use lrc_studio_lib::sources::{self, build_http_client};

#[tokio::test]
#[ignore = "live network test against QQ Music / NetEase / LRCLIB"]
async fn test_live_qqmusic_qrc_decrypt_and_japanese_ruby() {
    init_annotator_async().await;
    let client = build_http_client();

    let candidates = sources::qqmusic::search(
        &client,
        "夜に駆ける YOASOBI",
        "夜に駆ける",
        "YOASOBI",
        "夜に駆ける",
        261_000,
    )
    .await
    .expect("QQ Music search should succeed");

    println!("QQ Music candidates: {}", candidates.len());
    assert!(!candidates.is_empty(), "Expected QQ Music search results");

    let top = &candidates[0];
    println!(
        "Top QQ Music match: {} - {} | al={} | dur={}ms (id={}, score={:.1})",
        top.title, top.artist, top.album, top.duration_ms, top.source_id, top.score
    );
    assert!(!top.album.is_empty(), "QQ Music candidate should be enriched with album!");
    assert!(top.duration_ms > 0, "QQ Music candidate should be enriched with duration!");

    let mut fetched = sources::qqmusic::fetch_lyrics(
        &client,
        &top.source_id,
        &top.title,
        &top.artist,
        &top.album,
        top.duration_ms,
    )
    .await
    .expect("QQ Music lyric fetch should succeed");

    println!(
        "Fetched source={}, type={:?}, lines={}",
        fetched.source,
        fetched.lyric_type,
        fetched.lines.len()
    );
    assert_eq!(fetched.lyric_type, LyricType::Verbatim);
    assert!(!fetched.lines.is_empty());

    annotate_song_lines(&mut fetched.lines, &BTreeMap::new(), false, true, true, false)
        .expect("Japanese annotation should succeed");

    for line in fetched.lines.iter().take(4) {
        let ruby_str = render_inline_ruby(&line.text, &line.rubies);
        println!(
            "[{:>6}ms] words={:<2} ruby={:?} | {}",
            line.start_ms,
            line.words.len(),
            line.ruby_status,
            ruby_str,
        );
        assert!(!matches!(line.ruby_status, RubyValidationStatus::Mismatch { .. }));
    }
}

#[tokio::test]
#[ignore = "live network test verifying album + special char matching for md (ay) ²"]
async fn test_live_mday_album_and_special_char_match() {
    let client = build_http_client();
    let outcome = sources::auto_fetch_best(
        &client,
        "md (ay) ² (feat. 花隈千冬)",
        "NEXTLIGHT/purini",
        "NX WIRED",
        155_343,
    )
    .await;

    println!("{}", outcome.diagnostic_log);
    let fetched = outcome
        .result
        .expect("md (ay) ² should auto-match accurately with album verification");
    println!(
        "Matched: {} - {} | al={} | source={} ({})",
        fetched.title, fetched.artist, fetched.album, fetched.source, fetched.source_id
    );
    assert!(
        fetched.title.to_lowercase().contains("md"),
        "Matched wrong title: {}",
        fetched.title
    );
    assert_eq!(fetched.album, "NX WIRED", "Should match exact album NX WIRED");
}

#[test]
#[ignore = "inspect live Windows SMTC thumbnail bytes"]
fn test_live_smtc_thumbnail_debug() {
    use base64::Engine as _;
    let mon = lrc_studio_lib::player::PlayerMonitor::new("qqmusic".to_string(), false);
    std::thread::sleep(std::time::Duration::from_millis(600));
    let snap = mon.snapshot();
    println!(
        "SMTC: connected={} app={} title={:?} artist={:?} sessions={:?}",
        snap.connected, snap.app_id, snap.title, snap.artist, snap.smtc_sessions
    );
    match &snap.thumbnail_data_url {
        Some(url) => {
            println!("THUMB PRESENT: len={} prefix={:?}", url.len(), &url[..url.len().min(60)]);
            if let Some((_, b64)) = url.split_once(",") {
                if let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(b64) {
                    let head: Vec<String> = raw.iter().take(16).map(|b| format!("{:02X}", b)).collect();
                    println!("DECODED len={} first 16 bytes: {}", raw.len(), head.join(" "));
                }
            }
        }
        None => println!("THUMB IS NONE"),
    }
}

#[test]
#[ignore = "verify all local saved songs in data/lyrics load cleanly without false ruby mismatches"]
fn test_verify_all_local_songs_ruby() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/lyrics");
    if !dir.exists() {
        println!("Skipping: {:?} does not exist", dir);
        return;
    }
    let mut total = 0usize;
    let mut warnings = 0usize;
    for entry in std::fs::read_dir(&dir).unwrap().flatten() {
        let p = entry.path();
        if !p.is_dir() || !p.join("lyric.lrc").exists() {
            continue;
        }
        total += 1;
        let song = lrc_studio_lib::storage::load_song_from_folder(&p).unwrap();
        if song.has_ruby_warnings {
            warnings += 1;
            println!("WARNING in {}:", song.meta.folder_name);
            for l in &song.lines {
                if let RubyValidationStatus::Mismatch { expected, actual } = &l.ruby_status {
                    println!(
                        "  line {} [{}ms]: expected={:?} | actual={:?}",
                        l.index, l.start_ms, expected, actual
                    );
                }
            }
        }
    }
    println!("Checked {} local songs -> {} with ruby warnings", total, warnings);
    assert_eq!(warnings, 0, "Expected zero false ruby mismatches across local library!");
}

#[tokio::test]
#[ignore = "live network test verifying Apple Music non-origin translated/romanized tracks"]
async fn test_live_apple_music_cross_region_resolution() {
    let client = build_http_client();
    let cases = [
        ("Show", "Ado", "Show - Single", 189_773u64, "唱"),
        ("Spinning Globe", "Kenshi Yonezu", "Spinning Globe - Single", 273_440u64, "地球儀"),
        ("Gurenge", "LiSA", "Gurenge - Single", 237_000u64, "紅蓮華"),
    ];

    for (title, artist, album, dur, expected_cjk) in cases {
        let outcome = sources::auto_fetch_best_with_app(
            &client,
            title,
            artist,
            album,
            dur,
            "AppleInc.AppleMusicWin_nzyj5cx40ttqa!App",
        )
        .await;
        println!("=== Apple Music Case: {} - {} ===\n{}", title, artist, outcome.diagnostic_log);
        let fetched = outcome
            .result
            .unwrap_or_else(|e| panic!("Expected Apple Music match for {title}: {e}"));
        assert!(
            fetched.title.contains(expected_cjk),
            "Expected canonical title containing {:?}, got {:?}",
            expected_cjk,
            fetched.title
        );
        assert!(!fetched.lines.is_empty());
    }
}
