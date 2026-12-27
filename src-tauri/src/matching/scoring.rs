use super::{artist::*, normalize::*};
use std::collections::HashMap;
fn char_dice_similarity(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let mut counts_a: HashMap<char, usize> = HashMap::new();
    let mut len_a = 0usize;
    for c in a.chars() {
        *counts_a.entry(c).or_insert(0) += 1;
        len_a += 1;
    }
    let mut overlap = 0usize;
    let mut len_b = 0usize;
    for c in b.chars() {
        len_b += 1;
        if let Some(cnt) = counts_a.get_mut(&c) {
            if *cnt > 0 {
                *cnt -= 1;
                overlap += 1;
            }
        }
    }
    (2.0 * overlap as f64) / ((len_a + len_b) as f64)
}

/// Check whether candidate title has genuine similarity to the expected title.
pub fn title_similarity(expected_title: &str, cand_title: &str) -> f64 {
    let et_raw = normalize_key(expected_title);
    let ct_raw = normalize_key(cand_title);
    let et_core = normalize_key(&clean_title_for_search(expected_title));
    let ct_core = normalize_key(&clean_title_for_search(cand_title));
    let et_noparen = normalize_key(&strip_trailing_paren(&clean_title_for_search(
        expected_title,
    )));
    let ct_noparen = normalize_key(&strip_trailing_paren(&clean_title_for_search(cand_title)));

    let pairs = [
        (&et_raw, &ct_raw),
        (&et_core, &ct_core),
        (&et_noparen, &ct_noparen),
        (&et_noparen, &ct_core),
        (&et_core, &ct_noparen),
        (&et_core, &ct_raw),
        (&et_raw, &ct_core),
    ];

    let mut best = 0.0f64;
    for (a, b) in pairs {
        if a.is_empty() || b.is_empty() {
            continue;
        }
        if a == b {
            return 1.0;
        }
        if a.contains(b.as_str()) || b.contains(a.as_str()) {
            let min_l = a.chars().count().min(b.chars().count()) as f64;
            let max_l = a.chars().count().max(b.chars().count()) as f64;
            let ratio = min_l / max_l.max(1.0);
            if ratio >= 0.45 {
                best = best.max(0.75 + 0.2 * ratio);
                continue;
            }
        }
        best = best.max(char_dice_similarity(a, b));
    }
    best
}

/// Score a candidate song while also checking optional localized/translated title & artist aliases.
#[allow(clippy::too_many_arguments)]
pub fn score_candidate_with_aliases(
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
    cand_title: &str,
    cand_title_aliases: &[String],
    cand_artist: &str,
    cand_artist_aliases: &[String],
    cand_album: &str,
    cand_duration_ms: u64,
    verbatim_capable: bool,
) -> f64 {
    let combined_artist = if cand_artist_aliases.is_empty() {
        cand_artist.to_string()
    } else {
        format!("{} / {}", cand_artist, cand_artist_aliases.join(" / "))
    };
    let mut best = score_candidate(
        expected_title,
        expected_artist,
        expected_album,
        expected_duration_ms,
        cand_title,
        &combined_artist,
        cand_album,
        cand_duration_ms,
        verbatim_capable,
    );
    for alias in cand_title_aliases {
        if alias.trim().is_empty() {
            continue;
        }
        let s = score_candidate(
            expected_title,
            expected_artist,
            expected_album,
            expected_duration_ms,
            alias,
            &combined_artist,
            cand_album,
            cand_duration_ms,
            verbatim_capable,
        );
        if s > best {
            best = s;
        }
    }
    best
}

/// Check whether two album names refer to the same release.
/// Returns `Some(true)` on match, `Some(false)` on clear mismatch, or `None` if either is empty
/// or equals the track title (single release ambiguity).
pub fn album_match_status(
    expected_album: &str,
    cand_album: &str,
    expected_title: &str,
) -> Option<bool> {
    let eal = normalize_key(&clean_title_for_search(expected_album));
    let cal = normalize_key(&clean_title_for_search(cand_album));
    let et_core = normalize_key(&clean_title_for_search(expected_title));
    if eal.is_empty() || cal.is_empty() {
        return None;
    }
    if eal == cal {
        return Some(true);
    }
    if (eal.chars().count() >= 3 && cal.contains(&eal))
        || (cal.chars().count() >= 3 && eal.contains(&cal))
    {
        return Some(true);
    }
    if eal == et_core || cal == et_core {
        return None;
    }
    Some(false)
}

pub fn score_candidate(
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
    cand_title: &str,
    cand_artist: &str,
    cand_album: &str,
    cand_duration_ms: u64,
    verbatim_capable: bool,
) -> f64 {
    let mut score = 0.0;

    // 1. Title similarity
    let t_sim = title_similarity(expected_title, cand_title);
    if t_sim >= 0.99 {
        score += 55.0;
    } else if t_sim >= 0.75 {
        score += 40.0 + (t_sim - 0.75) * 40.0;
    } else if t_sim >= 0.50 {
        score += 22.0 * t_sim;
    } else {
        score -= 35.0;
    }

    // 2. Artist token overlap (HIGHEST priority after title)
    let mut artist_matched = false;
    if let Some(coverage) = artist_match_ratio(
        expected_artist,
        expected_title,
        cand_artist,
        cand_title,
        &[],
    ) {
        if coverage >= 0.999 {
            score += 42.0;
            artist_matched = true;
        } else if coverage > 0.0 {
            score += (26.0 + 14.0 * coverage).min(40.0);
            artist_matched = true;
        } else {
            score -= 55.0;
        }
    }

    // 3. Album verification (secondary disambiguator AFTER artist)
    match album_match_status(expected_album, cand_album, expected_title) {
        Some(true) => {
            let eal = normalize_key(&clean_title_for_search(expected_album));
            let cal = normalize_key(&clean_title_for_search(cand_album));
            score += if eal == cal { 20.0 } else { 12.0 };
        }
        Some(false) => {
            score -= if artist_matched { 6.0 } else { 20.0 };
        }
        None => {}
    }

    // 4. Penalize unwanted remix/live/instrumental/ver mismatches if not in expected title
    let lower_cand = cand_title.to_lowercase();
    let lower_exp = expected_title.to_lowercase();
    for tag in [
        "live",
        "伴奏",
        "instrumental",
        "off vocal",
        "karaoke",
        "dj",
        "remix",
        "ver.",
    ] {
        if lower_cand.contains(tag) && !lower_exp.contains(tag) {
            score -= 20.0;
        }
    }

    // 5. Duration proximity
    if expected_duration_ms > 0 && cand_duration_ms > 0 {
        let diff = expected_duration_ms.abs_diff(cand_duration_ms);
        if diff <= 1500 {
            score += 22.0;
        } else if diff <= 3500 {
            score += 12.0;
        } else if diff <= 8000 {
            score += 2.0;
        } else {
            score -= 24.0;
        }
    }

    if verbatim_capable {
        score += 4.0;
    }
    score
}
