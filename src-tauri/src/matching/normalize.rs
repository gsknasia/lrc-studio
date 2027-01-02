use regex::Regex;
/// Strip noisy parenthetical credits like `(feat. ...)`, `(ft. ...)`, `(Prod. ...)`, `(CV: ...)`
/// while preserving meaningful title parts such as `md (ay) ²`.
pub fn clean_title_for_search(title: &str) -> String {
    static CREDIT_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?i)^\s*(?:(?:feat(?:uring)?\.?|ft\.?|prod\.?|produced\s+by|with)(?:\s+|\s*[:：]\s*)|cv\s*[:：])").unwrap()
    });
    fn clean(title: &str, depth: usize) -> String {
        if depth > 12 {
            return title.to_owned();
        }
        let title =
            super::artist::title_guest_split(title).map_or(title, |(start, _)| &title[..start]);
        let mut out = String::new();
        let mut cursor = 0;
        for (start, end, inner) in super::artist::bracket_regions(title) {
            out.push_str(&title[cursor..start]);
            if CREDIT_RE.is_match(inner) {
                out.truncate(out.trim_end().len());
            } else {
                let cleaned = clean(inner, depth + 1);
                // Preserve the original bracket characters.
                let inner_start = start + title[start..].chars().next().unwrap().len_utf8();
                let inner_end = end - title[..end].chars().next_back().unwrap().len_utf8();
                out.push_str(&title[start..inner_start]);
                out.push_str(cleaned.trim());
                out.push_str(&title[inner_end..end]);
            }
            cursor = end;
        }
        out.push_str(&title[cursor..]);
        out
    }
    clean(title.trim(), 0).trim().to_owned()
}

/// Strip trailing parenthetical translations that QQ Music appends to Japanese/foreign tracks,
/// e.g. `ノンブレス・オブリージュ (无呼吸义务Non-breath oblige)` -> `ノンブレス・オブリージュ`.
pub fn strip_trailing_paren(title: &str) -> String {
    static RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"\s*[\(（][^()（）]{3,}[\)）]\s*$").unwrap());
    let stripped = RE.replace(title.trim(), "").trim().to_string();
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

/// Normalize album names for cross-platform matching (Apple Music `- Single` / `- EP`,
/// zero-width spaces, `(feat. ...)`, punctuation/case), while keeping edition tags such
/// as `(Deluxe)` distinct so different editions are never conflated.
pub fn normalize_album_key(album: &str) -> String {
    static RELEASE_TYPE_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(
            r"(?i)(?:\s*[-–—]\s*(?:single|ep)|\s*[\(\[（【]\s*(?:single|ep)\s*[\)\]）】])+\s*$",
        )
        .unwrap()
    });
    let cleaned_zw: String = album
        .chars()
        .filter(|c| !matches!(c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}'))
        .collect();
    let stripped = RELEASE_TYPE_RE.replace(cleaned_zw.trim(), "");
    normalize_key(&clean_title_for_search(&stripped))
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

/// Fold only presentation-width ASCII and Unicode whitespace, not arbitrary
/// compatibility characters (e.g. circled numerals or distinct version markers).
pub(crate) fn fold_presentation_width(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            c if c.is_whitespace() => ' ',
            _ => c,
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Only use this for the manual binding comparison, never for persisted
/// recording identity. Keep collaboration separators instead of erasing them.
pub(crate) fn fold_artist_format(s: &str) -> String {
    let folded = fold_presentation_width(s);
    static SEP_RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r" *([/&,;、×]) *").unwrap());
    SEP_RE.replace_all(&folded, "$1").into_owned()
}

/// Remove a trailing parenthetical only to detect primary-title qualifier
/// conflicts. Unlike the search-query fallback, even "(A)" can identify a
/// different track, so this must not silently accept arbitrary qualifiers.
pub(crate) fn strip_identity_qualifier(title: &str) -> String {
    static PAREN: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"^(.+?)\s*\([^()]+\)$").unwrap());
    let folded = fold_presentation_width(title);
    PAREN
        .captures(&folded)
        .map(|c| c[1].trim().to_owned())
        .unwrap_or(folded)
}

fn is_han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')
}

fn han_variants_agree(a: &str, b: &str) -> bool {
    use std::{collections::HashSet, sync::LazyLock};
    static PAIRS: LazyLock<HashSet<(char, char)>> = LazyLock::new(|| {
        include_str!("han_variants.txt")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|line| {
                let mut c = line.chars();
                Some((c.next()?, c.next()?))
            })
            .collect()
    });
    let ac: Vec<_> = a.chars().filter(|c| is_han(*c)).collect();
    let bc: Vec<_> = b.chars().filter(|c| is_han(*c)).collect();
    !ac.is_empty()
        && ac.len() == bc.len()
        && ac
            .iter()
            .zip(&bc)
            .all(|(&a, &b)| a == b || PAIRS.contains(&(a, b)) || PAIRS.contains(&(b, a)))
}

/// A bounded fallback query for a likely translated/alternate title. A
/// parenthesized version, credit, sequence, or same-script qualifier is not
/// stripped merely because it is in parentheses. Keep the original title in
/// comparisons; this function only expands the search queries.
pub(crate) fn search_translation_base(title: &str) -> Option<String> {
    static PAREN: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"^(.+?)\s*\(([^()]+)\)$").unwrap());
    static LABEL: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?i)^\s*(?:译名|譯名|中文名|英文名|翻译|翻譯|translation|translated title)\s*[:：]?\s*").unwrap()
    });
    static QUALIFIER: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:feat\.?|ft\.?|featuring|prod\.?|cv\b|with\b|ver\.?|version|mix|edit|cut|part|chapter|episode|pt\.?|opening|ending|dub|demo|original|alternate|bonus|deluxe|instrumental|live|remix|remaster(?:ed)?|acoustic|karaoke|cover|soundtrack|ost|reprise|extended|short|radio|game|tv|single|ep|mono|stereo|vocal|duet)\b|版|伴奏|现场|現場|ライブ|リミックス|カラオケ|オープニング|エンディング|라이브|리믹스|반주|어쿠스틱|노래방|버전|오프닝|엔딩|初回限定|限定盤|再録|再录|別バージョン|リマスター|序章|终章|終章|第[一二三四五六七八九十百]")
            .unwrap()
    });
    let folded = fold_presentation_width(title);
    let caps = PAREN.captures(&folded)?;
    let base = caps[1].trim();
    let suffix = caps[2].trim();
    if base.chars().count() < 2
        || suffix.is_empty()
        || suffix.chars().any(|c| c.is_ascii_digit())
        || QUALIFIER.is_match(suffix)
        || !super::versions_agree(&folded, base, 0, 0)
    {
        return None;
    }
    let scripts = |text: &str| {
        let mut latin = false;
        let mut han = false;
        let mut kana = false;
        let mut hangul = false;
        for c in text.chars() {
            latin |= c.is_ascii_alphabetic() || matches!(c, '\u{00c0}'..='\u{024f}');
            han |= is_han(c);
            kana |= matches!(c, '\u{3040}'..='\u{30ff}' | '\u{ff66}'..='\u{ff9f}');
            hangul |= matches!(c, '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{a960}'..='\u{a97f}' | '\u{ac00}'..='\u{d7ff}');
        }
        (latin, han, kana, hangul)
    };
    let (bl, bh, bk, bg) = scripts(base);
    let (sl, sh, sk, sg) = scripts(suffix);
    let explicit_translation = LABEL.is_match(suffix);
    let distinct_script = (bl && !bh && !bk && !bg && (sh || sk || sg))
        || ((bh || bk || bg) && !bl && sl && !sh && !sk && !sg)
        || (bk && sh && !sk && !sg)
        || (bg && !bk && !bl && !sg && (sl || sh || sk))
        || (sg && !bg && !sl && (bl || bh || bk));
    // A Han-only title can have its exact Simplified/Traditional equivalent
    // as a parenthetical, optionally followed by a Latin translation. Use
    // character-level variants, not general same-script suffix stripping.
    let equivalent_han =
        bh && !bl && !bk && !bg && sh && !sk && !sg && han_variants_agree(base, suffix);
    (explicit_translation || distinct_script || equivalent_han).then(|| base.to_owned())
}
