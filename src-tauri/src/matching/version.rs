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
 |(?P<english>\b(?:english|eng)\s*(?:ver(?:sion)?|edit)\b|英语版|英文版|英語版)
 |(?P<japanese>\b(?:japanese|jpn|jp)\s*(?:ver(?:sion)?|edit)\b|日本語版|日语版|日語版)
 |(?P<chinese>\b(?:chinese|mandarin|cantonese|chn|cn)\s*(?:ver(?:sion)?|edit)\b|中文版|国语版|國語版|粤语版|粵語版)
 |(?P<korean>\b(?:korean|kor|kr)\s*(?:ver(?:sion)?|edit)\b|韩语版|韓語版)
 |(?P<piano>\bpiano\b|ピアノ)
 |(?P<orchestra>\borchestral?\b|オーケストラ)
 |(?P<game>\bgame[\s-]*(?:size|edit|ver(?:sion)?)\b)
 |(?P<extended>\bextended\b)
 |(?P<dj>\bdj\b)
 |(?P<opening>\bopening\b)
 |(?P<ending>\bending\b)
 |(?P<part>\b(?:part|chapter|episode|pt\.?)\s*[0-9]+\b)
 |(?P<master>\bremaster(?:ed)?\b)
").unwrap()
});

static REMIX_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:remix|rmx)\b|リミックス").unwrap());

static GUEST_PAREN_LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:feat\.?|ft\.?|featuring|prod\.?|produced\s+by|cv\s*[:：]|with\s+)")
        .unwrap()
});

static BARE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\s+(instrumental|off[ -]?vocal|karaoke|remix|live|sped up|slowed|tv size|伴奏|(?:english|japanese|chinese|korean|piano|orchestral?)\s+ver(?:sion)?\.?|game size|extended(?: mix)?)$",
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
    let labels = LABEL
        .captures_iter(title)
        .filter_map(|c| {
            if let Some(paren) = c.get(1) {
                let s = paren.as_str();
                if GUEST_PAREN_LABEL.is_match(s) {
                    return None;
                }
                Some(s)
            } else {
                c.get(2).map(|m| m.as_str())
            }
        });
    let mut tags = Vec::new();
    let mut master = false;
    let mut bare_non_remix = None;
    if let Some(cap) = bare.as_ref() {
        if cap[1].eq_ignore_ascii_case("remix") {
            tags.push(format!(
                "remix:{}",
                normalize_key(&REMIX_WORD.replace_all(title, ""))
            ));
        } else {
            bare_non_remix = Some(cap.get(1).unwrap().as_str());
        }
    }
    for label in labels.chain(bare_non_remix) {
        for hit in KIND.captures_iter(label) {
            for name in KIND
                .capture_names()
                .flatten()
                .filter(|name| hit.name(name).is_some())
            {
                match name {
                    "master" => master = true,
                    "part" => tags.push(format!("part:{}", super::scoring::extract_digit_runs(hit.get(0).unwrap().as_str()).join(","))),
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
