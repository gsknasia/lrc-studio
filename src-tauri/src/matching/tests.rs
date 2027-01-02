use super::{
    artist::lead_agreement, decision::select_recording, gate::check_match, versions_agree,
};
use crate::model::SearchCandidate;

fn result(title: &str, artist: &str, score: f64) -> SearchCandidate {
    SearchCandidate {
        source: "netease".into(),
        source_id: "1".into(),
        title: title.into(),
        artist: artist.into(),
        album: "".into(),
        duration_ms: 180000,
        has_verbatim_hint: true,
        score,
        cover_url: None,
        title_aliases: vec![],
        artist_aliases: vec![],
    }
}
#[test]
fn explicit_versions_are_symmetric() {
    for tag in [
        "(Live)",
        "(Instrumental)",
        "（伴奏）",
        "(Karaoke)",
        "[Off Vocal]",
        "- picco Remix",
        "(TV Size)",
        "(Sped Up)",
        "(Slowed + Reverb)",
        "Instrumental",
    ] {
        let alt = format!("Blush {tag}");
        assert!(!versions_agree("Blush", &alt, 180000, 180000), "{tag}");
        assert!(!versions_agree(&alt, "Blush", 180000, 180000), "{tag}");
    }
    assert!(versions_agree(
        "Live and Learn",
        "Live and Learn (feat. A)",
        0,
        0
    ));
    assert!(versions_agree(
        "Song",
        "Song (2022 Remastered)",
        180000,
        181000
    ));
    assert!(!versions_agree("Song", "Song (Remastered)", 180000, 190000));
}
#[test]
fn remix_identity_survives_aliases_and_high_score() {
    assert!(!versions_agree("Night A Remix", "Night B Remix", 0, 0));
    let mut c = result("Night (B Remix)", "Artist", 130.);
    c.title_aliases.push("Night (A Remix)".into());
    assert_eq!(
        check_match(
            &c,
            &["Night (A Remix)".into()],
            &[("Artist".into(), "Night".into())],
            "",
            180000
        ),
        Err("version conflict")
    );
    assert!(versions_agree(
        "Night (picco Remix)",
        "Night - PICCO remix",
        0,
        0
    ));
}
#[test]
fn guests_do_not_establish_lead_identity() {
    for (a, b) in [
        ("Alpha feat. Eve", "Delta feat. Eve"),
        ("Alpha & Beta feat. Eve", "Delta / Eve"),
        ("Alpha / Eve", "Delta / Eve"),
        ("AIKA", "Maika"),
    ] {
        assert_eq!(lead_agreement(a, b, &[]), Some(false));
    }
    assert_eq!(
        lead_agreement("Alpha & Beta", "Beta / Alpha", &[]),
        Some(true)
    );
    assert_eq!(
        lead_agreement("Kenshi Yonezu", "米津玄師", &["Yonezu Kenshi".into()]),
        Some(true)
    );
}
#[test]
fn same_recording_groups_sources_but_refuses_close_rivals() {
    let a = result("Blush", "AIKA", 95.);
    let mut b = result("Blush", "AIKA", 94.);
    b.source = "qqmusic".into();
    b.duration_ms += 800;
    let mut rival = result("Blush", "Other", 90.);
    assert_eq!(select_recording(&[&a, &b]).unwrap().len(), 2);
    assert!(select_recording(&[&a, &b, &rival]).is_none());
    rival.score = 85.;
    assert_eq!(select_recording(&[&a, &b, &rival]).unwrap().len(), 2);
    rival.artist = "AIKA".into();
    rival.score = 93.;
    rival.duration_ms += 9000;
    assert!(select_recording(&[&a, &rival]).is_none());
}

#[test]
fn cover_requires_same_release_artist_and_source() {
    let mut item = result("Echo", "Alice", 99.);
    item.album = "Echo".into();
    item.cover_url = Some("art".into());
    let lookup = |items: &[SearchCandidate], album| {
        super::decision::album_cover(items, "netease", "Echo", "Alice", album, 180000)
    };
    assert_eq!(lookup(&[item.clone()], "Echo").as_deref(), Some("art"));
    for album in ["", "Echo (Deluxe)", "Best Hits"] {
        assert!(lookup(&[item.clone()], album).is_none());
    }
    let mut other = item.clone();
    other.cover_url = Some("different".into());
    assert!(lookup(&[item.clone(), other], "Echo").is_none());
    item.source = "qqmusic".into();
    assert!(lookup(&[item.clone()], "Echo").is_none());
    item.source = "netease".into();
    item.artist = "Malice".into();
    assert!(lookup(&[item], "Echo").is_none());
}

#[test]
fn cover_without_album_requires_unambiguous_recording_and_lead_artist() {
    let mut item = result("Blush", "AIKA", 99.);
    item.album = "Blush".into();
    item.cover_url = Some("art".into());
    assert_eq!(
        super::decision::track_cover_without_album(&[item.clone()], "netease", "Blush", "AIKA", 180000)
            .as_deref(),
        Some("art")
    );
    let mut rival = item.clone();
    rival.cover_url = Some("other-art".into());
    assert!(
        super::decision::track_cover_without_album(&[item.clone(), rival], "netease", "Blush", "AIKA", 180000)
            .is_none()
    );
    item.artist = "Maika".into();
    assert!(
        super::decision::track_cover_without_album(&[item], "netease", "Blush", "AIKA", 180000)
            .is_none()
    );
}

#[test]
fn cover_candidates_without_album_collects_multi_release_covers_strictly() {
    let mut single = result("cocoro*cosmetic", "KOTONOHOUSE", 101.);
    single.album = "cocoro*cosmetic".into();
    single.duration_ms = 163_500;
    single.cover_url = Some("single-art".into());

    let mut ost = result("cocoro*cosmetic", "KOTONOHOUSE", 101.);
    ost.album = "Arcaea Sound Collection: Memories of Serenity".into();
    ost.duration_ms = 163_506;
    ost.cover_url = Some("arcaea-art".into());

    let mut wrong_artist = result("cocoro*cosmetic", "OtherArtist", 101.);
    wrong_artist.cover_url = Some("wrong-art".into());

    let candidates = super::decision::track_cover_candidates_without_album(
        &[single, ost, wrong_artist],
        "netease",
        "cocoro*cosmetic",
        "KOTONOHOUSE",
        0,
    );
    assert_eq!(candidates, vec!["single-art".to_string(), "arcaea-art".to_string()]);
}

#[test]
fn album_cover_ignores_zero_width_spaces_in_album_name() {
    let mut item = result("√R/GM", "qqq :)", 101.);
    item.album = "MUGEN ∞ compilation vol\u{200b}.\u{200b}4".into();
    item.duration_ms = 192_264;
    item.cover_url = Some("mugen-art".into());
    assert_eq!(
        super::decision::album_cover(
            &[item],
            "netease",
            "√R/GM",
            "qqq :)",
            "MUGEN ∞ compilation vol.4",
            192_264,
        )
        .as_deref(),
        Some("mugen-art")
    );
}

#[test]
fn unknown_album_rejects_competing_recordings_even_with_one_cover() {
    let mut first = result("Echo", "Alice", 99.);
    first.cover_url = Some("first".into());
    let mut rival = result("Echo", "Alice", 98.);
    rival.duration_ms += 9000;
    assert!(super::decision::track_cover_candidates_without_album(
        &[first, rival], "netease", "Echo", "Alice", 0,
    ).is_empty());
}

#[test]
fn no_album_or_thumbnail_requires_exact_track_and_consistent_art() {
    let mut song = result("Echo", "Alice", 99.);
    song.cover_url = Some("art".into());
    song.has_verbatim_hint = false;
    let find = |list: &[SearchCandidate]| {
        super::decision::track_cover_without_album(list, "netease", "Echo", "Alice", 0)
    };
    assert_eq!(find(&[song.clone()]).as_deref(), Some("art"));
    let mut other = song.clone();
    other.album = "Compilation".into();
    other.cover_url = None;
    assert!(find(&[song.clone(), other]).is_none());
    song.title = "Echoes".into();
    assert!(find(&[song]).is_none());
}

#[test]
fn qq_cover_prioritizes_the_reported_album_and_rejects_close_conflicts() {
    let mut album = result("Echo", "Alice", 112.);
    album.source = "qqmusic".into();
    album.album = "First-Light".into();
    album.cover_url = Some("original".into());
    let mut other = album.clone();
    other.score = 130.;
    other.album = "First Light (Deluxe)".into();
    other.cover_url = Some("other".into());
    let find = |list: &[SearchCandidate]| {
        super::decision::album_cover(list, "qqmusic", "Echo", "Alice", "First Light", 180000)
    };
    assert_eq!(find(&[other.clone(), album.clone()]).as_deref(), Some("original"));
    other.album = album.album.clone();
    other.score = 110.;
    assert!(find(&[other, album]).is_none());
}

#[test]
fn cover_title_and_artist_without_album_or_duration() {
    for (title, artist, catalog_title) in [
        ("インドア系ならトラックメイカー", "Yunomi", "インドア系ならトラックメイカー"),
        ("Raving In The Simulation (feat. 陽)", "Genick / 陽", "Raving In The Simulation"),
    ] {
        let mut song = result(catalog_title, artist, 99.);
        song.cover_url = Some("verified-art".into());
        assert_eq!(
            super::decision::track_cover_without_album(&[song], "netease", title, artist, 0)
                .as_deref(),
            Some("verified-art")
        );
    }
}

#[test]
fn mixed_script_artist_boundaries_and_aliases() {
    for (a, b) in [
        ("AIKA", "Maika翻唱"),
        ("AIKA", "Maikaé"),
        ("周杰伦", "小周杰伦"),
        ("小林", "小林幸子"),
    ] {
        assert_eq!(lead_agreement(a, b, &[]), Some(false));
    }
    assert!(super::artist::same_artist("YOASOBI", "YOASOBI (ヨアソビ)"));
    assert!(super::artist::same_artist("Aimer", "Aimer (エメ / エメー)"));
    assert!(!super::artist::same_artist("YOASOBI", "YOASOBI / Alice"));
    assert!(!super::artist::same_artist("A / A", "A / B"));
    assert!(!super::artist::same_artist("A / B", "A / A"));
    assert!(!super::artist::same_artist("A / B", "A (B) / C"));
    assert!(!super::artist::same_artist("A (B) / C", "A / B"));
    assert_eq!(lead_agreement("ヨアソビ (YOASOBI)", "YOASOBI", &[]), Some(true));
    assert_eq!(lead_agreement("米津玄師feat. 菅田将暉", "米津玄師", &[]), Some(true));
    assert!(super::artist::same_recording_artists(
        "米津玄師",
        "",
        &["Kenshi Yonezu".into()],
        "Kenshi Yonezu",
        "",
        &[]
    ));
    assert!(!super::artist::same_recording_artists(
        "米津玄師 / 宇多田ヒカル",
        "",
        &["Kenshi Yonezu".into()],
        "Kenshi Yonezu",
        "",
        &[]
    ));
}

#[test]
fn version_combinations_and_unknown_duration_bridge() {
    for variant in [
        "Night (feat. Miku) picco Remix",
        "Night (English Ver.)",
        "Night (Japanese Ver.)",
        "Night (英語版)",
        "Night (國語版)",
        "Night (Piano)",
        "Night (Game Size)",
        "Night (Orchestral)",
        "Night (Extended)",
    ] {
        assert!(!versions_agree("Night", variant, 0, 0), "{variant}");
    }
    assert!(!versions_agree("Song (Live) Instrumental", "Song Instrumental", 0, 0));
    assert!(versions_agree("The Piano", "The Piano (feat. Alice)", 0, 0));
    // Bare remix on a title containing "Live" must not emit a bogus "live" version tag.
    assert!(!versions_agree(
        "Live and Learn picco Remix",
        "Live and Learn (Live) picco Remix",
        0,
        0
    ));
    let mut a = result("Night", "Artist", 100.);
    let b = a.clone();
    let mut c = b.clone();
    a.duration_ms = 0;
    c.duration_ms += 80000;
    assert!(select_recording(&[&a, &b, &c]).is_none());
    assert_eq!(super::scoring::album_match_status("One", "Alone", "Night"), Some(false));

    // Multi-album check preserves both original SMTC album and cross-region resolved album.
    let mut cand = result("アイドル", "YOASOBI", 105.);
    cand.album = "THE BOOK 3".into();
    cand.duration_ms = 190_000;
    assert!(super::gate::check_match_with_albums(
        &cand,
        &["Idol".into(), "アイドル".into()],
        &[("YOASOBI".into(), "Idol".into())],
        &["THE BOOK 3".into(), "ザ・ブック 3".into()],
        180_000,
    )
    .is_ok());
}

#[test]
fn cross_source_feat_and_release_suffix_matching() {
    // Album normalization strips streaming `- Single` / `- EP` suffixes while keeping editions distinct.
    assert_eq!(
        super::normalize::normalize_album_key("Show - Single"),
        super::normalize::normalize_album_key("Show")
    );
    assert_eq!(
        super::normalize::normalize_album_key("THE BOOK (EP)"),
        super::normalize::normalize_album_key("THE BOOK")
    );
    assert_ne!(
        super::normalize::normalize_album_key("Echo"),
        super::normalize::normalize_album_key("Echo (Deluxe)")
    );

    // Same recording across QQ (`title (feat. B)` + `A`) and NetEase (`title` + `A / B`)
    // must unify instead of triggering false ambiguity.
    let mut qq = result("Raving In The Simulation (feat. 陽)", "Genick", 108.);
    qq.source = "qqmusic".into();
    qq.duration_ms = 212_000;
    let mut ncm = result("Raving In The Simulation", "Genick / 陽", 105.);
    ncm.source = "netease".into();
    ncm.duration_ms = 212_000;
    let group = select_recording(&[&qq, &ncm]).expect("feat in title vs artist should unify");
    assert_eq!(group.len(), 2);

    // Circle/producer split credit on exact album + tight duration passes, while unrelated
    // guest overlap without matching album still fails.
    let mut ncm_circle = result("md (ay) ²", "purini / 花隈千冬", 106.);
    ncm_circle.source = "netease".into();
    ncm_circle.album = "NX WIRED".into();
    ncm_circle.duration_ms = 155_343;
    assert!(super::gate::check_match_with_albums(
        &ncm_circle,
        &["md (ay) ² (feat. 花隈千冬)".into()],
        &[("NEXTLIGHT / purini".into(), "md (ay) ² (feat. 花隈千冬)".into())],
        &["NX WIRED".into()],
        155_343,
    )
    .is_ok());

    let mut wrong_lead = result("Echo", "Delta / Eve", 100.);
    wrong_lead.album = "Other".into();
    wrong_lead.duration_ms = 180_000;
    assert!(super::gate::check_match_with_albums(
        &wrong_lead,
        &["Echo".into()],
        &[("Alpha / Eve".into(), "Echo".into())],
        &["Same".into()],
        180_000,
    )
    .is_err());

    // `album_cover` matches `- Single` on NetEase too.
    let mut ncm_single = result("Show", "Ado", 105.);
    ncm_single.source = "netease".into();
    ncm_single.album = "Show".into();
    ncm_single.cover_url = Some("https://p2.music.126.net/show/1.jpg?param=300y300".into());
    assert_eq!(
        super::decision::album_cover(&[ncm_single], "netease", "Show", "Ado", "Show - Single", 189_000)
            .as_deref(),
        Some("https://p2.music.126.net/show/1.jpg?param=300y300")
    );
}

#[test]
fn second_pass_audit_matching_regressions() {
    use super::{
        artist::{artist_match_ratio, artist_token_matches, extract_artist_tokens},
        gate::MIN_AUTO_TITLE_SIM,
        scoring::{score_candidate, title_similarity},
    };

    // H2: `same_recording` strips bilingual parenthetical translations appended by QQ Music.
    let mut ncm_jp = result("ノンブレス・オブリージュ", "ピノキオピー", 108.);
    ncm_jp.source = "netease".into();
    let mut qq_jp = result(
        "ノンブレス・オブリージュ (无呼吸义务Non-breath oblige)",
        "ピノキオピー",
        106.,
    );
    qq_jp.source = "qqmusic".into();
    let unified = select_recording(&[&ncm_jp, &qq_jp])
        .expect("QQ bilingual trailing paren must unify with NetEase recording");
    assert_eq!(unified.len(), 2);

    // H3: `extract_artist_tokens` splits `feat.` / `ft.` / `prod.` inside artist credits.
    assert_eq!(
        extract_artist_tokens("米津玄師 feat. 菅田将暉", ""),
        vec!["米津玄師".to_string(), "菅田将暉".to_string()]
    );
    assert_eq!(
        extract_artist_tokens("Artist (feat. Guest A / Guest B)", ""),
        vec!["Artist".to_string(), "Guest A".to_string(), "Guest B".to_string()]
    );
    let ratio = artist_match_ratio("米津玄師 feat. 菅田将暉", "灰色と青", "米津玄師", "灰色と青", &[]);
    assert_eq!(ratio, Some(0.5));
    let feat_score = score_candidate(
        "灰色と青",
        "米津玄師 feat. 菅田将暉",
        "BOOTLEG",
        212_000,
        "灰色と青",
        "米津玄師",
        "BOOTLEG",
        212_000,
        true,
    );
    assert!(feat_score >= 100.0, "expected strong score without -55 penalty, got {feat_score}");

    // H4: order-sensitive title similarity rejects anagrams, numbered sequels & short substrings.
    for (a, b) in [
        ("Heart", "Earth"),
        ("Part 1", "Part 2"),
        ("Night", "Light"),
        ("Rain", "Pain"),
        ("花", "花火"),
        ("Run", "Runner"),
        ("Song", "Song 2"),
    ] {
        let sim = title_similarity(a, b);
        assert!(
            sim < MIN_AUTO_TITLE_SIM,
            "expected {a:?} vs {b:?} < {MIN_AUTO_TITLE_SIM}, got {sim}"
        );
    }
    assert!(title_similarity("夜に駆ける", "夜にかける") >= MIN_AUTO_TITLE_SIM);
    assert!(title_similarity("Color", "Colour") >= MIN_AUTO_TITLE_SIM);
    assert!(title_similarity("ノンブレス・オブリージュ (无呼吸义务)", "ノンブレス・オブリージュ") >= 0.99);

    // M12: `(feat. DJ Snake)` must not trigger false `dj` version conflict.
    assert!(versions_agree(
        "Turn Down for What",
        "Turn Down for What (feat. DJ Snake)",
        213_000,
        213_000
    ));
    assert!(!versions_agree(
        "Turn Down for What",
        "Turn Down for What (DJ Mix)",
        213_000,
        213_000
    ));

    // M13: leading `FT` band names stay intact; 1-word names don't match distinct multi-word artists.
    assert_eq!(lead_agreement("FT Island", "FT Island", &[]), Some(true));
    assert_eq!(lead_agreement("FT Island", "Other", &[]), Some(false));
    assert!(!artist_token_matches("Queen", "Queen Bee"));
    assert!(!artist_token_matches("Drake", "Nick Drake"));
    assert!(artist_token_matches("Beatles", "The Beatles"));
    assert!(artist_token_matches("Tiesto", "DJ Tiesto"));

    // Low #1: `album_cover` treats NetEase CDN shards (`p1`/`p2`) as the same artwork.
    let mut s1 = result("Echo", "Alice", 102.);
    s1.album = "Echo".into();
    s1.cover_url = Some("https://p1.music.126.net/abc/123.jpg?param=300y300".into());
    let mut s2 = s1.clone();
    s2.cover_url = Some("https://p2.music.126.net/abc/123.jpg?param=300y300".into());
    assert!(
        super::decision::album_cover(&[s1, s2], "netease", "Echo", "Alice", "Echo", 180_000)
            .is_some()
    );

    // Third-pass regressions:
    // 1. Multi-byte UTF-8 punctuation in ASCII titles must never panic in word-boundary matching.
    assert!(title_similarity("（Run）", "a（Run）b") < MIN_AUTO_TITLE_SIM);
    assert!(title_similarity("【Love】", "x【Love】y") < MIN_AUTO_TITLE_SIM);
    assert!(title_similarity("Don't Stop", "Dont Stop Believin'") < MIN_AUTO_TITLE_SIM);

    // 2. `same_recording` must NOT collapse distinct non-version parentheticals or numbered parts.
    let part1 = result("Song (Part 1)", "Alice", 102.);
    let part2 = result("Song (Part 2)", "Alice", 101.);
    assert!(select_recording(&[&part1, &part2]).is_none());

    let opening = result("Theme (Opening)", "Alice", 102.);
    let ending = result("Theme (Ending)", "Alice", 100.);
    assert!(select_recording(&[&opening, &ending]).is_none());

    let bare_song = result("Song", "Alice", 102.);
    assert!(select_recording(&[&bare_song, &part2]).is_none());
}

#[test]
fn shared_alias_does_not_merge_distinct_parts() {
    for (left, right, alias) in [
        ("Song (Part 1)", "Song (Part 2)", "Song"),
        ("Theme (Opening)", "Theme (Ending)", "Theme"),
    ] {
        let mut a = result(left, "AIKA", 95.);
        let mut b = result(right, "AIKA", 94.);
        a.title_aliases.push(alias.into());
        b.title_aliases.push(alias.into());
        assert!(select_recording(&[&a, &b]).is_none());
    }
}

#[test]
fn manual_binding_rejects_conflicting_versions_even_with_aliases() {
    use super::gate::manual_bind_matches;
    let mut candidate = result("Song", "Artist", 100.0);
    assert!(manual_bind_matches("Song", "Artist", "", 180_000, &candidate));
    assert!(!manual_bind_matches("Song (Live)", "Artist", "", 180_000, &candidate));
    candidate.title = "Song (Part 2)".into();
    candidate.title_aliases.push("Song (Part 1)".into());
    assert!(!manual_bind_matches("Song (Part 1)", "Artist", "", 180_000, &candidate));
    assert!(check_match(&candidate, &["Song (Part 1)".into()],
        &[("Artist".into(), "Song (Part 1)".into())], "", 180_000).is_err());
    candidate.title = "Song".into();
    candidate.album = "Live Album".into();
    assert!(!manual_bind_matches("Song", "Artist", "Studio Album", 180_000, &candidate));
}

#[test]
fn manual_binding_accepts_only_format_equivalence_without_hiding_real_conflicts() {
    use super::gate::{manual_bind_matches, manual_bind_mismatch};
    let mut candidate = result("S.O.S.G.A.L (feat. rinahamu)", "nyamura / rinahamu", 100.);
    candidate.album = "S.O.S.G.A.L".into();
    assert!(manual_bind_matches("S.O.S.G.A.L (feat. rinahamu)", "nyamura/rinahamu", "", 180_000, &candidate));
    assert!(manual_bind_matches("Ｓ．Ｏ．Ｓ．Ｇ．Ａ．Ｌ（feat.　rinahamu）", "nyamura　／　rinahamu", "Ｓ．Ｏ．Ｓ．Ｇ．Ａ．Ｌ", 180_000, &candidate));
    assert!(manual_bind_matches("S.O.S.G.A.L (feat. rinahamu)", "nyamura/rinahamu", "S.O.S.G.A.L", 180_000, &candidate));
    candidate.album = "A different album".into();
    assert_eq!(manual_bind_mismatch("S.O.S.G.A.L (feat. rinahamu)", "nyamura/rinahamu", "Studio Album", 180_000, &candidate), Some("album"));
    candidate.album.clear();
    candidate.duration_ms = 210_000;
    assert_eq!(manual_bind_mismatch("S.O.S.G.A.L (feat. rinahamu)", "nyamura/rinahamu", "", 180_000, &candidate), Some("duration"));
    candidate.duration_ms = 180_000;
    candidate.artist = "notnyamura / rinahamu".into();
    assert_eq!(manual_bind_mismatch("S.O.S.G.A.L (feat. rinahamu)", "nyamura/rinahamu", "", 180_000, &candidate), Some("artist"));
    candidate.artist = "nyamura/rinahamu".into();
    for (a, b) in [("Song （Ｐａｒｔ １）", "Song (Part 2)"),
                   ("Song （Ｏｐｅｎｉｎｇ）", "Song (Ending)"),
                   ("Song (Live)", "Song")] {
        candidate.title = b.into();
        assert_eq!(manual_bind_mismatch(a, "nyamura/rinahamu", "", 180_000, &candidate), Some("version"));
    }
}

#[test]
fn audit_mixed_version_guest_and_unknown_detail_guard() {
    use super::{artist::artist_token_matches, scoring::title_similarity};
    for tag in ["Live版", "DJ版", "Remix版", "翻唱版", "加速版", "2024 Mix", "Prodigy Remix", "FTW Remix", "feat. Bob Remix", "with Orchestra"] {
        assert!(!versions_agree("Echo", &format!("Echo ({tag})"), 180_000, 180_000), "{tag}");
    }
    for (a,b) in [("Show","Show Me"),("Love","Love You"),("ありがとう","ありがとうさようなら")] {
        assert!(title_similarity(a,b)<super::gate::MIN_AUTO_TITLE_SIM, "{a}/{b}");
    }
    assert!(!artist_token_matches("Taylor Swift","Taylor Swift Tribute"));
    assert!(!artist_token_matches("Ben Folds","Ben Folds Five"));
    let solo = result("Echo", "Alice", 102.);
    let guest = result("Echo (feat. Bob)", "Alice", 101.);
    assert!(select_recording(&[&solo, &guest]).is_none());
    let cross = result("Echo", "Alice / Bob", 101.);
    assert_eq!(select_recording(&[&guest, &cross]).unwrap().len(), 2);
    let mut qq = solo.clone();
    qq.source = "qqmusic".into();
    qq.duration_ms = 0;
    assert!(check_match(&qq, &["Echo".into()], &[("Alice".into(),"Echo".into())], "",180_000).is_err());
    assert!(select_recording(&[&solo, &qq]).is_none());
}

#[test]
fn round2_h5_m13_guest_roles_and_aliases_are_preserved() {
    use super::artist::{explicit_guests_agree, extract_artist_tokens};
    assert_eq!(
        lead_agreement("Alice", "Delta feat. Bob & Alice", &[]),
        Some(false)
    );
    assert_eq!(
        lead_agreement("Bob", "Alpha & Delta ft: Bob / Charlie", &[]),
        Some(false)
    );
    assert_eq!(
        lead_agreement("Delta", "Alpha (feat. Bob (ボブ)) / Delta", &[]),
        Some(true)
    );
    assert_eq!(
        lead_agreement("Bob", "Alpha (feat. Bob (ボブ)) / Delta", &[]),
        Some(false)
    );
    assert_eq!(
        extract_artist_tokens("Alice Prod. by Charlie", ""),
        ["Alice", "Charlie"]
    );
    assert_eq!(
        extract_artist_tokens("Alice", "Song (Feat: Bob (ボブ) / Charlie)"),
        ["Alice", "Bob", "ボブ", "Charlie"]
    );
    assert_eq!(
        extract_artist_tokens("Alice", "Song feat. Bob (ボブ)"),
        ["Alice", "Bob", "ボブ"]
    );
    assert_eq!(extract_artist_tokens("FT Island", ""), ["FT Island"]);
    assert_eq!(
        super::normalize::clean_title_for_search("Song (Feat: Bob (ボブ))"),
        "Song"
    );
    assert_eq!(
        super::normalize::clean_title_for_search("Song feat. Bob (ボブ)"),
        "Song"
    );
    assert!(!explicit_guests_agree(
        "Alice feat. Bob & Charlie",
        "Echo",
        &[],
        "Alice feat. Bob",
        "Echo",
        &[]
    ));
    assert!(explicit_guests_agree(
        "Alice (feat. Bob (ボブ))",
        "Echo",
        &[],
        "Alice / ボブ",
        "Echo",
        &[]
    ));
    assert!(explicit_guests_agree(
        "Alice feat. ボブ",
        "Echo",
        &[],
        "Bob / Alice",
        "Echo",
        &["ボブ".into()]
    ));
    assert!(!explicit_guests_agree(
        "Alice feat. Bob & Charlie",
        "Echo",
        &[],
        "Bob (Charlie) / Alice",
        "Echo",
        &[]
    ));
    let wrong = result("Echo", "Delta feat. Bob & Alice", 123.);
    assert_eq!(
        check_match(
            &wrong,
            &["Echo (feat. Bob)".into()],
            &[("Alice".into(), "Echo (feat. Bob)".into())],
            "",
            180_000
        ),
        Err("lead artist mismatch")
    );
    let solo = result("Echo", "Alice", 120.);
    assert_eq!(
        super::gate::manual_bind_mismatch("Echo (feat. Bob)", "Alice", "", 180_000, &solo),
        Some("artist")
    );
}

#[test]
fn round2_h6_m11_translation_gate_and_grouping() {
    use super::{normalize::search_translation_base, scoring::title_similarity};
    for (bare, alternate) in [
        ("사랑을 했다", "사랑을 했다 (LOVE SCENARIO)"),
        ("봄날", "봄날 (Spring Day)"),
        ("地球儀", "地球儀 (地球仪Spinning Globe)"),
        ("紅蓮華", "紅蓮華 (红莲华)"),
        ("Lemon", "Lemon (柠檬)"),
        ("Show", "Show (唱)"),
    ] {
        assert_eq!(search_translation_base(alternate).as_deref(), Some(bare));
        assert_eq!(title_similarity(bare, alternate), 1.0);
        let a = result(bare, "Alice", 120.);
        let b = result(alternate, "Alice", 119.);
        assert!(
            check_match(
                &b,
                &[bare.into()],
                &[("Alice".into(), bare.into())],
                "",
                180_000
            )
            .is_ok(),
            "{alternate}"
        );
        assert_eq!(select_recording(&[&a, &b]).unwrap().len(), 2, "{alternate}");
    }
    for (bare, alt) in [
        ("Song", "Song (X)"),
        ("Song", "Song (Part 2)"),
        ("地球儀", "地球儀 (別世界Other World)"),
        ("紅蓮華", "紅蓮華 (白露)"),
        ("봄날", "봄날 (Live)"),
        ("봄날", "봄날 (라이브)"),
    ] {
        assert_eq!(search_translation_base(alt), None, "{alt}");
        let mut a = result(bare, "Alice", 120.);
        let mut b = result(alt, "Alice", 119.);
        a.title_aliases.push(bare.into());
        b.title_aliases.push(bare.into());
        assert!(select_recording(&[&a, &b]).is_none(), "{alt}");
    }
    let a = result("Echo", "Alice feat. Bob & Charlie", 120.);
    let b = result("Echo", "Alice / Bob / Charlie", 119.);
    assert_eq!(select_recording(&[&a, &b]).unwrap().len(), 2);
    let c = result("Echo", "Alice feat. Bob", 119.);
    assert!(select_recording(&[&a, &c]).is_none());
}

#[test]
fn round2_m12_guest_artist_names_are_not_versions() {
    for title in [
        "Echo (feat. Little Mix)",
        "Echo (feat. The Piano Guys)",
        "Echo (feat. Live)",
        "Echo - (Feat. DJ Artist)",
        "Echo - (ft. DJ Artist)",
        "Echo feat. Live",
    ] {
        assert!(versions_agree("Echo", title, 180_000, 180_000), "{title}");
    }
    for title in [
        "Echo (feat. Bob Remix)",
        "Echo (feat. Bob Live Ver.)",
        "Echo - (feat. DJ Artist) Live",
        "Echo (feat. Alice) (Instrumental)",
    ] {
        assert!(!versions_agree("Echo", title, 180_000, 180_000), "{title}");
    }
}

#[test]
fn round2_remaster_grouping_retains_tight_duration_guard() {
    let bare = result("Echo", "Alice", 120.);
    let mut master = result("Echo (2024 Remastered)", "Alice", 119.);
    master.duration_ms = 181_000;
    assert_eq!(select_recording(&[&bare,&master]).unwrap().len(), 2);
    master.duration_ms = 190_000;
    assert!(select_recording(&[&bare,&master]).is_none());
    master.duration_ms = 180_000;
    master.title = "Echo (Different Remaster)".into();
    master.title_aliases.push("Echo".into());
    assert!(select_recording(&[&bare,&master]).is_none());
}
