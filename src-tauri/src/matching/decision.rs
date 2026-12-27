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
