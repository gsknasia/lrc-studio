use super::{artist::*, normalize::*};
use std::collections::HashMap;
pub(crate) fn extract_digit_runs(s: &str) -> Vec<String> {
    let mut runs = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            cur.push(c);
        } else if !cur.is_empty() {
            runs.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        runs.push(cur);
    }
    runs
}

pub(crate) fn digits_conflict(a: &str, b: &str) -> bool {
    extract_digit_runs(a) != extract_digit_runs(b)
}

fn ngram_dice_similarity(a: &[char], b: &[char], n: usize) -> f64 {
    if a.len() < n || b.len() < n {
        return 0.0;
    }
    let mut counts: HashMap<&[char], usize> = HashMap::new();
    let total_a = a.len() - n + 1;
    for win in a.windows(n) {
        *counts.entry(win).or_insert(0) += 1;
    }
    let mut overlap = 0usize;
    let total_b = b.len() - n + 1;
    for win in b.windows(n) {
        if let Some(cnt) = counts.get_mut(win) {
            if *cnt > 0 {
                *cnt -= 1;
                overlap += 1;
            }
        }
    }
    (2.0 * overlap as f64) / ((total_a + total_b) as f64)
}

fn ordered_title_similarity(a: &str, b: &str) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    // Use padded trigrams for pure-ASCII strings (guards against short-word anagrams & 1-letter
    // English substitutions like Heart/Earth, Night/Light, Rain/Pain) and anchored bigrams for
    // CJK/non-ASCII titles where each character carries a syllable/morpheme.
    let raw_sim = if a.is_ascii() && b.is_ascii() {
        let mut pa = vec!['\u{2}', '\u{2}'];
        pa.extend(a.chars());
        pa.push('\u{3}');
        pa.push('\u{3}');
        let mut pb = vec!['\u{2}', '\u{2}'];
        pb.extend(b.chars());
        pb.push('\u{3}');
        pb.push('\u{3}');
        ngram_dice_similarity(&pa, &pb, 3)
    } else {
        let mut pa = vec!['\u{2}'];
        pa.extend(a.chars());
        pa.push('\u{3}');
        let mut pb = vec!['\u{2}'];
        pb.extend(b.chars());
        pb.push('\u{3}');
        ngram_dice_similarity(&pa, &pb, 2)
    };
    if digits_conflict(a, b) {
        raw_sim.min(0.40)
    } else {
        raw_sim
    }
}

fn title_word_tokens(s: &str) -> Vec<String> {
    let folded: String = s
        .to_lowercase()
        .chars()
        .filter(|c| !matches!(c, '\'' | '’'))
        .map(|c| match c {
            '²' => '2',
            '³' => '3',
            _ => c,
        })
        .collect();
    folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

pub(crate) fn contains_at_word_boundary(haystack_raw: &str, needle_raw: &str) -> bool {
    let hw = title_word_tokens(haystack_raw);
    let nw = title_word_tokens(needle_raw);
    if nw.is_empty() || nw.len() > hw.len() {
        return false;
    }
    hw.windows(nw.len()).any(|win| win == nw.as_slice())
}

/// Check whether candidate title has genuine similarity to the expected title.
pub fn title_similarity(expected_title: &str, cand_title: &str) -> f64 {
    let et_clean_raw = clean_title_for_search(expected_title);
    let ct_clean_raw = clean_title_for_search(cand_title);
    let et_noparen_raw = search_translation_base(&et_clean_raw).unwrap_or_else(|| et_clean_raw.clone());
    let ct_noparen_raw = search_translation_base(&ct_clean_raw).unwrap_or_else(|| ct_clean_raw.clone());

    let et_raw = normalize_key(expected_title);
    let ct_raw = normalize_key(cand_title);
    let et_core = normalize_key(&et_clean_raw);
    let ct_core = normalize_key(&ct_clean_raw);
    let et_noparen = normalize_key(&et_noparen_raw);
    let ct_noparen = normalize_key(&ct_noparen_raw);

    let pairs = [
        (&et_raw, expected_title, &ct_raw, cand_title),
        (&et_core, et_clean_raw.as_str(), &ct_core, ct_clean_raw.as_str()),
        (
            &et_noparen,
            et_noparen_raw.as_str(),
            &ct_noparen,
            ct_noparen_raw.as_str(),
        ),
        (
            &et_noparen,
            et_noparen_raw.as_str(),
            &ct_core,
            ct_clean_raw.as_str(),
        ),
        (
            &et_core,
            et_clean_raw.as_str(),
            &ct_noparen,
            ct_noparen_raw.as_str(),
        ),
        (&et_core, et_clean_raw.as_str(), &ct_raw, cand_title),
        (&et_raw, expected_title, &ct_core, ct_clean_raw.as_str()),
    ];

    let mut best = 0.0f64;
    for (a, raw_a, b, raw_b) in pairs {
        if a.is_empty() || b.is_empty() {
            continue;
        }
        if a == b {
            return 1.0;
        }
        if (a.contains(b.as_str()) || b.contains(a.as_str()))
            && extract_digit_runs(a) == extract_digit_runs(b)
        {
            let len_a = a.chars().count();
            let len_b = b.chars().count();
            let min_l = len_a.min(len_b);
            let max_l = len_a.max(len_b);
            let ratio = (min_l as f64) / (max_l.max(1) as f64);
            let (shorter, shorter_raw, longer_raw) = if len_a <= len_b {
                (a.as_str(), raw_a, raw_b)
            } else {
                (b.as_str(), raw_b, raw_a)
            };
            let boundary_ok = if shorter.is_ascii() {
                contains_at_word_boundary(longer_raw, shorter_raw)
            } else {
                min_l >= 3
            };
            if min_l >= 3 && ratio >= 0.45 && boundary_ok {
                let separator = [" - ", " – ", " — ", " / ", " ~ ", " ～ ", " : "]
                    .iter().any(|sep| longer_raw.split(sep).any(|part| normalize_key(part) == *shorter));
                // A plain containment is usually a different title, not a subtitle.
                best = best.max(if separator { 0.75 + 0.2 * ratio } else { ordered_title_similarity(a, b).min(0.59) });
                continue;
            }
        }
        best = best.max(ordered_title_similarity(a, b));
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
    let eal = normalize_album_key(expected_album);
    let cal = normalize_album_key(cand_album);
    let et_core = normalize_key(&clean_title_for_search(expected_title));
    if eal.is_empty() || cal.is_empty() {
        return None;
    }
    if eal == cal {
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
            score += 20.0;
        }
        Some(false) => {
            score -= if artist_matched { 6.0 } else { 20.0 };
        }
        None => {}
    }

    // Use the same symmetric version rules as the final identity gate.
    if !super::versions_agree(expected_title, cand_title, expected_duration_ms, cand_duration_ms) {
        score -= 20.0;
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
