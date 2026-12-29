use super::{
    artist::{extract_title_featured_artists, same_artist_with_aliases},
    normalize::{clean_title_for_search, normalize_album_key, normalize_key},
    versions_agree,
};
use crate::model::SearchCandidate;

fn with_title_feat(artist: &str, title: &str) -> Option<String> {
    let feats = extract_title_featured_artists(title);
    if feats.is_empty() {
        return None;
    }
    Some(format!("{} / {}", artist, feats.join(" / ")))
}

fn same_recording(a: &SearchCandidate, b: &SearchCandidate) -> bool {
    if !versions_agree(&a.title, &b.title, a.duration_ms, b.duration_ms) {
        return false;
    }
    let title_match = std::iter::once(&a.title).chain(&a.title_aliases).any(|t| {
        let key = normalize_key(&clean_title_for_search(t));
        !key.is_empty()
            && std::iter::once(&b.title)
                .chain(&b.title_aliases)
                .any(|u| key == normalize_key(&clean_title_for_search(u)))
    });
    let artist_match =
        same_artist_with_aliases(&a.artist, &a.artist_aliases, &b.artist, &b.artist_aliases)
            || with_title_feat(&a.artist, &a.title).is_some_and(|af| {
                same_artist_with_aliases(&af, &a.artist_aliases, &b.artist, &b.artist_aliases)
            })
            || with_title_feat(&b.artist, &b.title).is_some_and(|bf| {
                same_artist_with_aliases(&a.artist, &a.artist_aliases, &bf, &b.artist_aliases)
            });
    title_match
        && artist_match
        && (a.duration_ms == 0
            || b.duration_ms == 0
            || a.duration_ms.abs_diff(b.duration_ms) <= 3500)
}

/// Input is score-sorted. Only fetch and merge translations within the winning recording.
pub(crate) fn select_recording<'a>(
    sorted: &[&'a SearchCandidate],
) -> Option<Vec<&'a SearchCandidate>> {
    let Some((&best, others)) = sorted.split_first() else {
        return Some(Vec::new());
    };
    let mut group = vec![best];
    for &other in others {
        if group.iter().all(|prior| same_recording(prior, other)) {
            group.push(other)
        } else if best.score - other.score <= 5. {
            return None;
        }
    }
    Some(group)
}

fn clean_album_key(album: &str) -> String {
    album
        .chars()
        .filter(|c| !matches!(c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}'))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

// A title/artist match alone cannot distinguish an album from a single or compilation.
pub(crate) fn album_cover(
    results: &[SearchCandidate],
    source: &str,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
) -> Option<String> {
    use super::gate::passes_auto_match_gate;
    let expected_album_key = clean_album_key(album);
    let expected_norm_album = normalize_album_key(album);
    if expected_album_key.is_empty() || title.trim().is_empty() || artist.trim().is_empty() {
        return None;
    }
    let titles = [title.to_owned()];
    let pairs = [(artist.to_owned(), title.to_owned())];
    let mut matches: Vec<_> = results.iter().filter(|item| {
        let album_ok = clean_album_key(&item.album) == expected_album_key
            || (!expected_norm_album.is_empty()
                && normalize_album_key(&item.album) == expected_norm_album);
        item.source == source
            && album_ok
            && passes_auto_match_gate(item, &titles, &pairs, album, duration_ms)
    }).collect();
    matches.sort_by(|a, b| b.score.total_cmp(&a.score));
    let group = select_recording(&matches)?;
    // QQ scoring includes album and duration. Don't let a low-ranked hit veto
    // the winning release, but keep conflicting close scores ambiguous.
    let top = group.first()?.score;
    let mut urls = group.iter()
        .filter(|item| source != "qqmusic" || top - item.score <= 5.0)
        .filter_map(|item| item.cover_url.as_deref())
        .filter(|url| !url.is_empty());
    let first = urls.next()?;
    urls.all(|url| url == first).then(|| first.to_owned())
}

/// Direct fallback when no usable SMTC thumbnail is available for comparison.
pub(crate) fn track_cover_without_album(
    results: &[SearchCandidate],
    source: &str,
    title: &str,
    artist: &str,
    duration_ms: u64,
) -> Option<String> {
    let urls = track_cover_candidates_without_album(results, source, title, artist, duration_ms);
    if urls.len() != 1 { return None; }
    let expected = normalize_key(&clean_title_for_search(title));
    if expected.is_empty() { return None; }
    let mut exact = results.iter().filter(|item| {
        item.source == source && item.score.is_finite()
            && std::iter::once(&item.title).chain(&item.title_aliases)
                .any(|t| normalize_key(&clean_title_for_search(t)) == expected)
            && super::artist::lead_agreement(artist, &item.artist, &item.artist_aliases) == Some(true)
            && versions_agree(title, &item.title, duration_ms, item.duration_ms)
            && (duration_ms == 0 || item.duration_ms == 0 || duration_ms.abs_diff(item.duration_ms) <= 3500)
    });
    let url = urls.first()?;
    let first = exact.next()?;
    if first.cover_url.as_ref() != Some(url) || exact.any(|item| item.cover_url.as_ref() != Some(url)) {
        return None;
    }
    Some(url.clone())
}

/// Collects deduplicated cover URLs for matching releases of a track when SMTC does not report
/// `AlbumTitle` (e.g. NetEase Cloud Music). Enforces full lead-artist agreement and auto-match
/// gating, keeps candidates within the top score band, and returns either 1 unanimous URL or
/// multiple release URLs so the caller can visually disambiguate against the live SMTC thumbnail.
pub(crate) fn track_cover_candidates_without_album(
    results: &[SearchCandidate],
    source: &str,
    title: &str,
    artist: &str,
    duration_ms: u64,
) -> Vec<String> {
    use super::{artist::lead_agreement, gate::passes_auto_match_gate};
    if title.trim().is_empty() || artist.trim().is_empty() {
        return Vec::new();
    }
    let titles = [title.to_owned()];
    let pairs = [(artist.to_owned(), title.to_owned())];
    let mut matches: Vec<_> = results
        .iter()
        .filter(|item| {
            item.source == source
                && lead_agreement(artist, &item.artist, &item.artist_aliases) == Some(true)
                && passes_auto_match_gate(item, &titles, &pairs, "", duration_ms)
        })
        .collect();
    matches.sort_by(|a, b| b.score.total_cmp(&a.score));
    if select_recording(&matches).is_none() {
        return Vec::new();
    }
    let Some(best_score) = matches.first().map(|m| m.score) else {
        return Vec::new();
    };
    let mut urls: Vec<String> = Vec::new();
    for item in matches {
        if best_score - item.score > 5.0 {
            break;
        }
        let Some(url) = item.cover_url.as_deref().filter(|u| !u.is_empty()) else {
            continue;
        };
        if urls.iter().any(|u| u == url) {
            continue;
        }
        urls.push(url.to_owned());
        if urls.len() >= 6 {
            break;
        }
    }
    urls
}
