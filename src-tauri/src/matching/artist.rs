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
    static GUEST: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?i)(?:(?:feat(?:uring)?\.?|ft\.?)(?:\s*[:：]\s*|\s+)|(?:prod\.?|produced)(?:\s*[:：]\s*|\s+)(?:by\s+)?)").unwrap()
    });
    &GUEST
}

fn opening(ch: char) -> bool {
    matches!(ch, '(' | '[' | '（' | '【')
}
fn closing(ch: char) -> bool {
    matches!(ch, ')' | ']' | '）' | '】')
}

/// Balanced top-level bracket regions; nested parentheses inside artist aliases
/// and credits must not turn commas/slashes into lead-artist separators.
pub(crate) fn bracket_regions(s: &str) -> Vec<(usize, usize, &str)> {
    let mut out = Vec::new();
    let (mut depth, mut start, mut inner_start) = (0usize, 0usize, 0usize);
    for (i, ch) in s.char_indices() {
        if opening(ch) {
            if depth == 0 {
                start = i;
                inner_start = i + ch.len_utf8();
            }
            depth += 1;
        } else if closing(ch) && depth > 0 {
            depth -= 1;
            if depth == 0 {
                out.push((start, i + ch.len_utf8(), &s[inner_start..i]));
            }
        }
    }
    out
}

/// Find the first *top-level* guest marker. In "A & B feat. C & D" the
/// entire tail is a guest credit, but "A (feat. C) / B" has two leads.
fn find_guest_split(s: &str) -> Option<(usize, usize)> {
    let mut depth = 0usize;
    let mut scanned = 0usize;
    for m in guest_marker_re().find_iter(s) {
        for ch in s[scanned..m.start()].chars() {
            if opening(ch) {
                depth += 1;
            }
            if closing(ch) {
                depth = depth.saturating_sub(1);
            }
        }
        scanned = m.end();
        if depth != 0 || m.start() == 0 {
            continue;
        }
        let head = &s[..m.start()];
        if !head.trim().is_empty()
            && head
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_ascii_alphanumeric())
        {
            return Some((m.start(), m.end()));
        }
    }
    None
}

fn leading_guest_tail(s: &str) -> Option<&str> {
    let s = s.trim();
    let m = guest_marker_re().find(s)?;
    (m.start() == 0).then(|| s[m.end()..].trim())
}

fn split_outside_parens(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    for (idx, ch) in s.char_indices() {
        if opening(ch) {
            depth += 1;
        } else if closing(ch) {
            depth = depth.saturating_sub(1);
        } else if depth == 0
            && matches!(
                ch,
                '/' | '／' | '、' | '&' | '＆' | ',' | '，' | ';' | '；' | '×'
            )
        {
            parts.push(&s[start..idx]);
            start = idx + ch.len_utf8();
        }
    }
    parts.push(&s[start..]);
    parts
}

#[derive(Default)]
struct Credits {
    leads: Vec<Vec<String>>,
    guests: Vec<Vec<String>>,
}
const MAX_CREDIT_DEPTH: usize = 12;

fn add_token(group: &mut Vec<String>, token: &str) {
    let token = token.trim();
    let key = normalize_key(token);
    if !is_generic_artist_placeholder(token)
        && !key.is_empty()
        && !group.iter().any(|t| normalize_key(t) == key)
    {
        group.push(token.to_owned());
    }
}

fn add_group(groups: &mut Vec<Vec<String>>, group: Vec<String>) {
    if group.is_empty() {
        return;
    }
    if !groups.iter().any(|g| {
        g.len() == group.len()
            && g.iter()
                .all(|x| group.iter().any(|y| normalize_key(x) == normalize_key(y)))
    }) {
        groups.push(group);
    }
}

fn merge_guest_credit(out: &mut Credits, tail: &str, depth: usize) {
    if depth > MAX_CREDIT_DEPTH {
        return;
    }
    let parsed = parse_artist_credit(tail, depth);
    for group in parsed.leads.into_iter().chain(parsed.guests) {
        add_group(&mut out.guests, group);
    }
}

fn parse_artist_credit(s: &str, depth: usize) -> Credits {
    let mut out = Credits::default();
    if depth > MAX_CREDIT_DEPTH {
        return out;
    }
    let (lead, guest_tail) =
        find_guest_split(s).map_or((s, None), |(start, end)| (&s[..start], Some(&s[end..])));
    for part in split_outside_parens(lead) {
        let mut base = String::new();
        let mut group = Vec::new();
        let mut aliases = Vec::new();
        let mut cursor = 0;
        for (start, end, inner) in bracket_regions(part) {
            base.push_str(&part[cursor..start]);
            cursor = end;
            let inner = inner.trim();
            if let Some(tail) = leading_guest_tail(inner) {
                merge_guest_credit(&mut out, tail, depth + 1);
            } else if !inner.to_ascii_lowercase().starts_with("cv") {
                // Parenthesized localized aliases all belong to this lead,
                // even when those aliases have their own parentheses.
                let nested = parse_artist_credit(inner, depth + 1);
                for alias in nested.leads.into_iter().flatten() {
                    add_token(&mut aliases, &alias);
                }
                for guest in nested.guests {
                    add_group(&mut out.guests, guest);
                }
            }
        }
        base.push_str(&part[cursor..]);
        add_token(&mut group, &base);
        for alias in aliases {
            add_token(&mut group, &alias);
        }
        add_group(&mut out.leads, group);
    }
    if let Some(tail) = guest_tail {
        merge_guest_credit(&mut out, tail, depth + 1);
    }
    out
}

/// A top-level title guest marker, excluding ambiguous bare words such as
/// "ft" and "prod" unless clearly punctuated as credits.
pub(crate) fn title_guest_split(title: &str) -> Option<(usize, usize)> {
    let (start, end) = find_guest_split(title)?;
    let marker = title[start..end].trim().to_ascii_lowercase();
    (marker.starts_with("feat")
        || marker.contains('.')
        || marker.contains(':')
        || marker.contains('：')
        || marker.starts_with("prod") && marker.contains("by "))
    .then_some((start, end))
}

fn title_guest_groups(title: &str, depth: usize) -> Vec<Vec<String>> {
    if depth > MAX_CREDIT_DEPTH {
        return Vec::new();
    }
    let mut out = Credits::default();
    let (head, tail) = title_guest_split(title).map_or((title, None), |(start, end)| {
        (&title[..start], Some(&title[end..]))
    });
    for (_, _, inner) in bracket_regions(head) {
        if let Some(tail) = leading_guest_tail(inner) {
            merge_guest_credit(&mut out, tail, depth + 1);
        } else {
            for group in title_guest_groups(inner, depth + 1) {
                add_group(&mut out.guests, group);
            }
        }
    }
    if let Some(tail) = tail {
        merge_guest_credit(&mut out, tail, depth + 1);
    }
    out.guests
}

/// Extract lead artists, explicit guests and localized aliases without promoting
/// trailing guest collaborators to leads. Generic compilation names are ignored.
pub fn extract_artist_tokens(artist: &str, title: &str) -> Vec<String> {
    let parsed = parse_artist_credit(artist, 0);
    let mut seen = HashSet::new();
    parsed
        .leads
        .into_iter()
        .chain(parsed.guests)
        .chain(title_guest_groups(title, 0))
        .flatten()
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
        return longer[..pos]
            .iter()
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

    let mut cand_tokens = extract_artist_tokens(cand_artist, cand_title);
    for alias in cand_artist_aliases {
        for token in leads(alias) {
            add_token(&mut cand_tokens, &token);
        }
    }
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
    lead_groups(artist).into_iter().flatten().collect()
}

/// Aliases inside parentheses belong to the same collaborator group, not an
/// additional lead.
fn lead_groups(artist: &str) -> Vec<Vec<String>> {
    parse_artist_credit(artist, 0).leads
}

fn exact_group_matches(a: &[String], b: &[String]) -> bool {
    a.iter().any(|x| {
        b.iter().any(|y| {
            normalize_key(x) == normalize_key(y)
                || (x.is_ascii() && y.is_ascii() && artist_token_matches(x, y))
        })
    })
}

/// Use an augmenting-path matching rather than accepting all pairwise hits
/// when artist lists exceed a fixed count. Alias collisions must never count
/// one collaborator twice.
fn injective_groups_match(left: &[Vec<String>], right: &[Vec<String>]) -> bool {
    if left.len() > right.len() {
        return false;
    }
    let edges: Vec<Vec<usize>> = left
        .iter()
        .map(|a| {
            right
                .iter()
                .enumerate()
                .filter_map(|(j, b)| exact_group_matches(a, b).then_some(j))
                .collect()
        })
        .collect();
    let mut owner: Vec<Option<usize>> = vec![None; right.len()];
    // Iterative alternating-path search, bounded by the finite credit lists.
    for root in 0..left.len() {
        let mut queue = std::collections::VecDeque::from([root]);
        let mut seen_left = vec![false; left.len()];
        seen_left[root] = true;
        let mut via: Vec<Option<usize>> = vec![None; right.len()];
        let mut back: Vec<Option<usize>> = vec![None; left.len()];
        let mut free = None;
        while let Some(i) = queue.pop_front() {
            for &j in &edges[i] {
                if via[j].is_some() {
                    continue;
                }
                via[j] = Some(i);
                if let Some(prior) = owner[j] {
                    if !seen_left[prior] {
                        seen_left[prior] = true;
                        back[prior] = Some(j);
                        queue.push_back(prior);
                    }
                } else {
                    free = Some(j);
                    break;
                }
            }
            if free.is_some() {
                break;
            }
        }
        let Some(mut j) = free else {
            return false;
        };
        loop {
            let i = via[j].expect("matching predecessor");
            owner[j] = Some(i);
            if i == root {
                break;
            }
            j = back[i].expect("matching path");
        }
    }
    true
}

fn bijective_groups_match(left: &[Vec<String>], right: &[Vec<String>]) -> bool {
    !left.is_empty() && left.len() == right.len() && injective_groups_match(left, right)
}

pub(crate) fn lead_agreement(expected: &str, actual: &str, aliases: &[String]) -> Option<bool> {
    let exp_groups = lead_groups(expected);
    if exp_groups.is_empty() {
        return None;
    }
    let act_groups = lead_groups(actual);
    let alias_tokens: Vec<String> = aliases.iter().flat_map(|alias| leads(alias)).collect();
    // Aliases are not extra artists. Never infer a match from a title credit.
    let primary_group = exp_groups.first()?;
    let primary_hit = act_groups.iter().any(|g| {
        g.iter()
            .any(|b| primary_group.iter().any(|p| artist_token_matches(p, b)))
    }) || alias_tokens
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
                if !first
                    .iter()
                    .any(|x| normalize_key(x) == normalize_key(&tok))
                {
                    first.push(tok);
                }
            }
        }
    }
    if let Some(first) = right.first_mut() {
        for alias in b_aliases {
            for tok in leads(alias) {
                if !first
                    .iter()
                    .any(|x| normalize_key(x) == normalize_key(&tok))
                {
                    first.push(tok);
                }
            }
        }
    }
    bijective_groups_match(&left, &right)
}

fn groups_with_aliases(mut groups: Vec<Vec<String>>, aliases: &[String]) -> Vec<Vec<String>> {
    if let Some(first) = groups.first_mut() {
        for alias in aliases {
            for token in leads(alias) {
                add_token(first, &token);
            }
        }
    }
    groups
}

fn all_credits(
    artist: &str,
    title: &str,
    aliases: &[String],
) -> (Vec<Vec<String>>, Vec<Vec<String>>) {
    let parsed = parse_artist_credit(artist, 0);
    let mut all = groups_with_aliases(parsed.leads, aliases);
    let mut guests = parsed.guests;
    for group in title_guest_groups(title, 0) {
        add_group(&mut guests, group);
    }
    // A provider may list the guest in both artist and title; do not count it twice.
    for group in &guests {
        if !all.iter().any(|other| exact_group_matches(group, other)) {
            all.push(group.clone());
        }
    }
    (all, guests)
}

/// An explicit guest must be identifiable in the other recording's credits;
/// aliases belong to the primary artist only and are never new collaborators.
pub(crate) fn explicit_guests_agree(
    a: &str,
    at: &str,
    a_aliases: &[String],
    b: &str,
    bt: &str,
    b_aliases: &[String],
) -> bool {
    let (aa, ag) = all_credits(a, at, a_aliases);
    let (ba, bg) = all_credits(b, bt, b_aliases);
    injective_groups_match(&ag, &ba) && injective_groups_match(&bg, &aa)
}

/// Merge the same complete collaboration whether a guest is expressed in the
/// title, in the artist field, or as an ordinary collaborator.
pub(crate) fn same_recording_artists(
    a: &str,
    at: &str,
    a_aliases: &[String],
    b: &str,
    bt: &str,
    b_aliases: &[String],
) -> bool {
    if !explicit_guests_agree(a, at, a_aliases, b, bt, b_aliases) {
        return false;
    }
    let left_leads = groups_with_aliases(lead_groups(a), a_aliases);
    let right_leads = groups_with_aliases(lead_groups(b), b_aliases);
    if !left_leads.iter().any(|g| {
        right_leads
            .iter()
            .any(|other| exact_group_matches(g, other))
    }) {
        return false;
    }
    let (left, _) = all_credits(a, at, a_aliases);
    let (right, _) = all_credits(b, bt, b_aliases);
    bijective_groups_match(&left, &right)
}
