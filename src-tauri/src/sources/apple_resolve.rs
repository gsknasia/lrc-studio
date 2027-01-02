use crate::matching::{
    artist::{explicit_guests_agree, is_generic_artist_placeholder, lead_agreement},
    versions_agree,
};
use std::time::Duration;

use reqwest::Client;
use serde_json::Value;

use super::{clean_title_for_search, extract_artist_tokens, normalize_key, title_similarity};

/// Canonical original-region track metadata resolved via Apple's public iTunes Search/Lookup API.
/// Used when Apple Music (outside the track's origin region, e.g. US/CN storefront) emits an
/// English-translated or romaji-transliterated title/artist via Windows SMTC, while QQ Music &
/// NetEase Cloud Music index the song under its original CJK/Japanese title & artist.
#[derive(Debug, Clone)]
pub struct ResolvedCanonical {
    pub title: String,
    pub cjk_core_title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub storefront: String,
}

#[derive(Debug, Clone)]
struct ItunesTrack {
    track_id: u64,
    title: String,
    artist: String,
    album: String,
    duration_ms: u64,
}

pub fn has_non_ascii_script(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c as u32,
            0x3040..=0x30FF // Hiragana & Katakana
                | 0x3400..=0x9FFF // CJK Unified Ideographs
                | 0xAC00..=0xD7AF // Hangul
                | 0xF900..=0xFAFF
        )
    })
}

pub fn looks_latin_only(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return false;
    }
    let has_ascii_alpha = trimmed.chars().any(|c| c.is_ascii_alphabetic());
    has_ascii_alpha && !has_non_ascii_script(trimmed)
}

/// If an iTunes JP track title is bilingual like `"地球儀 - Spinning Globe"` or
/// `"紅蓮華 / Gurenge"`, extract the leading original CJK/Japanese part (`"地球儀"`).
pub fn extract_cjk_core(title: &str) -> String {
    let trimmed = title.trim();
    for sep in [" - ", " / ", " – ", " — "] {
        if let Some((left, right)) = trimmed.split_once(sep) {
            let versioned = format!("{} - {}", left.trim(), right.trim());
            if !versions_agree(left.trim(), &versioned, 0, 0) {
                return trimmed.to_owned();
            }
            let l = left.trim();
            let r = right.trim();
            if has_non_ascii_script(l) && !has_non_ascii_script(r) && l.chars().count() >= 1 {
                return l.to_string();
            }
            if has_non_ascii_script(r) && !has_non_ascii_script(l) && r.chars().count() >= 1 {
                return r.to_string();
            }
        }
    }
    trimmed.to_string()
}

pub fn is_apple_music_app(app_id: &str) -> bool {
    let l = app_id.to_ascii_lowercase();
    l.contains("applemusic") || l.contains("appleinc.applemusic") || l.contains("itunes")
}

fn parse_itunes_results(val: &Value) -> Vec<ItunesTrack> {
    val.get("results")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let track_id = item.get("trackId").and_then(|v| v.as_u64())?;
                    let title = item
                        .get("trackName")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let artist = item
                        .get("artistName")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let album = item
                        .get("collectionName")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let duration_ms = item
                        .get("trackTimeMillis")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    if title.is_empty() {
                        return None;
                    }
                    Some(ItunesTrack {
                        track_id,
                        title,
                        artist,
                        album,
                        duration_ms,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

async fn itunes_search(client: &Client, term: &str, country: &str) -> Vec<ItunesTrack> {
    let res = client
        .get("https://itunes.apple.com/search")
        .timeout(Duration::from_millis(2200))
        .query(&[
            ("term", term),
            ("entity", "song"),
            ("limit", "6"),
            ("country", country),
        ])
        .send()
        .await;
    let Ok(resp) = res else {
        return Vec::new();
    };
    let Ok(val) = super::response_json::<Value>(resp).await else {
        return Vec::new();
    };
    parse_itunes_results(&val)
}

async fn itunes_lookup(client: &Client, track_id: u64, country: &str) -> Option<ItunesTrack> {
    let id_str = track_id.to_string();
    let res = client
        .get("https://itunes.apple.com/lookup")
        .timeout(Duration::from_millis(2000))
        .query(&[("id", id_str.as_str()), ("country", country)])
        .send()
        .await;
    let Ok(resp) = res else {
        return None;
    };
    let Ok(val) = super::response_json::<Value>(resp).await else {
        return None;
    };
    parse_itunes_results(&val).into_iter().next()
}

fn catalog_match(title: &str, artist: &str, ms: u64, t: &ItunesTrack) -> bool {
    let sim = title_similarity(title, &t.title);
    let tight = ms > 0 && t.duration_ms > 0 && ms.abs_diff(t.duration_ms) <= 2000;
    versions_agree(title, &t.title, ms, t.duration_ms)
        && !crate::matching::decision::primary_title_conflict(title, &t.title)
        && explicit_guests_agree(artist, title, &[], &t.artist, &t.title, &[])
        && !is_unwanted_cover_or_alt(title, &t.title)
        && duration_compatible(ms, t.duration_ms)
        && match lead_agreement(artist, &t.artist, &[]) {
            Some(true) => sim >= 0.60,
            Some(false) => false,
            None => tight && sim >= 0.80,
        }
}

fn rank_track(title: &str, ms: u64, a: &ItunesTrack, b: &ItunesTrack) -> std::cmp::Ordering {
    let delta = |t: &ItunesTrack| {
        if ms > 0 && t.duration_ms > 0 {
            ms.abs_diff(t.duration_ms)
        } else {
            u64::MAX
        }
    };
    title_similarity(title, &b.title)
        .total_cmp(&title_similarity(title, &a.title))
        .then_with(|| delta(a).cmp(&delta(b)))
}

fn select_catalog_track<'a>(
    tracks: &'a [ItunesTrack],
    title: &str,
    artist: &str,
    album: &str,
    ms: u64,
    localized: bool,
) -> Option<&'a ItunesTrack> {
    let mut hits = tracks
        .iter()
        .filter(|t| {
            catalog_match(title, artist, ms, t)
                && (!localized || is_meaningful_resolution(title, artist, t))
        })
        .collect::<Vec<_>>();
    let exact_album = |t: &ItunesTrack| {
        crate::matching::scoring::album_match_status(album, &t.album, title) == Some(true)
    };
    hits.sort_by(|a, b| {
        exact_album(b)
            .cmp(&exact_album(a))
            .then_with(|| rank_track(title, ms, a, b))
    });
    let first = *hits.first()?;
    if hits.iter().skip(1).any(|other| {
        other.track_id != first.track_id
            && exact_album(other) == exact_album(first)
            && {
                let sim_delta = (title_similarity(title, &other.title)
                    - title_similarity(title, &first.title))
                .abs();
                let dur_delta = |t: &ItunesTrack| {
                    if ms > 0 && t.duration_ms > 0 {
                        ms.abs_diff(t.duration_ms)
                    } else {
                        u64::MAX
                    }
                };
                // Catalog durations can be rounded by a few hundred milliseconds;
                // do not choose a different recording on a nearly equal delta.
                sim_delta <= 0.01 && dur_delta(first).abs_diff(dur_delta(other)) <= 750
            }
            && (normalize_key(&other.title) != normalize_key(&first.title)
                || !crate::matching::artist::same_recording_artists(
                    &other.artist,
                    &other.title,
                    &[],
                    &first.artist,
                    &first.title,
                    &[],
                )
                || is_generic_artist_placeholder(artist))
    }) {
        return None;
    }
    Some(first)
}

fn duration_compatible(expected_ms: u64, cand_ms: u64) -> bool {
    if expected_ms == 0 || cand_ms == 0 {
        return true;
    }
    expected_ms.abs_diff(cand_ms) <= 3500
}

fn is_meaningful_resolution(input_title: &str, input_artist: &str, cand: &ItunesTrack) -> bool {
    let title_changed = normalize_key(&cand.title) != normalize_key(input_title)
        && has_non_ascii_script(&cand.title);
    let artist_changed = normalize_key(&cand.artist) != normalize_key(input_artist)
        && has_non_ascii_script(&cand.artist);
    title_changed || artist_changed
}

fn is_unwanted_cover_or_alt(input_title: &str, cand_title: &str) -> bool {
    static BAD_ALT_RE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"(?i)\b(?:karaoke|instrumental|piano\s+version|music\s+box|cover|lullaby|8-bit|remix|live|tribute)\b|オルゴール",
        )
        .unwrap()
    });
    let input_title = clean_title_for_search(input_title);
    let cand_title = clean_title_for_search(cand_title);
    for m in BAD_ALT_RE.find_iter(&cand_title) {
        let token = m.as_str().to_lowercase();
        let matched_in_input = BAD_ALT_RE
            .find_iter(&input_title)
            .any(|im| im.as_str().to_lowercase() == token);
        if !matched_in_input {
            return true;
        }
    }
    false
}

/// Resolve a potentially English-translated or romaji-transliterated Apple Music track
/// back to its original JP/CN/KR canonical title and artist via Apple's iTunes Search/Lookup API.
pub async fn resolve_original_metadata(
    client: &Client,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
) -> Option<ResolvedCanonical> {
    let clean_t = clean_title_for_search(title);
    let primary_artist = extract_artist_tokens(artist, title)
        .into_iter()
        .next()
        .unwrap_or_default();
    let term = if primary_artist.is_empty() {
        clean_t.clone()
    } else {
        format!("{} {}", clean_t, primary_artist)
    };
    if term.trim().is_empty() {
        return None;
    }

    // Step 1: Search US & JP iTunes catalogs concurrently (~400ms total)
    let (us_list, jp_list) = tokio::join!(
        itunes_search(client, &term, "us"),
        itunes_search(client, &term, "jp"),
    );

    // Step 2: Find best matching US trackId (matching input title + duration) and look up its exact
    // same trackId on JP and CN storefronts! This handles pure translations like `Show` -> `唱`,
    // `Idol` -> `アイドル`, `Gurenge` -> `紅蓮華`, `KICK BACK / Kenshi Yonezu` -> `米津玄師`.
    let matched_us_id = select_catalog_track(&us_list, title, artist, album, duration_ms, false)
        .map(|t| t.track_id);

    if let Some(tid) = matched_us_id {
        let (lk_jp, lk_cn) = tokio::join!(
            itunes_lookup(client, tid, "jp"),
            itunes_lookup(client, tid, "cn"),
        );

        for (sf, opt) in [("jp-lookup", lk_jp), ("cn-lookup", lk_cn)] {
            if let Some(t) = opt {
                if t.track_id == tid
                    && versions_agree(title, &t.title, duration_ms, t.duration_ms)
                    // The same ID validates localized title/artist names, but
                    // must not silently introduce or erase an explicit guest.
                    && explicit_guests_agree(artist, title, &[], &t.artist, &t.title, &[])
                    && duration_compatible(duration_ms, t.duration_ms)
                    && is_meaningful_resolution(title, artist, &t)
                {
                    let cjk_core = extract_cjk_core(&t.title);
                    return Some(ResolvedCanonical {
                        title: t.title,
                        cjk_core_title: cjk_core,
                        artist: t.artist,
                        album: t.album,
                        duration_ms: t.duration_ms,
                        storefront: sf.to_string(),
                    });
                }
            }
        }
    }

    // Step 3: Fallback to direct JP catalog search results when Sony/regional labels assign
    // different trackIds across US & JP (e.g. `Spinning Globe` -> `地球儀 - Spinning Globe` / `米津玄師`).
    // Require strict duration match when duration_ms is known so we never pick an unrelated song!
    let best_jp = select_catalog_track(&jp_list, title, artist, album, duration_ms, true).cloned();

    if let Some(t) = best_jp {
        let cjk_core = extract_cjk_core(&t.title);
        return Some(ResolvedCanonical {
            title: t.title,
            cjk_core_title: cjk_core,
            artist: t.artist,
            album: t.album,
            duration_ms: t.duration_ms,
            storefront: "jp-search".to_string(),
        });
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_cjk_core_and_latin_detection() {
        assert!(looks_latin_only("Spinning Globe"));
        assert!(looks_latin_only("Kenshi Yonezu"));
        assert!(!looks_latin_only("地球儀 - Spinning Globe"));
        assert!(!looks_latin_only("夜に駆ける"));
        assert_eq!(extract_cjk_core("地球儀 - Spinning Globe"), "地球儀");
        assert_eq!(extract_cjk_core("Gurenge / 紅蓮華"), "紅蓮華");
        assert_eq!(extract_cjk_core("アイドル"), "アイドル");
        assert_eq!(
            extract_cjk_core("夜に駆ける - Instrumental"),
            "夜に駆ける - Instrumental"
        );
        assert!(!is_unwanted_cover_or_alt("A", "Alive"));
        assert!(!is_unwanted_cover_or_alt("A", "Discover"));
        assert!(is_unwanted_cover_or_alt("A", "A (Live)"));
    }
}

#[test]
fn jp_fallback_does_not_accept_shared_title_or_artist_alone() {
    let mut t = ItunesTrack {
        track_id: 1,
        title: "Blush".into(),
        artist: "Maika".into(),
        album: String::new(),
        duration_ms: 180000,
    };
    assert!(!catalog_match("Blush", "AIKA", 180000, &t));
    t.artist = "AIKA".into();
    assert!(catalog_match("Blush", "AIKA", 180000, &t));
    assert!(!catalog_match("Different", "AIKA", 180000, &t));
}

#[test]
fn round2_h9_l1_catalog_guests_and_duration_ties() {
    let solo = ItunesTrack {
        track_id: 1,
        title: "Echo".into(),
        artist: "Alice".into(),
        album: "Compilation".into(),
        duration_ms: 180_200,
    };
    assert!(!catalog_match("Echo (feat. Bob)", "Alice", 180_000, &solo));
    let collab = ItunesTrack {
        artist: "Alice / Bob".into(),
        track_id: 2,
        ..solo.clone()
    };
    assert!(catalog_match("Echo (feat. Bob)", "Alice", 180_000, &collab));
    let other = ItunesTrack {
        artist: "Delta".into(),
        duration_ms: 180_500,
        track_id: 3,
        ..solo.clone()
    };
    for name in ["", "Various Artists", "群星"] {
        assert!(select_catalog_track(
            &[solo.clone(), other.clone()],
            "Echo",
            name,
            "",
            180_000,
            false
        )
        .is_none());
    }
    assert_eq!(
        select_catalog_track(
            &[solo.clone(), other.clone()],
            "Echo",
            "Alice",
            "",
            180_000,
            false
        )
        .unwrap()
        .track_id,
        1
    );
    let different_album = ItunesTrack {
        album: "Other".into(),
        ..other
    };
    assert_eq!(
        select_catalog_track(
            &[solo, different_album],
            "Echo",
            "Various Artists",
            "Compilation",
            180_000,
            false
        )
        .unwrap()
        .track_id,
        1
    );
}
