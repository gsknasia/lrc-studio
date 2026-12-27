use super::normalize::normalize_key;
use regex::Regex;
use std::sync::LazyLock;

// Only classify explicit version annotations. "Live and Learn" is a song title.
static LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)[(（\[【]([^()（）\[\]【】]+)[)）\]】]|\s+[-–—]\s+(.+)$").unwrap()
});
static KIND: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?ix)
 (?P<instrumental>\b(?:instrumental|inst\.?|off[\s-]*vocals?|karaoke)\b|伴奏|カラオケ)
 |(?P<remix>\b(?:remix|rmx)\b|リミックス)
 |(?P<live>\blive\b|ライブ|现场|現場)
 |(?P<short>\b(?:tv[\s-]*(?:size|edit|ver(?:sion)?)|short[\s-]*(?:ver(?:sion)?|edit)|radio[\s-]*edit)\b)
 |(?P<fast>\b(?:sped[\s-]*up|nightcore)\b)
 |(?P<slow>\bslowed\b)
 |(?P<acoustic>\bacoustic\b|アコースティック)
 |(?P<cover>\bcover\b)
 |(?P<master>\bremaster(?:ed)?\b)
").unwrap()
});

static BARE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\s+(instrumental|off[ -]?vocal|karaoke|remix|live|sped up|slowed|tv size|伴奏)$",
    )
    .unwrap()
});
fn signature(title: &str) -> (Vec<String>, bool) {
    let title = title.trim();
    // Keep the entire dash-delimited credit. For an unlabelled remix the full
    // title is the only safe identity (e.g. "Night A Remix" vs "Night B Remix").
    let bare = BARE
        .captures(title)
        .filter(|_| !LABEL.captures_iter(title).any(|c| c.get(2).is_some()));
    let fallback;
    let title = if let Some(cap) = bare {
        fallback = if cap[1].eq_ignore_ascii_case("remix") {
            format!("({title})")
        } else {
            format!("({})", &cap[1])
        };
        &fallback
    } else {
        title
    };
    let mut tags = Vec::new();
    let mut master = false;
    for capture in LABEL.captures_iter(title) {
        let label = capture.get(1).or_else(|| capture.get(2)).unwrap().as_str();
        for hit in KIND.captures_iter(label) {
            for name in KIND
                .capture_names()
                .flatten()
                .filter(|name| hit.name(name).is_some())
            {
                match name {
                    "master" => master = true,
                    "remix" => tags.push(format!(
                        "remix:{}",
                        normalize_key(&KIND.replace_all(label, ""))
                    )),
                    _ => tags.push(name.to_owned()),
                }
            }
        }
    }
    tags.sort();
    tags.dedup();
    (tags, master)
}
pub(crate) fn versions_agree(a: &str, b: &str, ms: u64, other: u64) -> bool {
    let (left, lm) = signature(a);
    let (right, rm) = signature(b);
    left == right && (lm == rm || (ms > 0 && other > 0 && ms.abs_diff(other) <= 3500))
}
