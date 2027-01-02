use super::{
    artist::{artist_match_ratio, lead_agreement},
    scoring::{album_match_status, title_similarity},
    versions_agree,
};
use crate::model::SearchCandidate;
pub(crate) const MIN_AUTO_MATCH_SCORE: f64 = 58.0;
pub(crate) const MIN_AUTO_TITLE_SIM: f64 = 0.60;
pub(crate) const MAX_AUTO_DURATION_DIFF_MS: u64 = 15_000;
pub(crate) const MAX_AUTO_DURATION_DIFF_ALBUM_MISMATCH_MS: u64 = 8_000;

pub(crate) fn candidate_best_title_sim(accepted_titles: &[String], cand: &SearchCandidate) -> f64 {
    let mut best = 0.0f64;
    for exp in accepted_titles {
        best = best.max(title_similarity(exp, &cand.title));
        for alias in &cand.title_aliases {
            if !alias.trim().is_empty() {
                best = best.max(title_similarity(exp, alias));
            }
        }
    }
    best
}

pub(crate) fn candidate_best_artist_match(
    accepted_pairs: &[(String, String)],
    cand: &SearchCandidate,
) -> Option<f64> {
    let mut saw_expected = false;
    let mut best = 0.0f64;
    for (exp_artist, exp_title) in accepted_pairs {
        if let Some(ratio) = artist_match_ratio(
            exp_artist,
            exp_title,
            &cand.artist,
            &cand.title,
            &cand.artist_aliases,
        ) {
            saw_expected = true;
            if ratio > best {
                best = ratio;
            }
        }
    }
    saw_expected.then_some(best)
}

/// Strict anti-mismatch gate for automatic lyric fetching:
/// - Rejects low score or low title similarity
/// - HARD-REJECTS candidates with mismatched artist whenever the track has a non-generic artist
/// - HARD-REJECTS candidates whose duration differs significantly (>15s, or >8s when albums differ)
/// - When the playing track has only a generic/empty artist ("Various Artists" / "群星"), requires
///   high title similarity plus album or tight duration agreement
pub(crate) fn passes_auto_match_gate(
    cand: &SearchCandidate,
    accepted_titles: &[String],
    accepted_pairs: &[(String, String)],
    expected_album: &str,
    expected_duration_ms: u64,
) -> bool {
    check_match(
        cand,
        accepted_titles,
        accepted_pairs,
        expected_album,
        expected_duration_ms,
    )
    .is_ok()
}

pub(crate) fn check_match(
    cand: &SearchCandidate,
    accepted_titles: &[String],
    accepted_pairs: &[(String, String)],
    expected_album: &str,
    expected_duration_ms: u64,
) -> Result<(), &'static str> {
    let albums = if expected_album.trim().is_empty() {
        Vec::new()
    } else {
        vec![expected_album.to_string()]
    };
    check_match_with_albums(
        cand,
        accepted_titles,
        accepted_pairs,
        &albums,
        expected_duration_ms,
    )
}

pub(crate) fn check_match_with_albums(
    cand: &SearchCandidate,
    accepted_titles: &[String],
    accepted_pairs: &[(String, String)],
    expected_albums: &[String],
    expected_duration_ms: u64,
) -> Result<(), &'static str> {
    if !matches!(cand.source.as_str(), "qqmusic" | "netease") {
        return Err("unsupported source");
    }
    if !cand.score.is_finite() || cand.score < MIN_AUTO_MATCH_SCORE {
        return Err("low score");
    }
    let title = accepted_titles.first().ok_or("missing title")?;
    if !versions_agree(title, &cand.title, expected_duration_ms, cand.duration_ms)
        || super::decision::primary_title_conflict(title, &cand.title)
    {
        return Err("version conflict");
    }
    let guests_agree = |artist: &str, title: &str| {
        super::artist::explicit_guests_agree(
            artist,
            title,
            &[],
            &cand.artist,
            &cand.title,
            &cand.artist_aliases,
        )
    };
    if accepted_pairs
        .iter()
        .all(|(artist, title)| !guests_agree(artist, title))
        && !accepted_pairs.is_empty()
    {
        return Err("featured artist conflict");
    }
    let t_sim = candidate_best_title_sim(accepted_titles, cand);
    if t_sim < MIN_AUTO_TITLE_SIM {
        return Err("title mismatch");
    }
    let mut album: Option<bool> = None;
    for expected_album in expected_albums {
        match album_match_status(expected_album, &cand.album, title) {
            Some(true) => {
                album = Some(true);
                break;
            }
            Some(false) => {
                if album.is_none() {
                    album = Some(false);
                }
            }
            None => {}
        }
    }
    if cand.source == "qqmusic"
        && expected_duration_ms > 0
        && cand.duration_ms == 0
        && album != Some(true)
    {
        return Err("unverified duration");
    }
    if !duration_ok(expected_duration_ms, cand.duration_ms, album) {
        return Err("duration conflict");
    }
    let mut known = false;
    for (artist, pair_title) in accepted_pairs {
        // The same localized metadata pair must corroborate both guests and leads.
        if !guests_agree(artist, pair_title) {
            known = true;
            continue;
        }
        match lead_agreement(artist, &cand.artist, &cand.artist_aliases) {
            Some(true) => return Ok(()),
            Some(false) => {
                // Multi-collaborator cross-platform release (e.g. `NEXTLIGHT/purini` on QQ
                // vs `purini/花隈千冬` on NetEase for `md (ay) ² (feat. 花隈千冬)` on `NX WIRED`):
                // accept only when the candidate's PRIMARY lead is one of the expected leads,
                // overall artist coverage >= 50%, AND exact album + tight duration corroborate.
                let tight_dur = expected_duration_ms > 0
                    && cand.duration_ms > 0
                    && expected_duration_ms.abs_diff(cand.duration_ms) <= 3500;
                if album == Some(true)
                    && tight_dur
                    && super::artist::primary_actual_matches_any_expected_lead(
                        artist,
                        &cand.artist,
                        &cand.artist_aliases,
                    )
                    && artist_match_ratio(
                        artist,
                        pair_title,
                        &cand.artist,
                        &cand.title,
                        &cand.artist_aliases,
                    )
                    .is_some_and(|r| r >= 0.5)
                {
                    return Ok(());
                }
                known = true;
            }
            None => {}
        }
    }
    if known {
        return Err("lead artist mismatch");
    }
    if cand.score >= 70.
        && t_sim >= 0.80
        && corroborated(expected_duration_ms, cand.duration_ms, album)
    {
        Ok(())
    } else {
        Err("insufficient evidence without artist")
    }
}

/// Manual binding may be explicitly overridden, but it must not silently
/// accept conflicting versions or weak/incomplete identity metadata.
pub(crate) fn manual_bind_mismatch(
    title: &str,
    artist: &str,
    album: &str,
    duration: u64,
    cand: &SearchCandidate,
) -> Option<&'static str> {
    use super::normalize::{fold_artist_format, fold_presentation_width};
    let title = fold_presentation_width(title);
    let artist = fold_artist_format(artist);
    let album = fold_presentation_width(album);
    // The raw metadata still defines RecordingKey and is what gets persisted.
    let mut cand = cand.clone();
    cand.title = fold_presentation_width(&cand.title);
    cand.artist = fold_artist_format(&cand.artist);
    cand.album = fold_presentation_width(&cand.album);
    cand.title_aliases = cand
        .title_aliases
        .iter()
        .map(|s| fold_presentation_width(s))
        .collect();
    cand.artist_aliases = cand
        .artist_aliases
        .iter()
        .map(|s| fold_artist_format(s))
        .collect();
    let albums = album_match_status(&album, &cand.album, &title);
    if !versions_agree(&title, &cand.title, duration, cand.duration_ms)
        || super::decision::primary_title_conflict(&title, &cand.title)
    {
        return Some("version");
    }
    if !super::artist::explicit_guests_agree(
        &artist,
        &title,
        &[],
        &cand.artist,
        &cand.title,
        &cand.artist_aliases,
    ) {
        return Some("artist");
    }
    if candidate_best_title_sim(&[title], &cand) < MIN_AUTO_TITLE_SIM {
        return Some("title");
    }
    if albums == Some(false) {
        return Some("album");
    }
    if !duration_ok(duration, cand.duration_ms, albums) {
        return Some("duration");
    }
    match lead_agreement(&artist, &cand.artist, &cand.artist_aliases) {
        Some(true) => None,
        Some(false) => Some("artist"),
        None if corroborated(duration, cand.duration_ms, albums) => None,
        None => Some("evidence"),
    }
}

#[cfg(test)]
pub(crate) fn manual_bind_matches(
    title: &str,
    artist: &str,
    album: &str,
    duration: u64,
    cand: &SearchCandidate,
) -> bool {
    manual_bind_mismatch(title, artist, album, duration, cand).is_none()
}

pub(crate) fn duration_ok(a: u64, b: u64, album: Option<bool>) -> bool {
    a == 0
        || b == 0
        || a.abs_diff(b)
            <= if album == Some(false) {
                MAX_AUTO_DURATION_DIFF_ALBUM_MISMATCH_MS
            } else {
                MAX_AUTO_DURATION_DIFF_MS
            }
}

pub(crate) fn corroborated(a: u64, b: u64, album: Option<bool>) -> bool {
    album == Some(true) || (a > 0 && b > 0 && a.abs_diff(b) <= 3500)
}

pub(crate) fn local_match(
    title: &str,
    artist: &str,
    album: &str,
    ms: u64,
    meta: &crate::model::SongMeta,
) -> bool {
    use super::{
        artist::{explicit_guests_agree, same_recording_artists},
        normalize::normalize_key,
    };
    let key = normalize_key(title);
    if title.trim().is_empty()
        || (!title.trim().eq_ignore_ascii_case(meta.title.trim())
            && (key.is_empty() || key != normalize_key(&meta.title)))
    {
        return false;
    }
    let albums = album_match_status(album, &meta.album, title);
    if !versions_agree(title, &meta.title, ms, meta.duration_ms)
        || !duration_ok(ms, meta.duration_ms, albums)
        || !explicit_guests_agree(artist, title, &[], &meta.artist, &meta.title, &[])
    {
        return false;
    }
    match lead_agreement(artist, &meta.artist, &[]) {
        Some(true) => same_recording_artists(artist, title, &[], &meta.artist, &meta.title, &[]),
        Some(false) => false,
        None => corroborated(ms, meta.duration_ms, albums),
    }
}
