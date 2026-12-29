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
        ("Raving In The Simulation (feat. 陽)", "Genick", "Raving In The Simulation"),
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
