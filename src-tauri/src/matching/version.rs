use super::normalize::normalize_key;
use regex::Regex;
use std::sync::LazyLock;

// Only classify explicit version annotations. "Live and Learn" is a song title.
static PAREN_LABEL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)[(（\[【]([^()（）\[\]【】]+)[)）\]】]").unwrap());
static DASH_LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+[-–—]\s+(.+)$").unwrap());
static KIND: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?ix)
 (?P<instrumental>(?-u:\b)(?:instrumental|inst\.?|off[\s-]*vocals?|karaoke)(?-u:\b)|伴奏|純音樂|纯音乐|カラオケ)
 |(?P<remix>(?-u:\b)(?:remix|rmx|mix)(?-u:\b)|リミックス|混音版)
 |(?P<live>(?-u:\b)live(?-u:\b)|ライブ|现场|現場)
 |(?P<short>(?-u:\b)(?:tv[\s-]*(?:size|edit|ver(?:sion)?)|short[\s-]*(?:ver(?:sion)?|edit)|radio[\s-]*edit)(?-u:\b)|TV版|电视版|電視版)
 |(?P<fast>(?-u:\b)(?:sped[\s-]*up|nightcore)(?-u:\b)|加速版)
 |(?P<slow>(?-u:\b)slowed(?-u:\b)|降速版|降调版|降調版)
 |(?P<acoustic>(?-u:\b)(?:acoustic|unplugged)(?-u:\b)|アコースティック|不插电|不插電)
 |(?P<cover>(?-u:\b)cover(?-u:\b)|翻唱版|翻唱)
 |(?P<english>(?-u:\b)(?:english|eng)\s*(?:ver(?:sion)?|edit)(?-u:\b)|英语版|英文版|英語版)
 |(?P<japanese>(?-u:\b)(?:japanese|jpn|jp)\s*(?:ver(?:sion)?|edit)(?-u:\b)|日本語版|日语版|日語版)
 |(?P<chinese>(?-u:\b)(?:chinese|mandarin|cantonese|chn|cn)\s*(?:ver(?:sion)?|edit)(?-u:\b)|中文版|国语版|國語版|粤语版|粵語版)
 |(?P<korean>(?-u:\b)(?:korean|kor|kr)\s*(?:ver(?:sion)?|edit)(?-u:\b)|韩语版|韓語版)
 |(?P<piano>(?-u:\b)piano(?-u:\b)|ピアノ|钢琴版|鋼琴版)
 |(?P<orchestra>(?-u:\b)orchestral?(?-u:\b)|オーケストラ)
 |(?P<game>(?-u:\b)game[\s-]*(?:size|edit|ver(?:sion)?)(?-u:\b))
 |(?P<extended>(?-u:\b)extended(?-u:\b))
 |(?P<dj>(?-u:\b)dj(?-u:\b))
 |(?P<opening>(?-u:\b)opening(?-u:\b))
 |(?P<ending>(?-u:\b)ending(?-u:\b))
 |(?P<part>(?-u:\b)(?:part|chapter|episode|pt\.?)\s*[0-9]+(?-u:\b))
 |(?P<demo>(?-u:\b)demo(?-u:\b)|试听版|試聽版)
 |(?P<master>(?-u:\b)remaster(?:ed)?(?-u:\b))
").unwrap()
});

static REMIX_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?-u:\b)(?:remix|rmx|mix)(?-u:\b)|リミックス").unwrap());

static GUEST_PAREN_LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:(?:feat(?:uring)?\.?|ft\.?|prod\.?|produced\s+by|with)(?:\s+|[:：]\s*)|cv\s*[:：])")
        .unwrap()
});

// Guest names may literally contain "Mix", "Piano", "Live" or "DJ".
// Within a guest annotation retain only a clearly appended version label,
// not those words in the artist's name. "feat. Bob Remix" is a distinct
// declared mix; "feat. Little Mix" alone is an artist credit.
static GUEST_VERSION_SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s+(?:remix|rmx|(?:live|piano|orchestral?|acoustic|instrumental|english|japanese|chinese|korean|dj)\s*(?:ver(?:sion)?\.?|edit|版)|(?:TV|game)\s+size)\s*$").unwrap()
});
static EXPLICIT_ORCHESTRA: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*with\s+orchestra\s*$").unwrap());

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
    let dash = DASH_LABEL.captures(title);
    let bare = BARE.captures(title).filter(|_| {
        dash.is_none()
            && super::artist::title_guest_split(title)
                .is_none_or(|(_, end)| GUEST_VERSION_SUFFIX.is_match(title[end..].trim()))
    });
    // A dash can precede parenthetical credits; process parentheses
    // independently and remove them from the dash label (case-independent).
    // Otherwise a lower/upper-case "Feat. DJ" nested in the dash would be
    // interpreted as a DJ version.
    let dash_base = dash.as_ref().map(|d| {
        let mut label = d[1].to_owned();
        // Remove nested annotations as balanced groups by stripping the
        // innermost matched parentheses first. Limit passes for malformed input.
        for _ in 0..12 {
            let stripped = PAREN_LABEL.replace_all(&label, "").into_owned();
            if stripped == label {
                break;
            }
            label = stripped;
        }
        label
    });
    let labels = PAREN_LABEL
        .captures_iter(title)
        .filter_map(|c| c.get(1).map(|m| m.as_str()))
        .chain(dash_base.as_deref());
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
        let label = label.trim();
        let guest = GUEST_PAREN_LABEL.find(label);
        let guest_version = guest.and_then(|m| {
            let tail = label[m.end()..].trim();
            GUEST_VERSION_SUFFIX
                .find(tail)
                .filter(|v| !tail[..v.start()].trim().is_empty())
        });
        if guest.is_some() && guest_version.is_none() && !EXPLICIT_ORCHESTRA.is_match(label) {
            continue;
        }
        // Only classify the explicit suffix within an artist credit; preserve
        // the whole label when computing a distinct remix identity.
        let version_text = guest_version.map(|m| m.as_str()).unwrap_or(label);
        for hit in KIND.captures_iter(version_text) {
            for name in KIND
                .capture_names()
                .flatten()
                .filter(|name| hit.name(name).is_some())
            {
                match name {
                    "master" => master = true,
                    "part" => tags.push(format!(
                        "part:{}",
                        super::scoring::extract_digit_runs(hit.get(0).unwrap().as_str()).join(",")
                    )),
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
