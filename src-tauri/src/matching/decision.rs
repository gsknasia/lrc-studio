use super::{
    artist::{extract_title_featured_artists, same_artist_with_aliases},
    normalize::{clean_title_for_search, normalize_album_key, normalize_key, strip_trailing_paren},
    versions_agree,
};
use crate::model::SearchCandidate;

/// Canonical identity for a catalog cover URL so NetEase CDN shards (`p1`/`p2`, `http`/`https`,
/// `?param=`) and QQ `mid` vs `pmid` (`002k2G8Z0j3wcO` vs `002k2G8Z0j3wcO_1`) compare equal.
pub(crate) fn canonical_cover_asset_key(raw: &str) -> String {
    if let Ok(url) = reqwest::Url::parse(raw) {
        if let Some(host) = url.host_str() {
            if host == "y.gtimg.cn" {
                if let Some(id) = url
                    .path()
                    .strip_prefix("/music/photo_new/T002")
                    .and_then(|s| s.strip_suffix(".jpg"))
                    .and_then(|s| s.split_once("M000"))
                    .map(|(_, id)| id)
                {
                    let base = id
                        .rsplit_once('_')
                        .filter(|(_, suf)| !suf.is_empty() && suf.bytes().all(|b| b.is_ascii_digit()))
                        .map(|(head, _)| head)
                        .unwrap_or(id);
                    return format!("qq:{}", base.to_ascii_lowercase());
                }
            } else if host
                .strip_suffix(".music.126.net")
                .and_then(|s| s.strip_prefix('p'))
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            {
                return format!("ncm:{}", url.path().to_ascii_lowercase());
            }
        }
    }
    raw.trim().to_ascii_lowercase()
}

fn candidate_title_pairs(cand: &SearchCandidate) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for t in std::iter::once(&cand.title).chain(&cand.title_aliases) {
        let core = clean_title_for_search(t);
        let full = normalize_key(&core);
        if full.is_empty() {
            continue;
        }
        let stripped = normalize_key(&strip_trailing_paren(&core));
        let pair = (full, stripped);
        if !pairs.contains(&pair) {
            pairs.push(pair);
        }
    }
    pairs
}

fn non_year_digit_runs(s: &str) -> Vec<String> {
    super::scoring::extract_digit_runs(s)
        .into_iter()
        .filter(|d| {
            !(d.len() == 4
                && d.parse::<u32>()
                    .is_ok_and(|y| (1900..=2099).contains(&y)))
        })
        .collect()
}

fn title_pairs_match((af, a_stripped): &(String, String), (bf, b_stripped): &(String, String)) -> bool {
    if af == bf {
        return true;
    }
    // Allow unifying a bare title with a bilingual QQ title carrying a trailing translation
    // parenthetical (e.g. `"JP"` vs `"JP (CN translation)"`), NEVER two distinct parenthetical
    // titles (e.g. `"Song (Part 1)"` vs `"Song (Part 2)"` or `"(Opening)"` vs `"(Ending)"`),
    // and never when non-year part/sequence numbers differ (e.g. `"Song"` vs `"Song (Part 2)"`).
    let a_bare = af == a_stripped;
    let b_bare = bf == b_stripped;
    if (a_bare && af == b_stripped) || (b_bare && a_stripped == bf) {
        return non_year_digit_runs(af) == non_year_digit_runs(bf);
    }
    false
}

/// A shared stripped title/alias cannot hide conflicting primary qualifiers.
pub(crate) fn primary_title_conflict(a: &str, b: &str) -> bool {
    let pair = |title: &str| {
        let core = clean_title_for_search(title);
        (normalize_key(&core), normalize_key(&strip_trailing_paren(&core)))
    };
    let ap = pair(a);
    let bp = pair(b);
    if ap.1.is_empty() || ap.1 != bp.1 || ap.0 == bp.0 { return false; }
    let allowed_translation = |s: &str, other: &str| {
        super::normalize::search_translation_base(&clean_title_for_search(s))
            .is_some_and(|base| normalize_key(&base) == normalize_key(&clean_title_for_search(other)))
    };
    if allowed_translation(a, b) || allowed_translation(b, a) { return false; }
    // Remaster compatibility is decided by the duration-aware version gate.
    let remaster = |s: &str| s.to_ascii_lowercase().contains("remaster");
    if (remaster(a) || remaster(b)) && (ap.0 == ap.1 || bp.0 == bp.1) {
        return !title_pairs_match(&ap, &bp);
    }
    true
}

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
    let a_pairs = candidate_title_pairs(a);
    let b_pairs = candidate_title_pairs(b);
    // A shared alias cannot undo an explicit conflict between primary titles.
    if let (Some(ap), Some(bp)) = (a_pairs.first(), b_pairs.first()) {
        if !ap.1.is_empty() && ap.1 == bp.1 && primary_title_conflict(&a.title, &b.title) {
            return false;
        }
    }
    let title_match = a_pairs
        .iter()
        .any(|ap| b_pairs.iter().any(|bp| title_pairs_match(ap, bp)));
    if !super::artist::explicit_guests_agree(&a.artist, &a.title, &b.artist, &b.title) {
        return false;
    }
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
        && ((a.duration_ms == 0 && b.duration_ms == 0)
            || (a.duration_ms > 0 && b.duration_ms > 0 && a.duration_ms.abs_diff(b.duration_ms) <= 3500))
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
    let first_key = canonical_cover_asset_key(first);
    urls.all(|url| canonical_cover_asset_key(url) == first_key)
        .then(|| first.to_owned())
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
    let url_key = canonical_cover_asset_key(url);
    let first = exact.next()?;
    if first
        .cover_url
        .as_deref()
        .map(canonical_cover_asset_key)
        .as_deref()
        != Some(url_key.as_str())
        || exact.any(|item| {
            item.cover_url
                .as_deref()
                .map(canonical_cover_asset_key)
                .as_deref()
                != Some(url_key.as_str())
        })
    {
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
        let key = canonical_cover_asset_key(url);
        if urls.iter().any(|u| canonical_cover_asset_key(u) == key) {
            continue;
        }
        urls.push(url.to_owned());
        if urls.len() >= 6 {
            break;
        }
    }
    urls
}
