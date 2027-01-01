use crate::model::{LyricLine, LyricType};

/// Detect NetEase Cloud Music inline JSON credit metadata lines, e.g.:
/// `{"t":-1,"c":[{"tx":"作詞: "},{"tx":"アメリカ民謡研究会"}]}`
/// `{"c":[{"tx":"编曲: "},{"tx":"Veylak","li":"http://..."}]}`
pub fn is_netease_json_meta_line(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('{') && t.ends_with('}') && (t.contains("\"tx\"") || t.contains("\"c\":"))
}

/// Detect credit/metadata-only lyric lines such as `作词 : XXX`, `作曲: YYY`, `编曲: ZZZ`,
/// `Lyrics by ...`, etc., so tracks containing ONLY composer/lyricist credits are never
/// mistaken for real lyrics.
pub fn is_credit_or_meta_line(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return true;
    }
    if is_netease_json_meta_line(t) {
        return true;
    }
    let lower = t.to_lowercase();
    const CJK_PREFIXES: &[&str] = &[
        "作词",
        "作詞",
        "作曲",
        "编曲",
        "編曲",
        "制作人",
        "製作人",
        "混音",
        "母带",
        "母帶",
        "录音",
        "錄音",
        "和声",
        "和聲",
        "演唱",
        "原唱",
        "翻唱",
        "监制",
        "監製",
        "出品",
        "词曲",
        "詞曲",
        "填词",
        "填詞",
        "谱曲",
        "譜曲",
        "编剧",
        "统筹",
        "統籌",
        "策划",
        "策劃",
        "文案",
        "美工",
        "曲绘",
        "曲繪",
        "调校",
        "調校",
        "调教",
        "調教",
        "pv",
    ];
    for p in CJK_PREFIXES {
        if let Some(rest) = lower.strip_prefix(p) {
            let r = rest.trim_start();
            if r.starts_with(':')
                || r.starts_with('：')
                || r.starts_with('/')
                || r.starts_with('·')
                || r.starts_with('-')
            {
                return true;
            }
        }
    }
    // Single-char CJK credit labels (`词：xxx`, `曲：xxx`)
    for p in ["词", "詞", "曲", "唱"] {
        if let Some(rest) = t.strip_prefix(p) {
            let r = rest.trim_start();
            if r.starts_with(':') || r.starts_with('：') {
                return true;
            }
        }
    }
    // English credit lines (`Lyrics: ...`, `Composer: ...`, `Arranged by ...`, `Vocal: ...`)
    const EN_PREFIXES: &[&str] = &[
        "lyrics",
        "lyricist",
        "composed",
        "composer",
        "music",
        "arranged",
        "arranger",
        "arrangement",
        "producer",
        "produced",
        "vocal",
        "vocals",
        "mixing",
        "mixed",
        "mastering",
        "mastered",
        "recorded",
        "guitar",
        "bass",
        "drums",
        "piano",
        "synth",
    ];
    for p in EN_PREFIXES {
        if let Some(rest) = lower.strip_prefix(p) {
            let r = rest.trim_start();
            if r.starts_with(':') || r.starts_with('：') || r.starts_with("by ") {
                return true;
            }
        }
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LyricQualityIssue {
    Ok,
    Empty,
    InstrumentalPlaceholder,
    CreditsOnly,
    UnsyncedZeroTimestamps,
}

impl LyricQualityIssue {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Empty => "empty",
            Self::InstrumentalPlaceholder => "instrumental",
            Self::CreditsOnly => "credits_only",
            Self::UnsyncedZeroTimestamps => "unsynced",
        }
    }
}

/// Classify lyric quality to catch:
/// - empty or JSON-only NetEase responses
/// - pure-instrumental notices
/// - credits-only files (e.g. only `作词 / 作曲 / 编曲` lines, even with non-zero timestamps!)
/// - unsynced plain-text or `[00:00.00]` pseudo-LRC files
pub fn classify_lyric_quality(lines: &[LyricLine], lyric_type: LyricType) -> LyricQualityIssue {
    if lines.is_empty() {
        return LyricQualityIssue::Empty;
    }
    if is_instrumental_placeholder(lines) {
        return LyricQualityIssue::InstrumentalPlaceholder;
    }

    let content_lines: Vec<&LyricLine> = lines
        .iter()
        .filter(|l| !l.text.trim().is_empty() && !is_credit_or_meta_line(&l.text))
        .collect();

    if content_lines.is_empty() || (content_lines.len() == 1 && lines.len() <= 5) {
        return LyricQualityIssue::CreditsOnly;
    }

    if lyric_type == LyricType::Plain {
        return LyricQualityIssue::UnsyncedZeroTimestamps;
    }

    let mut distinct_nonzero = std::collections::HashSet::new();
    let mut nonzero_count = 0usize;
    let mut max_ms = 0u64;
    for l in &content_lines {
        if l.start_ms > 0 {
            nonzero_count += 1;
            distinct_nonzero.insert(l.start_ms);
            if l.start_ms > max_ms {
                max_ms = l.start_ms;
            }
        }
    }

    // Must have multiple distinct non-zero timestamps on actual lyric lines spanning >= 5 seconds
    if distinct_nonzero.len() < 3 || max_ms < 5000 {
        return LyricQualityIssue::UnsyncedZeroTimestamps;
    }
    // Guard against files where most lines are stamped `[00:00.00]`
    if content_lines.len() >= 5 && (nonzero_count * 100 / content_lines.len()) < 50 {
        return LyricQualityIssue::UnsyncedZeroTimestamps;
    }
    LyricQualityIssue::Ok
}

/// Check whether parsed lyric lines have a real, usable playback timeline and actual song lyrics.
/// Catches QQ/NetEase `[00:00.00]` unsynced pseudo-LRC, plain text, credits-only metadata,
/// and pure-instrumental placeholder notices.
pub fn has_valid_timeline(lines: &[LyricLine]) -> bool {
    classify_lyric_quality(lines, LyricType::Line) == LyricQualityIssue::Ok
}

pub fn is_instrumental_placeholder(lines: &[LyricLine]) -> bool {
    if lines.len() <= 3 {
        let joined: String = lines.iter().map(|l| l.text.as_str()).collect();
        if joined.contains("纯音乐，请欣赏")
            || joined.contains("没有填词的纯音乐")
            || joined.contains("此歌曲为没有填词")
            || joined.contains("暂无歌词")
        {
            return true;
        }
    }
    false
}
