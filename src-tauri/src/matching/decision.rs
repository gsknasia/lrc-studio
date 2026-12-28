use super::{
    artist::same_artist,
    normalize::{clean_title_for_search, normalize_key},
    versions_agree,
};
use crate::model::SearchCandidate;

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
    let artist_match = same_artist(&a.artist, &b.artist)
        || a.artist_aliases
            .iter()
            .any(|alias| same_artist(alias, &b.artist))
        || b.artist_aliases
            .iter()
            .any(|alias| same_artist(alias, &a.artist));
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
        if same_recording(best, other) {
            group.push(other)
        } else if best.score - other.score <= 5. {
            return None;
        }
    }
    Some(group)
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
    use super::{artist::lead_agreement, gate::passes_auto_match_gate};
    if album.trim().is_empty() || title.trim().is_empty() || artist.trim().is_empty() {
        return None;
    }
    let titles = [title.to_owned()];
    let pairs = [(artist.to_owned(), title.to_owned())];
    let mut matches: Vec<_> = results.iter().filter(|item| {
        item.source == source
            && item.album.trim().to_lowercase() == album.trim().to_lowercase()
            && lead_agreement(artist, &item.artist, &item.artist_aliases) == Some(true)
            && passes_auto_match_gate(item, &titles, &pairs, album, duration_ms)
    }).collect();
    matches.sort_by(|a, b| b.score.total_cmp(&a.score));
    let group = select_recording(&matches)?;
    let mut urls = group.iter().filter_map(|item| item.cover_url.as_deref())
        .filter(|url| !url.is_empty());
    let first = urls.next()?;
    urls.all(|url| url == first).then(|| first.to_owned())
}
