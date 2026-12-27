use std::collections::{HashMap, HashSet};

use regex::Regex;

/// Strip noisy parenthetical credits like `(feat. ...)`, `(ft. ...)`, `(Prod. ...)`, `(CV: ...)`
/// while preserving meaningful title parts such as `md (ay) ²`.
pub fn clean_title_for_search(title: &str) -> String {
    let credit_re = Regex::new(
        r"(?i)\s*[\(\[（【]\s*(?:feat\.?|ft\.?|featuring|prod\.?|produced\s+by|cv\s*[:：]|with\s+)[^)\]）】]*[\)\]）】]",
    )
    .unwrap();
    let mut s = title.trim().to_string();
    for _ in 0..3 {
        let next = credit_re.replace_all(&s, "").to_string();
        if next == s {
            break;
        }
        s = next;
    }
    while s.ends_with(')') && s.matches(')').count() > s.matches('(').count() {
        s.pop();
    }
    s.trim().to_string()
}

/// Strip trailing parenthetical translations that QQ Music appends to Japanese/foreign tracks,
/// e.g. `ノンブレス・オブリージュ (无呼吸义务Non-breath oblige)` -> `ノンブレス・オブリージュ`.
pub fn strip_trailing_paren(title: &str) -> String {
    let re = Regex::new(r"\s*[\(（][^()（）]{3,}[\)）]\s*$").unwrap();
    let stripped = re.replace(title.trim(), "").trim().to_string();
    if stripped.chars().count() >= 2 {
        stripped
    } else {
        title.trim().to_string()
    }
}

/// Further sanitize tricky symbols (`*`, `²`, `³`, `_`, etc.) into search-engine friendly text.
pub fn simplify_symbols(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        match c {
            '²' => out.push('2'),
            '³' => out.push('3'),
            '*' | '＊' | '_' | '/' | '\\' | '|' | '~' | '～' | '・' | '·' => out.push(' '),
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Check whether an artist token is a generic compilation placeholder (e.g. `Various Artists`,
/// `群星`, `V.A.`, `Unknown Artist`) that should NEVER be used as a primary search artist
/// or penalize real singer matching.
pub fn is_generic_artist_placeholder(token: &str) -> bool {
    let lower = token.trim().to_lowercase();
    if lower.is_empty() {
        return true;
    }
    let compact: String = lower
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '.' | '-' | '_'))
        .collect();
    matches!(
        compact.as_str(),
        "variousartists"
            | "variousartist"
            | "various"
            | "va"
            | "unknown"
            | "unknownartist"
            | "群星"
            | "华语群星"
            | "欧美群星"
            | "日本群星"
            | "日韩群星"
            | "韩国群星"
            | "纯音乐群星"
            | "网络群星"
            | "动漫群星"
            | "影视群星"
            | "合辑"
            | "未知歌手"
            | "未知艺术家"
            | "佚名"
    )
}

/// Extract clean individual artist tokens from a multi-artist SMTC string and optional `(feat. ...)` in title,
/// automatically excluding generic compilation placeholders (`Various Artists`, `群星`, `V.A.`, etc.).
pub fn extract_artist_tokens(artist: &str, title: &str) -> Vec<String> {
    let paren_re = Regex::new(r"[\(\[（【][^)\]）】]*[\)\]）】]").unwrap();
    let feat_re = Regex::new(r"(?i)(?:feat\.?|ft\.?|featuring|prod\.?)\s*([^)\]）】]+)").unwrap();

    let mut raw_parts: Vec<String> = Vec::new();
    for part in artist.split(['/', '、', '&', ',', ';', '×']) {
        let stripped = paren_re.replace_all(part, "");
        let t = stripped.trim();
        if !t.is_empty() && !is_generic_artist_placeholder(t) {
            raw_parts.push(t.to_string());
        }
        for cap in paren_re.find_iter(part) {
            let inner = cap
                .as_str()
                .trim_matches(|c| matches!(c, '(' | ')' | '[' | ']' | '（' | '）' | '【' | '】'))
                .trim();
            if !inner.is_empty()
                && !inner.to_ascii_lowercase().starts_with("cv")
                && !is_generic_artist_placeholder(inner)
            {
                raw_parts.push(inner.to_string());
            }
        }
    }

    for cap in feat_re.captures_iter(title) {
        let inner = cap[1].trim();
        for sub in inner.split(['/', '、', '&', ',']) {
            let cleaned = paren_re.replace_all(sub, "");
            let t = cleaned.trim();
            if !t.is_empty() && !is_generic_artist_placeholder(t) {
                raw_parts.push(t.to_string());
            }
        }
    }

    let mut seen = HashSet::new();
    raw_parts
        .into_iter()
        .filter(|s| seen.insert(normalize_key(s)))
        .collect()
}

/// Normalize text for fuzzy title/artist/album comparison.
pub fn normalize_key(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            '²' => '2',
            '³' => '3',
            _ => c,
        })
        .filter(|c| {
            !c.is_whitespace()
                && !matches!(
                    c,
                    '-' | '_'
                        | '*'
                        | '＊'
                        | '('
                        | ')'
                        | '（'
                        | '）'
                        | '['
                        | ']'
                        | '【'
                        | '】'
                        | '\''
                        | '"'
                        | '’'
                        | '·'
                        | '・'
                        | '/'
                        | '\\'
                        | '&'
                        | '!'
                        | '?'
                        | '！'
                        | '？'
                        | '.'
                        | ','
                        | '、'
                        | ':'
                        | '：'
                )
        })
        .collect()
}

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
    let et_noparen = normalize_key(&strip_trailing_paren(&clean_title_for_search(expected_title)));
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

fn ascii_words(s: &str) -> Vec<String> {
    s.to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

fn is_word_subsequence(shorter: &[String], longer: &[String]) -> bool {
    if shorter.is_empty() || shorter.len() > longer.len() {
        return false;
    }
    longer.windows(shorter.len()).any(|win| win == shorter)
}

/// Strictly compare two individual artist tokens.
/// Prevents false ASCII substring hits such as `"AIKA"` matching `"Maika"`, `"Eve"` matching
/// `"Steve"`, or `"Ado"` matching `"Shadow"`, while still supporting punctuation differences,
/// reversed multi-word names (`"Kenshi Yonezu"` <-> `"Yonezu Kenshi"`), and CJK/word-bounded names.
pub fn artist_token_matches(expected: &str, cand: &str) -> bool {
    let ek = normalize_key(expected);
    let ck = normalize_key(cand);
    if ek.is_empty() || ck.is_empty() {
        return false;
    }
    if ek == ck {
        return true;
    }

    let both_ascii = ek.is_ascii() && ck.is_ascii();
    if both_ascii {
        let ew = ascii_words(expected);
        let cw = ascii_words(cand);
        if ew.is_empty() || cw.is_empty() {
            return false;
        }
        // Reversed name order (e.g. "Kenshi Yonezu" <-> "Yonezu Kenshi")
        if ew.len() >= 2 && ew.len() == cw.len() {
            let mut se = ew.clone();
            let mut sc = cw.clone();
            se.sort();
            sc.sort();
            if se == sc {
                return true;
            }
        }
        // Whole-word subsequence only (never mid-word like "aika" inside "maika")
        let (shorter, longer) = if ew.len() <= cw.len() {
            (&ew, &cw)
        } else {
            (&cw, &ew)
        };
        let min_chars = ek.len().min(ck.len());
        let max_chars = ek.len().max(ck.len());
        return min_chars >= 4
            && (min_chars as f64) / (max_chars as f64) >= 0.55
            && is_word_subsequence(shorter, longer);
    }

    // At least one side contains CJK/Kana/Hangul: allow containment only when the shorter side
    // is >= 2 chars and covers at least half the longer side.
    let min_chars = ek.chars().count().min(ck.chars().count());
    let max_chars = ek.chars().count().max(ck.chars().count());
    min_chars >= 2
        && (min_chars as f64) / (max_chars as f64) >= 0.50
        && (ck.contains(&ek) || ek.contains(&ck))
}

/// Compute artist match coverage in `[0.0, 1.0]`.
/// Returns `None` ONLY when the expected artist is empty or a generic placeholder
/// (`Various Artists`, `群星`, etc.). Returns `Some(0.0)` when an artist was expected
/// but no candidate artist token matched.
pub fn artist_match_ratio(
    expected_artist: &str,
    expected_title: &str,
    cand_artist: &str,
    cand_title: &str,
    cand_artist_aliases: &[String],
) -> Option<f64> {
    let exp_tokens = extract_artist_tokens(expected_artist, expected_title);
    if exp_tokens.is_empty() {
        return None;
    }

    let combined_cand = if cand_artist_aliases.is_empty() {
        cand_artist.to_string()
    } else {
        format!("{} / {}", cand_artist, cand_artist_aliases.join(" / "))
    };
    let cand_tokens = extract_artist_tokens(&combined_cand, cand_title);
    if cand_tokens.is_empty() {
        return Some(0.0);
    }

    let ea_full = normalize_key(expected_artist);
    let ca_full = normalize_key(cand_artist);
    if !ea_full.is_empty() && ea_full == ca_full {
        return Some(1.0);
    }

    let hits = exp_tokens
        .iter()
        .filter(|et| cand_tokens.iter().any(|ct| artist_token_matches(et, ct)))
        .count();

    Some((hits as f64) / (exp_tokens.len().max(1) as f64))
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
    if let Some(coverage) =
        artist_match_ratio(expected_artist, expected_title, cand_artist, cand_title, &[])
    {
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
