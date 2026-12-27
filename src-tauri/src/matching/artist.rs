use super::normalize::normalize_key;
use regex::Regex;
use std::collections::HashSet;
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
    static PAREN_RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"[\(\[（【][^)\]）】]*[\)\]）】]").unwrap());
    static FEAT_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?i)(?:feat\.?|ft\.?|featuring|prod\.?)\s*([^)\]）】]+)").unwrap()
    });

    let mut raw_parts: Vec<String> = Vec::new();
    for part in artist.split(['/', '、', '&', ',', ';', '×']) {
        let stripped = PAREN_RE.replace_all(part, "");
        let t = stripped.trim();
        if !t.is_empty() && !is_generic_artist_placeholder(t) {
            raw_parts.push(t.to_string());
        }
        for cap in PAREN_RE.find_iter(part) {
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

    for cap in FEAT_RE.captures_iter(title) {
        let inner = cap[1].trim();
        for sub in inner.split(['/', '、', '&', ',']) {
            let cleaned = PAREN_RE.replace_all(sub, "");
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

/// Guest credits in the title or after "feat." are not evidence of a matching lead.
fn leads(artist: &str) -> Vec<String> {
    static GUEST: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"(?i)\b(?:feat(?:uring)?|ft|prod)\.?\s+").unwrap());
    let primary = GUEST.split(artist).next().unwrap_or("");
    extract_artist_tokens(primary.trim_end_matches([' ', '(', '（']), "")
}

pub(crate) fn lead_agreement(expected: &str, actual: &str, aliases: &[String]) -> Option<bool> {
    let expected = leads(expected);
    if expected.is_empty() {
        return None;
    }
    let actual = leads(actual);
    // Aliases are not extra artists. Never infer a match from a title credit.
    let primary = expected.first()?;
    let primary_hit = actual.iter().any(|b| artist_token_matches(primary, b))
        || aliases
            .iter()
            .flat_map(|alias| leads(alias))
            .any(|b| artist_token_matches(primary, &b));
    // A shared secondary credit alone cannot identify a collaboration.
    Some(
        primary_hit
            && (expected.len() == 1
                || actual.len() <= 1
                || expected.iter().any(|a| artist_token_matches(a, &actual[0]))
                || aliases
                    .iter()
                    .any(|alias| artist_token_matches(primary, alias))),
    )
}

pub(crate) fn same_artist(a: &str, b: &str) -> bool {
    let left = leads(a);
    let right = leads(b);
    !left.is_empty()
        && left.len() == right.len()
        && left.iter().all(|a| {
            right.iter().any(|b| {
                normalize_key(a) == normalize_key(b)
                    || (a.is_ascii()
                        && b.is_ascii()
                        && ascii_words(a).len() == ascii_words(b).len()
                        && artist_token_matches(a, b))
            })
        })
}
