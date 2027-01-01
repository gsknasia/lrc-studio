use super::*;
use crate::matching::gate::{passes_auto_match_gate, MIN_AUTO_TITLE_SIM};
use crate::model::lrc::has_valid_timeline;

#[test]
fn translated_title_fallback_is_bounded_and_never_strips_a_version() {
    use crate::matching::normalize::search_translation_base;
    let title = "夜に駆ける (向夜晚奔去)";
    assert_eq!(
        search_translation_base(title).as_deref(),
        Some("夜に駆ける")
    );
    assert_eq!(
        search_translation_base("Horizon（地平线）").as_deref(),
        Some("Horizon")
    );
    assert_eq!(
        search_translation_base("Horizon (译名: Edge)").as_deref(),
        Some("Horizon")
    );
    assert_eq!(
        translated_query_fallback("夜に駆ける (向夜晚奔去) YOASOBI", title).as_deref(),
        Some("夜に駆ける YOASOBI")
    );
    assert_eq!(
        translated_query_fallback(title, title).as_deref(),
        Some("夜に駆ける")
    );
    assert!(translated_query_fallback("Different Song", title).is_none());
    let q = build_smart_queries(title, "YOASOBI", "THE BOOK");
    assert_eq!(
        q.first().map(String::as_str),
        Some("夜に駆ける (向夜晚奔去) YOASOBI")
    );
    assert!(q.iter().take(4).any(|s| s == "夜に駆ける YOASOBI"));
    for t in [
        "Song (Part 2)",
        "Song (Opening)",
        "Song (Ending)",
        "Song (Live)",
        "Song (feat. Bob)",
        "Song (Remix)",
        "Song (English Ver.)",
        "Song (现场版)",
        "Song (Deluxe)",
        "Song (第七章)",
        "Song (Another Name)",
    ] {
        assert!(search_translation_base(t).is_none(), "unsafe fallback: {t}");
        // Credits are a separate, existing query cleanup rule; the
        // original version/credit remains in all matching comparisons.
        if !t.contains("feat.") {
            assert!(!build_smart_queries(t, "Alice", "")
                .iter()
                .any(|s| s == "Song Alice"));
        }
    }
}

#[test]
fn qq_album_preference_requires_the_same_recording() {
    let base = SearchCandidate {
        source: "qqmusic".into(),
        source_id: "album1".into(),
        title: "Echo".into(),
        artist: "Alice".into(),
        album: "Studio".into(),
        duration_ms: 180_000,
        score: 100.,
        cover_url: None,
        has_verbatim_hint: true,
        title_aliases: vec![],
        artist_aliases: vec![],
    };
    let same = |c: &SearchCandidate| qq_same_album(c, "Echo", "Alice", "Studio", 180_000);
    assert!(same(&base));
    assert!(!same(&SearchCandidate {
        album: "Compilation".into(),
        ..base.clone()
    }));
    assert!(!same(&SearchCandidate {
        artist: "Malice".into(),
        ..base.clone()
    }));
    assert!(!same(&SearchCandidate {
        title: "Echo (Live)".into(),
        ..base.clone()
    }));
    assert!(!same(&SearchCandidate {
        title: "Another Song".into(),
        ..base.clone()
    }));
    assert!(!same(&SearchCandidate {
        duration_ms: 215_000,
        ..base.clone()
    }));
    assert!(!same(&SearchCandidate {
        source: "netease".into(),
        ..base.clone()
    }));
    assert!(!qq_same_album(&base, "Echo", "Alice", "", 180_000));
}

#[test]
fn test_clean_title_and_smart_queries_mday() {
    let title = "md (ay) ² (feat. 花隈千冬)";
    let artist = "NEXTLIGHT/purini";
    let album = "NX WIRED";

    assert_eq!(clean_title_for_search(title), "md (ay) ²");
    let qs = build_smart_queries(title, artist, album);
    assert!(qs.iter().any(|q| q == "md (ay) ² NEXTLIGHT"));
    assert!(qs.iter().any(|q| q == "md (ay) ² NX WIRED"));

    // Good candidate (matching title + artist token + album + duration) MUST beat garbage!
    let good = score_candidate(
        title,
        artist,
        album,
        155_343,
        "md (ay) ²",
        "purini / 花隈千冬",
        "NX WIRED",
        155_343,
        true,
    );
    let bad = score_candidate(
        title,
        artist,
        album,
        155_343,
        "Sweet Sensation",
        "Mose N / MD DJ",
        "Sweet Sensation",
        180_480,
        true,
    );
    assert!(good >= 100.0, "good match score too low: {good}");
    assert!(
        bad < 0.0,
        "garbage candidate should have negative score: {bad}"
    );
    assert!(title_similarity(title, "Sweet Sensation") < MIN_AUTO_TITLE_SIM);
}

#[test]
fn test_artist_priority_beats_album_only_cover() {
    // Right artist + right duration (different album) MUST beat wrong artist on same album!
    let right_singer_diff_album = score_candidate(
        "夜に駆ける",
        "YOASOBI",
        "THE BOOK",
        261_000,
        "夜に駆ける",
        "YOASOBI",
        "夜に駆ける - Single",
        261_000,
        true,
    );
    let wrong_singer_same_album = score_candidate(
        "夜に駆ける",
        "YOASOBI",
        "THE BOOK",
        261_000,
        "夜に駆ける",
        "Cover Artist",
        "THE BOOK",
        245_000,
        true,
    );
    assert!(
        right_singer_diff_album > wrong_singer_same_album + 40.0,
        "right singer ({right_singer_diff_album}) must strongly beat wrong singer ({wrong_singer_same_album})"
    );
}

#[test]
fn test_unsynced_zero_timestamp_qq_lrc_rejected() {
    let pseudo_lrc = "[00:00.00]第一句没有时间轴\n[00:00.00]第二句也没有时间轴\n[00:00.00]第三句还是00:00\n[00:00.00]第四句\n";
    let parsed = crate::model::lrc::parse_lrc(pseudo_lrc);
    assert!(!has_valid_timeline(&parsed.lines));

    let instrumental = "[00:00.00]此歌曲为没有填词的纯音乐，请您欣赏\n";
    let parsed_inst = crate::model::lrc::parse_lrc(instrumental);
    assert!(!has_valid_timeline(&parsed_inst.lines));

    let real_lrc = "[00:01.20]第一句\n[00:05.50]第二句\n[00:10.00]第三句\n";
    let parsed_real = crate::model::lrc::parse_lrc(real_lrc);
    assert!(has_valid_timeline(&parsed_real.lines));
}

#[test]
fn test_generic_various_artists_and_qunxing_filtered() {
    let qs1 = build_smart_queries("夜に駆ける", "Various Artists/YOASOBI", "J-Pop Hits");
    assert_eq!(qs1[0], "夜に駆ける YOASOBI");
    assert!(!qs1.iter().any(|q| q.contains("Various")));

    let qs2 = build_smart_queries("夜に駆ける", "群星", "THE BOOK");
    assert_eq!(qs2[0], "夜に駆ける THE BOOK");
    assert!(!qs2.iter().any(|q| q.contains("群星")));

    // Real singer must NOT receive -55 penalty when SMTC artist is "Various Artists" or "群星"
    let sc = score_candidate(
        "夜に駆ける",
        "Various Artists",
        "THE BOOK",
        261_000,
        "夜に駆ける",
        "YOASOBI",
        "THE BOOK",
        261_000,
        true,
    );
    assert!(
        sc >= 95.0,
        "Various Artists should not penalize real singer: {sc}"
    );
}

#[test]
fn test_strict_auto_match_rejects_wrong_artist_substring_and_duration() {
    let make_cand = |title: &str,
                     artist: &str,
                     artist_aliases: Vec<&str>,
                     album: &str,
                     dur: u64,
                     exp_t: &str,
                     exp_a: &str,
                     exp_al: &str,
                     exp_dur: u64| {
        let aliases: Vec<String> = artist_aliases.into_iter().map(str::to_string).collect();
        let score = score_candidate_with_aliases(
            exp_t,
            exp_a,
            exp_al,
            exp_dur,
            title,
            &[],
            artist,
            &aliases,
            album,
            dur,
            true,
        );
        SearchCandidate {
            source: "netease".to_string(),
            source_id: "1".to_string(),
            title: title.to_string(),
            artist: artist.to_string(),
            album: album.to_string(),
            duration_ms: dur,
            has_verbatim_hint: true,
            score,
            cover_url: None,
            title_aliases: Vec::new(),
            artist_aliases: aliases,
        }
    };

    let titles = vec!["Blush".to_string()];
    let pairs = vec![("AIKA".to_string(), "Blush".to_string())];

    // 1. Different artist on same-title track MUST be rejected even with identical duration & single album
    let wrong_artist = make_cand(
        "Blush",
        "woo!ah!",
        vec![],
        "Blush",
        277_000,
        "Blush",
        "AIKA",
        "",
        277_000,
    );
    assert!(!passes_auto_match_gate(
        &wrong_artist,
        &titles,
        &pairs,
        "",
        277_000
    ));

    // 2. Short ASCII substring trap ("AIKA" vs "Maika", "Eve" vs "Steve") MUST NOT match
    assert!(!artist_token_matches("AIKA", "Maika"));
    assert!(!artist_token_matches("Eve", "Steve"));
    assert!(!artist_token_matches("Ado", "Shadow"));
    assert!(artist_token_matches("Kenshi Yonezu", "Yonezu Kenshi"));
    let substr_trap = make_cand(
        "Blush",
        "Maika",
        vec![],
        "Blush",
        277_000,
        "Blush",
        "AIKA",
        "",
        277_000,
    );
    assert!(!passes_auto_match_gate(
        &substr_trap,
        &titles,
        &pairs,
        "",
        277_000
    ));

    // 3. Same artist & title, but wildly different duration (04:37 vs 02:10) MUST be rejected
    let wrong_dur = make_cand(
        "Blush",
        "AIKA",
        vec![],
        "Other EP",
        130_000,
        "Blush",
        "AIKA",
        "",
        277_000,
    );
    assert!(!passes_auto_match_gate(
        &wrong_dur, &titles, &pairs, "", 277_000
    ));

    // 4. Right artist + right title + compatible duration (even different album) MUST pass
    let right = make_cand(
        "Blush",
        "AIKA",
        vec![],
        "Blush - Single",
        276_000,
        "Blush",
        "AIKA",
        "Some Album",
        277_000,
    );
    assert!(passes_auto_match_gate(
        &right,
        &titles,
        &pairs,
        "Some Album",
        277_000
    ));

    // 5. Cross-language NetEase artist alias ("Kenshi Yonezu" <-> "米津玄師") MUST pass
    let alias_titles = vec!["KICK BACK".to_string()];
    let alias_pairs = vec![("Kenshi Yonezu".to_string(), "KICK BACK".to_string())];
    let alias_cand = make_cand(
        "KICK BACK",
        "米津玄師",
        vec!["Kenshi Yonezu"],
        "KICK BACK",
        193_000,
        "KICK BACK",
        "Kenshi Yonezu",
        "KICK BACK",
        193_000,
    );
    assert!(passes_auto_match_gate(
        &alias_cand,
        &alias_titles,
        &alias_pairs,
        "KICK BACK",
        193_000
    ));

    // 6. Generic placeholder artist ("Various Artists") requires album or tight duration
    let va_titles = vec!["夜に駆ける".to_string()];
    let va_pairs = vec![("Various Artists".to_string(), "夜に駆ける".to_string())];
    let va_good = make_cand(
        "夜に駆ける",
        "YOASOBI",
        vec![],
        "THE BOOK",
        261_000,
        "夜に駆ける",
        "Various Artists",
        "THE BOOK",
        261_000,
    );
    assert!(passes_auto_match_gate(
        &va_good, &va_titles, &va_pairs, "THE BOOK", 261_000
    ));
    let va_bad = make_cand(
        "夜に駆ける",
        "Random",
        vec![],
        "Other",
        248_000,
        "夜に駆ける",
        "Various Artists",
        "",
        261_000,
    );
    assert!(!passes_auto_match_gate(
        &va_bad, &va_titles, &va_pairs, "", 261_000
    ));
}

#[test]
fn manual_query_expected_meta_isolates_unrelated_manual_searches() {
    let unrelated =
        manual_query_expected_meta("Lemon 米津玄師", true, "Blush", "AIKA", "Blush", 277_000);
    assert_eq!(
        unrelated,
        (
            "Lemon 米津玄師".to_string(),
            String::new(),
            String::new(),
            0
        )
    );

    for (playing, query) in [
        ("Night", "Light"),
        ("Song (Part 1)", "Song (Part 2)"),
        ("Show", "Show Me Ado"),
    ] {
        let meta = manual_query_expected_meta(query, true, playing, "Ado", playing, 189_000);
        assert_eq!(meta, (query.into(), String::new(), String::new(), 0));
    }

    // Same artist, DIFFERENT song must NOT inherit the playing song's title/duration.
    let other_song_same_artist =
        manual_query_expected_meta("Usseewa Ado", true, "Show", "Ado", "Show - Single", 189_000);
    assert_eq!(
        other_song_same_artist,
        ("Usseewa Ado".to_string(), String::new(), String::new(), 0)
    );

    // Short artist/title substring traps ("shadow" contains "ado", "seven" contains "eve").
    for q in ["Shadow", "Seven"] {
        let res = manual_query_expected_meta(q, true, "Blush", "Ado / Eve", "Blush", 200_000);
        assert_eq!(res, (q.to_string(), String::new(), String::new(), 0));
    }

    // Prefilled search query (`title + artist`) and album search DO inherit playing metadata.
    let same_track = manual_query_expected_meta(
        "md (ay) ² NEXTLIGHT",
        true,
        "md (ay) ² (feat. 花隈千冬)",
        "NEXTLIGHT/purini",
        "NX WIRED",
        155_343,
    );
    assert_eq!(same_track.0, "md (ay) ² (feat. 花隈千冬)");

    let same_album = manual_query_expected_meta(
        "NX WIRED",
        true,
        "md (ay) ² (feat. 花隈千冬)",
        "NEXTLIGHT/purini",
        "NX WIRED",
        155_343,
    );
    assert_eq!(same_album.0, "md (ay) ² (feat. 花隈千冬)");
    assert_eq!(same_album.2, "NX WIRED");
}
