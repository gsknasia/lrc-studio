use regex::Regex;
/// Strip noisy parenthetical credits like `(feat. ...)`, `(ft. ...)`, `(Prod. ...)`, `(CV: ...)`
/// while preserving meaningful title parts such as `md (ay) ²`.
pub fn clean_title_for_search(title: &str) -> String {
    static CREDIT_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(
        r"(?i)\s*[\(\[（【]\s*(?:feat\.?|ft\.?|featuring|prod\.?|produced\s+by|cv\s*[:：]|with\s+)[^)\]）】]*[\)\]）】]",
    ).unwrap()
    });
    let mut s = title.trim().to_string();
    for _ in 0..3 {
        let next = CREDIT_RE.replace_all(&s, "").to_string();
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
        Regex::new(r"(?i)(?:\s*[-–—]\s*(?:single|ep)|\s*[\(\[（【]\s*(?:single|ep)\s*[\)\]）】])+\s*$")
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
