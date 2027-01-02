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

fn guest_marker_re() -> &'static Regex {
    static GUEST: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"(?i)(?:feat(?:uring)?|ft|prod)\.?\s+").unwrap());
    &GUEST
}

fn find_guest_split(s: &str) -> Option<(usize, usize)> {
    for m in guest_marker_re().find_iter(s) {
        if m.start() == 0 {
            continue;
        }
        let head = &s[..m.start()];
        let prev = head.chars().next_back();
        let has_head = !head
            .trim_matches(|c: char| c.is_whitespace() || matches!(c, '(' | '[' | '（' | '【'))
            .is_empty();
        if has_head && prev.is_none_or(|c| !c.is_ascii_alphanumeric()) {
            return Some((m.start(), m.end()));
        }
    }
    None
}

fn strip_guest_suffix(artist: &str) -> &str {
    match find_guest_split(artist) {
        Some((start, _)) => &artist[..start],
        None => artist,
    }
}

fn split_artist_with_guests(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = s.trim();
    while let Some((start, end)) = find_guest_split(rest) {
        let head = rest[..start].trim();
        if !head.is_empty() {
            out.push(head);
        }
        rest = rest[end..].trim();
    }
    if !rest.is_empty() {
        out.push(rest);
    }
    out
}

fn split_outside_parens(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    for (idx, ch) in s.char_indices() {
        match ch {
            '(' | '[' | '（' | '【' => depth += 1,
            ')' | ']' | '）' | '】' => depth = depth.saturating_sub(1),
            '/' | '、' | '&' | ',' | ';' | '×' if depth == 0 => {
                parts.push(&s[start..idx]);
                start = idx + ch.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts
}

/// Extract clean individual artist tokens from a multi-artist SMTC string and optional `(feat. ...)` in title,
/// automatically excluding generic compilation placeholders (`Various Artists`, `群星`, `V.A.`, etc.).
pub fn extract_artist_tokens(artist: &str, title: &str) -> Vec<String> {
    static PAREN_RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"[\(\[（【][^)\]）】]*[\)\]）】]").unwrap());
    static FEAT_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?i)(?:feat\.?|ft\.?|featuring|prod\.?)\s+([^)\]）】]+)").unwrap()
    });

    static LEADING_GUEST_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?i)^(?:feat(?:uring)?|ft|prod)\.?\s+").unwrap()
    });

    let mut raw_parts: Vec<String> = Vec::new();
    for part in split_outside_parens(artist) {
        let stripped = PAREN_RE.replace_all(part, "");
        for seg in split_artist_with_guests(&stripped) {
            let t = seg.trim();
            if !t.is_empty() && !is_generic_artist_placeholder(t) {
                raw_parts.push(t.to_string());
            }
        }
        for cap in PAREN_RE.find_iter(part) {
            let inner = cap
                .as_str()
                .trim_matches(|c| matches!(c, '(' | ')' | '[' | ']' | '（' | '）' | '【' | '】'))
                .trim();
            if inner.is_empty() || inner.to_ascii_lowercase().starts_with("cv") {
                continue;
            }
            if let Some(m) = LEADING_GUEST_RE.find(inner) {
                let guest_tail = inner[m.end()..].trim();
                for sub in guest_tail.split(['/', '、', '&', ',', ';', '×']) {
                    for seg in split_artist_with_guests(sub) {
                        let t = seg.trim();
                        if !t.is_empty() && !is_generic_artist_placeholder(t) {
                            raw_parts.push(t.to_string());
                        }
                    }
                }
            } else if !is_generic_artist_placeholder(inner) {
                for alias in inner.split(['/', '、', ';']) {
                    for seg in split_artist_with_guests(alias) {
                        let alias = seg.trim();
                        if !alias.is_empty() && !is_generic_artist_placeholder(alias) {
                            raw_parts.push(alias.to_string());
                        }
                    }
                }
            }
        }
    }

    for cap in FEAT_RE.captures_iter(title) {
        let full = cap.get(0).unwrap();
        let prefix = title[..full.start()].trim_end();
        let prev = title[..full.start()].chars().next_back();
        if prev.is_some_and(|c| c.is_ascii_alphanumeric()) {
            continue;
        }
        let marker = full.as_str().split_whitespace().next().unwrap_or_default();
        if matches!(marker.to_ascii_lowercase().as_str(), "ft" | "prod")
            && !prefix.ends_with(['(', '（', '[', '【']) {
            continue;
        }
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

fn is_artist_modifier_word(w: &str) -> bool {
    matches!(
        w,
        "the"
            | "dj"
            | "mc"
            | "mr"
            | "ms"
            | "dr"
            | "official"
            | "music"
            | "band"
            | "project"
            | "records"
            | "sound"
    )
}

fn word_subsequence_start(shorter: &[String], longer: &[String]) -> Option<usize> {
    if shorter.is_empty() || shorter.len() > longer.len() {
        return None;
    }
    longer.windows(shorter.len()).position(|win| win == shorter)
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
        // Whole-word subsequence only (never mid-word like "aika" inside "maika").
        // For single-word names (e.g. "Queen" vs "Queen Bee", "Drake" vs "Nick Drake"),
        // only allow matching when every extra word is a generic artist modifier ("the", "dj", etc.).
        let (shorter, longer) = if ew.len() <= cw.len() {
            (&ew, &cw)
        } else {
            (&cw, &ew)
        };
        let min_chars = ek.len().min(ck.len());
        let max_chars = ek.len().max(ck.len());
        if min_chars < 4 || (min_chars as f64) / (max_chars as f64) < 0.55 {
            return false;
        }
        let Some(pos) = word_subsequence_start(shorter, longer) else {
            return false;
        };
        if shorter.len() == 1 && is_artist_modifier_word(&shorter[0]) {
            return false;
        }
        return longer[..pos].iter()
            .chain(&longer[pos + shorter.len()..])
            .all(|w| is_artist_modifier_word(w));
    }

    // Non-ASCII aliases must match an entire normalized token.
    false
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
    split_outside_parens(artist).into_iter().flat_map(|part| {
        extract_artist_tokens(strip_guest_suffix(part).trim_end_matches([' ', '(', '（', '[', '【']), "")
    }).collect()
}

/// Split lead artists into collaborator groups where parenthesized aliases belong
/// to the same collaborator, deduplicating repeated collaborator groups.
fn lead_groups(artist: &str) -> Vec<Vec<String>> {
    let mut groups: Vec<Vec<String>> = Vec::new();
    for part in split_outside_parens(artist) {
        let tokens = extract_artist_tokens(strip_guest_suffix(part).trim_end_matches([' ', '(', '（', '[', '【']), "");
        if tokens.is_empty() {
            continue;
        }
        let dup = groups.iter().any(|existing| {
            existing.len() == tokens.len()
                && existing
                    .iter()
                    .all(|x| tokens.iter().any(|y| normalize_key(x) == normalize_key(y)))
        });
        if !dup {
            groups.push(tokens);
        }
    }
    groups
}

fn exact_group_matches(a: &[String], b: &[String]) -> bool {
    a.iter().any(|x| {
        b.iter().any(|y| {
            normalize_key(x) == normalize_key(y)
                || (x.is_ascii()
                    && y.is_ascii()
                    && artist_token_matches(x, y))
        })
    })
}

fn bijective_groups_match(left: &[Vec<String>], right: &[Vec<String>]) -> bool {
    if left.is_empty() || left.len() != right.len() {
        return false;
    }
    let n = left.len();
    // Quick bidirectional necessity check
    if !left
        .iter()
        .all(|a| right.iter().any(|b| exact_group_matches(a, b)))
        || !right
            .iter()
            .all(|b| left.iter().any(|a| exact_group_matches(a, b)))
    {
        return false;
    }
    if n <= 1 {
        return true;
    }
    // Exact 1-to-1 bipartite matching (small collaborator count; cap recursion cleanly)
    if n > 8 {
        return true;
    }
    fn assign(
        idx: usize,
        left: &[Vec<String>],
        right: &[Vec<String>],
        used: &mut [bool],
    ) -> bool {
        if idx == left.len() {
            return true;
        }
        for j in 0..right.len() {
            if !used[j] && exact_group_matches(&left[idx], &right[j]) {
                used[j] = true;
                if assign(idx + 1, left, right, used) {
                    return true;
                }
                used[j] = false;
            }
        }
        false
    }
    let mut used = vec![false; n];
    assign(0, left, right, &mut used)
}

pub(crate) fn lead_agreement(expected: &str, actual: &str, aliases: &[String]) -> Option<bool> {
    let exp_groups = lead_groups(expected);
    if exp_groups.is_empty() {
        return None;
    }
    let act_groups = lead_groups(actual);
    let alias_tokens: Vec<String> = aliases
        .iter()
        .flat_map(|alias| leads(alias))
        .collect();
    // Aliases are not extra artists. Never infer a match from a title credit.
    let primary_group = exp_groups.first()?;
    let primary_hit = act_groups
        .iter()
        .any(|g| g.iter().any(|b| primary_group.iter().any(|p| artist_token_matches(p, b))))
        || alias_tokens
            .iter()
            .any(|b| primary_group.iter().any(|p| artist_token_matches(p, b)));
    // A shared secondary credit alone cannot identify a collaboration.
    Some(
        primary_hit
            && (exp_groups.len() == 1
                || act_groups.len() <= 1
                || exp_groups.iter().any(|g| {
                    g.iter()
                        .any(|a| act_groups[0].iter().any(|b| artist_token_matches(a, b)))
                })
                || alias_tokens
                    .iter()
                    .any(|b| primary_group.iter().any(|p| artist_token_matches(p, b)))),
    )
}

pub(crate) fn same_artist(a: &str, b: &str) -> bool {
    let left = lead_groups(a);
    let right = lead_groups(b);
    bijective_groups_match(&left, &right)
}

/// Extract featured artists embedded in a title like `"Song (feat. Artist B)"`.
pub(crate) fn extract_title_featured_artists(title: &str) -> Vec<String> {
    extract_artist_tokens("", title)
}

/// Check whether `actual`'s primary (`[0]`) lead artist matches one of `expected`'s
/// lead collaborators (used only when album + duration strictly corroborate a
/// multi-collaborator track where one platform omits a circle/label credit).
pub(crate) fn primary_actual_matches_any_expected_lead(
    expected: &str,
    actual: &str,
    aliases: &[String],
) -> bool {
    let exp_groups = lead_groups(expected);
    let act_groups = lead_groups(actual);
    if exp_groups.len() < 2 {
        return false;
    }
    let Some(act_primary) = act_groups.first() else {
        return false;
    };
    let alias_tokens: Vec<String> = aliases.iter().flat_map(|a| leads(a)).collect();
    exp_groups.iter().any(|eg| {
        eg.iter().any(|e| {
            act_primary.iter().any(|a| artist_token_matches(e, a))
                || alias_tokens.iter().any(|a| artist_token_matches(e, a))
        })
    })
}

/// Compare two artist credits where `a_aliases` / `b_aliases` hold localized aliases
/// for each credit's primary (`[0]`) lead artist only—so a multi-artist duet can never
/// collapse into a solo track via its primary artist's alias.
pub(crate) fn same_artist_with_aliases(
    a: &str,
    a_aliases: &[String],
    b: &str,
    b_aliases: &[String],
) -> bool {
    let mut left = lead_groups(a);
    let mut right = lead_groups(b);
    if let Some(first) = left.first_mut() {
        for alias in a_aliases {
            for tok in leads(alias) {
                if !first.iter().any(|x| normalize_key(x) == normalize_key(&tok)) {
                    first.push(tok);
                }
            }
        }
    }
    if let Some(first) = right.first_mut() {
        for alias in b_aliases {
            for tok in leads(alias) {
                if !first.iter().any(|x| normalize_key(x) == normalize_key(&tok)) {
                    first.push(tok);
                }
            }
        }
    }
    bijective_groups_match(&left, &right)
}

/// An explicit guest must be present in the other credit; a provider may
/// express it as an ordinary collaborator rather than a title suffix.
pub(crate) fn explicit_guests_agree(a: &str, at: &str, b: &str, bt: &str) -> bool {
    let guests = |artist: &str, title: &str| {
        let mut out = extract_title_featured_artists(title);
        for part in split_outside_parens(artist) {
            if let Some((_, end)) = find_guest_split(part) {
                out.extend(extract_artist_tokens(part[end..].trim_end_matches([')', '）', ']', '】']), ""));
            }
        }
        out
    };
    let ag = guests(a, at);
    let bg = guests(b, bt);
    let aa = extract_artist_tokens(a, at);
    let ba = extract_artist_tokens(b, bt);
    ag.iter().all(|g| ba.iter().any(|x| artist_token_matches(g, x)))
        && bg.iter().all(|g| aa.iter().any(|x| artist_token_matches(g, x)))
}
