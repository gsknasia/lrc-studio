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
