use super::*;

#[test]
fn test_elrc_roundtrip() {
    let meta = SongMeta {
        title: "夜に駆ける".into(),
        artist: "YOASOBI".into(),
        album: "".into(),
        duration_ms: 261000,
        source: "qqmusic-qrc".into(),
        source_id: Some("123".into()),
        offset_ms: 0,
        embedded_offset_ms: None,
        lyric_type: LyricType::Verbatim,
        folder_name: "YOASOBI - 夜に駆ける".into(),
        song_number: None,
        updated_at: "2026-01-01".into(),
        cover_url: None,
        no_lyrics: false,
    };
    let input = "[00:01.200]<00:01.200>沈<00:01.450>む<00:01.600>よう<00:01.950>に<00:02.100>\n";
    let parsed = parse_lrc(input);
    assert_eq!(parsed.lyric_type, Some(LyricType::Verbatim));
    assert_eq!(parsed.lines.len(), 1);
    assert_eq!(parsed.lines[0].text, "沈むように");
    assert_eq!(parsed.lines[0].words.len(), 4);
    assert_eq!(parsed.lines[0].words[0].text, "沈");
    assert_eq!(parsed.lines[0].words[0].start_ms, 1200);
    assert_eq!(parsed.lines[0].words[0].duration_ms, 250);
    assert_eq!(parsed.lines[0].words[3].text, "に");
    assert_eq!(parsed.lines[0].words[3].duration_ms, 150);

    let serialized = serialize_elrc(&meta, &parsed.lines);
    let reparsed = parse_lrc(&serialized);
    assert_eq!(reparsed.lines[0].text, parsed.lines[0].text);
    assert_eq!(reparsed.lines[0].words, parsed.lines[0].words);
}

#[test]
fn test_ruby_strict_verification_blocks_misalignment() {
    let mut lines = vec![LyricLine {
        index: 0,
        start_ms: 1200,
        duration_ms: Some(2000),
        text: "沈むように溶けてゆくように".into(),
        words: vec![],
        translation: None,
        romaji: None,
        rubies: vec![],
        ruby_status: RubyValidationStatus::None,
    }];

    // Valid ruby.lrc
    let good_ruby = "[00:01.200]{沈|しず}むように{溶|と}けてゆくように\n";
    apply_ruby_lrc_strict(&mut lines, good_ruby);
    assert_eq!(lines[0].ruby_status, RubyValidationStatus::Verified);
    assert_eq!(lines[0].rubies.len(), 2);
    assert_eq!(lines[0].rubies[0].base, "沈");
    assert_eq!(lines[0].rubies[0].char_start, 0);
    assert_eq!(lines[0].rubies[0].char_end, 1);
    assert_eq!(lines[0].rubies[1].base, "溶");
    assert_eq!(lines[0].rubies[1].char_start, 5);
    assert_eq!(lines[0].rubies[1].char_end, 6);

    // Corrupted ruby.lrc (deleted a character `む`): MUST reject, zero misaligned rubies!
    let bad_ruby = "[00:01.200]{沈|しず}ように{溶|と}けてゆくように\n";
    apply_ruby_lrc_strict(&mut lines, bad_ruby);
    assert!(lines[0].rubies.is_empty());
    assert!(matches!(
        lines[0].ruby_status,
        RubyValidationStatus::Mismatch { .. }
    ));
}

#[test]
fn test_empty_spacer_line_within_150ms_never_steals_ruby() {
    let mut lines = vec![
        LyricLine {
            index: 0,
            start_ms: 29_980,
            duration_ms: Some(119),
            text: "".into(),
            words: vec![],
            translation: None,
            romaji: None,
            rubies: vec![],
            ruby_status: RubyValidationStatus::None,
        },
        LyricLine {
            index: 1,
            start_ms: 30_099,
            duration_ms: Some(2500),
            text: "実際自分は死んでもよくて".into(),
            words: vec![],
            translation: None,
            romaji: None,
            rubies: vec![],
            ruby_status: RubyValidationStatus::None,
        },
    ];

    let ruby = "[00:30.099]{実際|じっさい}{自分|じぶん}は{死|し}んでもよくて\n";
    apply_ruby_lrc_strict(&mut lines, ruby);
    assert_eq!(lines[0].ruby_status, RubyValidationStatus::None);
    assert_eq!(lines[1].ruby_status, RubyValidationStatus::Verified);
    assert_eq!(lines[1].rubies.len(), 3);
}

#[test]
fn test_netease_json_credits_and_zero_timestamp_rejected() {
    // Case 1: NetEase JSON credits-only response
    let json_only = r#"{"t":-1,"c":[{"tx":"作詞: "},{"tx":"アメリカ民謡研究会"}]}
{"t":-1,"c":[{"tx":"作曲: "},{"tx":"アメリカ民謡研究会"}]}"#;
    let parsed1 = parse_lrc(json_only);
    assert!(
        parsed1.lines.is_empty(),
        "NetEase JSON credit lines must be stripped"
    );

    // Case 2: NetEase JSON credit + unsynced 00:00 plain lines
    let unsynced = r#"{"c":[{"tx":"编曲: "},{"tx":"Veylak","li":"http://p1.music.126.net/a.jpg"}]}
マイハウス is 段ボール
NEWハウス エレクトロハウス
トラックドライバー 通勤ラッシュ"#;
    let parsed2 = parse_lrc(unsynced);
    assert_eq!(parsed2.lines.len(), 3);
    assert_eq!(parsed2.lines[0].text, "マイハウス is 段ボール");
    assert_eq!(
        classify_lyric_quality(
            &parsed2.lines,
            parsed2.lyric_type.unwrap_or(LyricType::Plain)
        ),
        LyricQualityIssue::UnsyncedZeroTimestamps
    );
    assert!(!has_valid_timeline(&parsed2.lines));

    // Case 3: Timestamped credits-only lyrics (`作词 / 作曲 / 编曲` with non-zero timestamps)
    let credits_only = "[00:00.00]作词 : アメリカ民謡研究会\n[00:02.00]作曲 : アメリカ民謡研究会\n[00:06.00]编曲 : Veylak\n";
    let parsed3 = parse_lrc(credits_only);
    assert_eq!(
        classify_lyric_quality(
            &parsed3.lines,
            parsed3.lyric_type.unwrap_or(LyricType::Line)
        ),
        LyricQualityIssue::CreditsOnly
    );
    assert!(!has_valid_timeline(&parsed3.lines));
}

#[test]
fn merge_reserves_exact_rows_and_handles_duplicate_timestamps() {
    let mut lines = parse_lrc("[00:00.900]near\n[00:01.000]exact").lines;
    let pairs = vec![(1000, "first".to_string()), (1000, "second".to_string())];
    assert_eq!(merge_companion_lines(&mut lines, &pairs, true), 2);
    assert_eq!(lines[1].translation.as_deref(), Some("first"));
    assert_eq!(lines[0].translation.as_deref(), Some("second"));
}

#[test]
fn large_duplicate_timeline_preserves_input_order() {
    let line = parse_lrc("[00:01.000]one").lines.remove(0);
    let mut lines = vec![line; 20000];
    let pairs = (0..lines.len())
        .map(|i| (1000, i.to_string()))
        .collect::<Vec<_>>();
    assert_eq!(merge_companion_lines(&mut lines, &pairs, false), 20000);
    assert_eq!(lines.last().unwrap().romaji.as_deref(), Some("19999"));
}

#[test]
fn embedded_offset_tag_parsed_case_insensitively_and_bounded() {
    assert_eq!(
        parse_lrc("[offset:+500]\n[00:01.00]hello").offset_ms,
        Some(500)
    );
    assert_eq!(
        parse_lrc("[OFFSET: -350]\n[00:01.00]hello").offset_ms,
        Some(-350)
    );
    assert_eq!(
        parse_lrc("[offset:99999999]\n[00:01.00]hello").offset_ms,
        None
    );
    assert_eq!(
        extract_lrc_offset_ms("[ti:Test]\n[offset:-200]\n[1000,500]hi(1000,500)"),
        Some(-200)
    );
    assert_eq!(
        extract_lrc_offset_ms("[offset:120000]\n[1000,500]hi(1000,500)"),
        None
    );
}

#[test]
fn offset_parsers_agree_on_spacing_duplicates_and_explicit_zero() {
    for (text, expected) in [
        ("[offset : +175]", Some(175)),
        ("[offset:50]\n[OFFSET:175]\n[offset:60001]", Some(175)),
        ("[offset:10]\n[offset:0]", Some(0)),
        ("[offset:-60000]", Some(-60000)),
        ("[offset:bad]", None),
        ("[ti:Echo]", None),
    ] {
        assert_eq!(parse_lrc(text).offset_ms, expected);
        assert_eq!(extract_lrc_offset_ms(text), expected);
    }
}

#[test]
fn lrc_checked_parsers_reject_multi_timestamp_amplification_bombs() {
    // Audit H3: 64 leading timestamps x 65536-byte body (~66KB input -> ~4MB expanded).
    let tags = "[00:01.00]".repeat(64);
    let body = "A".repeat(65_536);
    let bomb = format!("{tags}{body}");
    assert!(parse_lrc_checked(&bomb).is_err());
    assert!(parse_companion_lrc_checked(&bomb).is_err());

    // Even with <=16 timestamps per line, cumulative expanded bytes beyond budget must fail.
    let line_tags = "[00:01.00]".repeat(16);
    let chunk = "B".repeat(20_000);
    let multi = format!("{line_tags}{chunk}\n").repeat(12);
    assert!(parse_lrc_checked(&multi).is_err());
    assert!(parse_companion_lrc_checked(&multi).is_err());
}

#[test]
fn bilingual_zero_timestamp_pairs_when_timeline_is_bilingual_but_keeps_all_zero_unmerged() {
    // Audit M4: bilingual file starting at 00:00.000
    let input = "[00:00.000]Sample\n[00:00.000]示例\n[00:04.000]Second\n[00:04.000]第二句\n";
    let parsed = parse_lrc_checked(input).unwrap();
    assert_eq!(parsed.lines.len(), 2);
    assert_eq!(parsed.lines[0].text, "Sample");
    assert_eq!(parsed.lines[0].translation.as_deref(), Some("示例"));
    assert_eq!(parsed.lines[0].duration_ms, Some(4000));
    assert_eq!(parsed.lines[1].text, "Second");
    assert_eq!(parsed.lines[1].translation.as_deref(), Some("第二句"));

    // All-zero pseudo-LRC must NOT merge lines into fake translations.
    let pseudo = "[00:00.000]Line1\n[00:00.000]Line2\n[00:00.000]Line3\n";
    let parsed_pseudo = parse_lrc_checked(pseudo).unwrap();
    assert_eq!(parsed_pseudo.lines.len(), 3);
    assert!(parsed_pseudo.lines[0].translation.is_none());
}

#[test]
fn companion_offset_mapping_handles_positive_negative_and_zero_offsets() {
    // Audit M6
    let trans_pos = "[offset:500]\n[00:10.500]示例\n";
    let pairs = parse_companion_lrc_for_target(trans_pos, Some(0)).unwrap();
    assert_eq!(pairs, vec![(10_000, "示例".to_string())]);

    let trans_neg = "[offset:-300]\n[00:09.700]负偏移\n";
    let pairs_neg = parse_companion_lrc_for_target(trans_neg, Some(200)).unwrap();
    assert_eq!(pairs_neg, vec![(10_200, "负偏移".to_string())]);
}

#[test]
fn mixed_timeline_reports_untimed_lines_without_silently_hiding_them() {
    // Audit L2
    let input = "#Comment\n[00:01.000]Second line\nThird untimed line\n";
    let parsed = parse_lrc_checked(input).unwrap();
    assert_eq!(parsed.lines.len(), 1);
    assert_eq!(parsed.lines[0].text, "Second line");
    assert_eq!(parsed.untimed_lines, vec!["Third untimed line".to_string()]);
}

#[test]
fn timestamps_roundtrip_long_minutes_and_reject_overflow() {
    use super::{format_timestamp, format_timestamp_ms, parse_timestamp_str, MAX_TIMESTAMP_MS};
    assert_eq!(parse_timestamp_str("1000:01.123"), Some(60_001_123));
    assert_eq!(parse_timestamp_str(&format_timestamp_ms(MAX_TIMESTAMP_MS)), Some(MAX_TIMESTAMP_MS));
    assert!(parse_timestamp_str("18446744073709551615:59.999").is_none());
    assert!(parse_timestamp_str("999999999999:00.000").is_none());
    assert!(!format_timestamp(u64::MAX).is_empty());
    assert!(parse_lrc_checked("[999999999999:00.000]bad").is_err());
    assert!(parse_lrc_checked("[00:01.000]<999999999999:00.000>bad").is_err());
    assert!(parse_companion_lrc_checked("[999999999999:00.000]bad").is_err());
    let parsed = parse_lrc_checked("[1000:01.123]long session").unwrap();
    assert_eq!(parsed.lines[0].start_ms, 60_001_123);
    assert!(crate::sources::qqmusic::parse_qrc_content_checked(
        "[18446744073709551615,10]bad(18446744073709551615,10)"
    ).is_err());
}

#[test]
fn standard_lrc_metadata_is_not_untimed_lyric_content() {
    let tags = "[length:1:23]\n[au:Author]\n[RE:Editor]\n[ve:1]\n[total:2000]\n[hash:abc]";
    let timed = parse_lrc_checked(&format!("{tags}\n[00:01]line")).unwrap();
    assert!(timed.untimed_lines.is_empty());
    assert_eq!(timed.lines.len(), 1);
    let plain = parse_lrc_checked(&format!("{tags}\nordinary line")).unwrap();
    assert_eq!(plain.lines.len(), 1);
    assert_eq!(plain.lines[0].text, "ordinary line");
    assert!(parse_lrc_checked(tags).unwrap().lines.is_empty());
    let bracket_literal = parse_lrc_checked("[aside: a literal]\nline").unwrap();
    assert_eq!(bracket_literal.lines.len(), 2);
}

#[test]
fn new_ruby_patch_checks_index_empty_row_and_output_size() {
    let lines = parse_lrc("[00:01]line\n[00:02]\n[00:03]other").lines;
    assert!(patch_single_line_ruby_lrc(None, &lines, lines.len(), None).is_err());
    let empty_idx = lines.iter().position(|line| line.text.trim().is_empty()).unwrap();
    assert!(patch_single_line_ruby_lrc(Some("[00:01]line"), &lines, empty_idx, None).is_err());
    let mut big = parse_lrc("[00:01]line").lines;
    big[0].text = "x".repeat(MAX_LRC_LINE_BYTES);
    assert!(patch_single_line_ruby_lrc(None, &big, 0, None).is_err());
    assert!(patch_single_line_ruby_lrc(None, &lines, 0, None).is_ok());
}
