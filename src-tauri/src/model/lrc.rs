use std::collections::{BTreeMap, VecDeque};

use regex::Regex;

use super::{LyricLine, LyricType, RubyValidationStatus, SongMeta, WordSpan};

/// Format milliseconds as `mm:ss.xx` (hundredths of a second, standard LRC precision).
/// Uses rounding to nearest 10ms so timestamps stay clean and accurate.
pub fn format_timestamp(ms: u64) -> String {
    let total_cs = (ms + 5) / 10;
    let cs = total_cs % 100;
    let total_sec = total_cs / 100;
    let sec = total_sec % 60;
    let min = total_sec / 60;
    format!("{:02}:{:02}.{:02}", min, sec, cs)
}

/// Format milliseconds with 3-digit ms precision (`mm:ss.xxx`) when needed,
/// or standard 2-digit (`mm:ss.xx`) for compact readability.
/// For Enhanced LRC verbatim word tags we use 3-digit `mm:ss.xxx` so karaoke timing is 1ms exact!
pub fn format_timestamp_ms(ms: u64) -> String {
    let rem_ms = ms % 1000;
    let total_sec = ms / 1000;
    let sec = total_sec % 60;
    let min = total_sec / 60;
    format!("{:02}:{:02}.{:03}", min, sec, rem_ms)
}

/// Parse `mm:ss.xx`, `mm:ss.xxx`, `mm:ss:xx`, or `mm:ss` into milliseconds.
pub fn parse_timestamp_str(s: &str) -> Option<u64> {
    let s = s.trim();
    let (min_str, rest) = s.split_once(':')?;
    let min: u64 = min_str.parse().ok()?;

    let (sec_str, frac_ms) = if let Some((sec, frac)) = rest.split_once('.') {
        (sec, parse_frac_ms(frac)?)
    } else if let Some((sec, frac)) = rest.split_once(':') {
        (sec, parse_frac_ms(frac)?)
    } else {
        (rest, 0)
    };

    let sec: u64 = sec_str.parse().ok()?;
    Some(min * 60_000 + sec * 1000 + frac_ms)
}

fn parse_frac_ms(frac: &str) -> Option<u64> {
    let digits: String = frac.chars().take_while(|c| c.is_ascii_digit()).collect();
    match digits.len() {
        0 => Some(0),
        1 => Some(digits.parse::<u64>().ok()? * 100),
        2 => Some(digits.parse::<u64>().ok()? * 10),
        _ => digits[..3].parse::<u64>().ok(),
    }
}

pub const MAX_LYRIC_FILE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_LRC_LINE_BYTES: usize = 32 * 1024;
pub const MAX_LRC_TIMESTAMPS_PER_LINE: usize = 16;
pub const MAX_LRC_EXPANDED_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_LRC_TOTAL_LINES: usize = 10_000;
pub const MAX_LRC_TOTAL_WORD_SPANS: usize = 120_000;

/// Validate raw native word-timed formats before regex parsing.
pub(crate) fn validate_native_lyric_input(input: &str) -> Result<(), String> {
    if input.len() > MAX_LYRIC_FILE_BYTES
        || input.lines().any(|line| line.len() > MAX_LRC_LINE_BYTES)
        || input.lines().count() > MAX_LRC_TOTAL_LINES
    {
        return Err("Lyric exceeds safe parser limits".into());
    }
    Ok(())
}

pub(crate) fn validate_native_lyric_lines(lines: &[LyricLine]) -> Result<(), String> {
    if lines.len() > MAX_LRC_TOTAL_LINES
        || lines.iter().map(|line| line.words.len()).sum::<usize>() > MAX_LRC_TOTAL_WORD_SPANS
        || lines.iter().map(|line| line.text.len()).sum::<usize>() > MAX_LRC_EXPANDED_BYTES
    {
        return Err("Parsed lyric exceeds safe limits".into());
    }
    Ok(())
}

/// Map a timestamp from a companion file's `[offset]` coordinate space onto the primary lyric's
/// `[offset]` coordinate space (`displayed_position = wall_clock + embedded_offset`).
pub fn adjust_companion_timestamp(
    time: u64,
    companion_offset: Option<i64>,
    target_offset: Option<i64>,
) -> Option<u64> {
    let adjusted = time as i128 - companion_offset.unwrap_or_default() as i128
        + target_offset.unwrap_or_default() as i128;
    u64::try_from(adjusted).ok()
}

pub fn map_companion_pairs_offset(
    pairs: Vec<(u64, String)>,
    companion_offset: Option<i64>,
    target_offset: Option<i64>,
) -> Vec<(u64, String)> {
    // Untagged companions (including older LrcStudio-generated files) are
    // already expressed on the primary timeline. An explicit zero is independent.
    if companion_offset.is_none() || companion_offset == target_offset {
        return pairs;
    }
    pairs
        .into_iter()
        .filter_map(|(ts, text)| {
            adjust_companion_timestamp(ts, companion_offset, target_offset).map(|mapped| (mapped, text))
        })
        .collect()
}

#[derive(Debug, Default)]
pub struct ParsedLrc {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub by: Option<String>,
    pub offset_ms: Option<i64>,
    pub lyric_type: Option<LyricType>,
    pub lines: Vec<LyricLine>,
    /// Non-empty, non-comment untimed lines encountered inside a file that also has timestamps.
    pub untimed_lines: Vec<String>,
}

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
        "作词", "作詞", "作曲", "编曲", "編曲", "制作人", "製作人", "混音", "母带", "母帶",
        "录音", "錄音", "和声", "和聲", "演唱", "原唱", "翻唱", "监制", "監製", "出品",
        "词曲", "詞曲", "填词", "填詞", "谱曲", "譜曲", "编剧", "统筹", "統籌", "策划",
        "策劃", "文案", "美工", "曲绘", "曲繪", "调校", "調校", "调教", "調教", "pv",
    ];
    for p in CJK_PREFIXES {
        if let Some(rest) = lower.strip_prefix(p) {
            let r = rest.trim_start();
            if r.starts_with(':') || r.starts_with('：') || r.starts_with('/') || r.starts_with('·') || r.starts_with('-') {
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
        "lyrics", "lyricist", "composed", "composer", "music", "arranged", "arranger",
        "arrangement", "producer", "produced", "vocal", "vocals", "mixing", "mixed",
        "mastering", "mastered", "recorded", "guitar", "bass", "drums", "piano", "synth",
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

const MAX_EMBEDDED_OFFSET_MS: i64 = 60_000;

fn parse_offset(value: &str) -> Option<i64> {
    value.trim().parse().ok().filter(|n| (-MAX_EMBEDDED_OFFSET_MS..=MAX_EMBEDDED_OFFSET_MS).contains(n))
}

// All formats use the last valid tag. An explicit zero overrides a fallback tag.
pub fn extract_lrc_offset_ms(input: &str) -> Option<i64> {
    input.trim_start_matches('\u{feff}').lines().rev().find_map(|line| {
        let (key, value) = line.trim().strip_prefix('[')?.strip_suffix(']')?.split_once(':')?;
        if !key.trim_end().eq_ignore_ascii_case("offset") { return None; }
        parse_offset(value)
    })
}

pub fn parse_lrc(input: &str) -> ParsedLrc {
    parse_lrc_inner(input, false).unwrap_or_default()
}

/// Bounded LRC parser that rejects pathological multi-timestamp / oversized inputs BEFORE
/// allocating expanded copies.
pub fn parse_lrc_checked(input: &str) -> Result<ParsedLrc, String> {
    parse_lrc_inner(input, true)
}

fn parse_lrc_inner(input: &str, strict_limits: bool) -> Result<ParsedLrc, String> {
    static TS_RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"\[(\d{1,3}:\d{2}(?:[.:]\d{1,3})?)\]").unwrap());
    static WORD_RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"<(\d{1,3}:\d{2}(?:[.:]\d{1,3})?)>").unwrap());
    static TAG_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?i)^\[(ti|ar|al|by|offset)\s*:(.*)\]$").unwrap()
    });
    if input.len() > MAX_LYRIC_FILE_BYTES {
        if strict_limits {
            return Err("歌词内容超出 4 MiB 上限".into());
        }
        return Ok(ParsedLrc::default());
    }
    let input = input.trim_start_matches('\u{feff}');
    let ts_re = &*TS_RE;
    let word_re = &*WORD_RE;
    let tag_re = &*TAG_RE;

    let mut result = ParsedLrc::default();
    let mut raw_entries: Vec<(u64, String, Vec<WordSpan>)> = Vec::new();
    let mut plain_lines: Vec<String> = Vec::new();
    let mut any_verbatim = false;
    let mut expanded_bytes: usize = 0;
    let mut total_word_spans: usize = 0;

    for raw_line in input.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || is_netease_json_meta_line(line) {
            continue;
        }
        if line.len() > MAX_LRC_LINE_BYTES {
            if strict_limits {
                return Err(format!(
                    "单行歌词长度超出上限（{} > {} 字节）",
                    line.len(),
                    MAX_LRC_LINE_BYTES
                ));
            }
            continue;
        }

        // Metadata tags
        if let Some(caps) = tag_re.captures(line) {
            let key = caps[1].to_ascii_lowercase();
            let val = caps[2].trim().to_string();
            match key.as_str() {
                "ti" => result.title = Some(val),
                "ar" => result.artist = Some(val),
                "al" => result.album = Some(val),
                "by" => result.by = Some(val),
                "offset" => {
                    if let Some(off) = parse_offset(&val) {
                        result.offset_ms = Some(off);
                    }
                }
                _ => {}
            }
            continue;
        }

        // Collect all leading `[mm:ss.xx]` timestamps on this line
        let mut timestamps: Vec<u64> = Vec::new();
        let mut content_start = 0usize;
        for m in ts_re.find_iter(line) {
            if m.start() == content_start {
                if timestamps.len() >= MAX_LRC_TIMESTAMPS_PER_LINE {
                    if strict_limits {
                        return Err(format!(
                            "单行时间戳数量超出上限（最多 {} 个）",
                            MAX_LRC_TIMESTAMPS_PER_LINE
                        ));
                    }
                    break;
                }
                if let Some(caps) = ts_re.captures(m.as_str()) {
                    if let Some(ms) = parse_timestamp_str(&caps[1]) {
                        timestamps.push(ms);
                    }
                }
                content_start = m.end();
            } else {
                break;
            }
        }

        if timestamps.is_empty() {
            if expanded_bytes.saturating_add(line.len()) > MAX_LRC_EXPANDED_BYTES
                || plain_lines.len() >= MAX_LRC_TOTAL_LINES
            {
                if strict_limits {
                    return Err("歌词展开后超出安全内存上限".into());
                }
                break;
            }
            expanded_bytes = expanded_bytes.saturating_add(line.len());
            plain_lines.push(line.to_string());
            continue;
        }

        let body = &line[content_start..];
        let (plain_text, words) = parse_elrc_body(body, &word_re, timestamps[0]);
        if !words.is_empty() {
            any_verbatim = true;
        }

        // Check expanded resource budgets BEFORE cloning repeated entries.
        let repeat_count = timestamps.len();
        let add_lines = raw_entries.len().saturating_add(repeat_count);
        let per_copy_bytes = plain_text.len().saturating_add(
            words.iter().map(|w| w.text.len()).sum::<usize>(),
        );
        let add_bytes = expanded_bytes.saturating_add(per_copy_bytes.saturating_mul(repeat_count));
        let add_spans = total_word_spans.saturating_add(words.len().saturating_mul(repeat_count));
        if add_lines > MAX_LRC_TOTAL_LINES
            || add_bytes > MAX_LRC_EXPANDED_BYTES
            || add_spans > MAX_LRC_TOTAL_WORD_SPANS
        {
            if strict_limits {
                return Err("歌词展开后超出安全内存上限（行数、字数或逐字标签过多）".into());
            }
            break;
        }
        expanded_bytes = add_bytes;
        total_word_spans = add_spans;

        let origin = timestamps[0];
        for ts in timestamps {
            let shifted_words = if words.is_empty() {
                Vec::new()
            } else {
                // If the line had multiple leading timestamps, shift relative word timings
                let base_shift = ts as i64 - origin as i64;
                if base_shift != 0 {
                    words
                        .iter()
                        .map(|w| WordSpan {
                            start_ms: (w.start_ms as i64 + base_shift).max(0) as u64,
                            ..w.clone()
                        })
                        .collect()
                } else {
                    words.clone()
                }
            };
            raw_entries.push((ts, plain_text.clone(), shifted_words));
        }
    }

    if raw_entries.is_empty() && !plain_lines.is_empty() {
        result.lyric_type = Some(LyricType::Plain);
        result.lines = plain_lines
            .into_iter()
            .enumerate()
            .map(|(i, text)| LyricLine {
                index: i,
                start_ms: 0,
                duration_ms: None,
                text,
                words: Vec::new(),
                translation: None,
                romaji: None,
                rubies: Vec::new(),
                ruby_status: RubyValidationStatus::None,
            })
            .collect();
        return Ok(result);
    }

    if !plain_lines.is_empty() {
        result.untimed_lines = plain_lines;
    }

    // Sort by timestamp (stable sort preserves original order for dual-line translations)
    raw_entries.sort_by_key(|(ts, _, _)| *ts);

    // Detect whether this file is a dual-line bilingual LRC (non-zero timestamps also appear in
    // paired lines) AND whether `00:00.000` itself has an exact pair (count == 2), so genuine
    // bilingual first lines at `00:00.000` merge cleanly without breaking all-zero pseudo-LRC
    // or multi-line `[00:00]` credit headers.
    let zero_count = raw_entries.iter().take_while(|(ts, _, _)| *ts == 0).count();
    let has_nonzero_bilingual_pair = raw_entries.windows(2).any(|w| {
        w[0].0 > 0
            && w[0].0 == w[1].0
            && !w[0].1.is_empty()
            && !w[1].1.is_empty()
            && w[1].2.is_empty()
    });
    let allow_zero_bilingual_pair = zero_count == 2 && has_nonzero_bilingual_pair;

    // Merge dual-line translations if two consecutive lines have identical timestamps
    // and the second line has no word spans (common in imported dual-language `.lrc` files).
    let mut lines: Vec<LyricLine> = Vec::new();
    for (ts, text, words) in raw_entries {
        if let Some(prev) = lines.last_mut() {
            if prev.start_ms == ts
                && (ts != 0 || allow_zero_bilingual_pair)
                && prev.translation.is_none()
                && !prev.text.is_empty()
                && !text.is_empty()
                && words.is_empty()
            {
                prev.translation = Some(text);
                continue;
            }
        }
        let duration_ms = words.last().map(|last| {
            let end = last.start_ms.saturating_add(last.duration_ms);
            end.saturating_sub(ts)
        });
        lines.push(LyricLine {
            index: 0,
            start_ms: ts,
            duration_ms,
            text,
            words,
            translation: None,
            romaji: None,
            rubies: Vec::new(),
            ruby_status: RubyValidationStatus::None,
        });
    }

    // Fill missing line durations using the next line's start_ms
    for i in 0..lines.len() {
        lines[i].index = i;
        if lines[i].duration_ms.is_none() {
            if let Some(next) = lines.get(i + 1) {
                lines[i].duration_ms = Some(next.start_ms.saturating_sub(lines[i].start_ms));
            }
        }
        // Fix last word duration if it was 0 and we know next line start
        let next_start = lines.get(i + 1).map(|n| n.start_ms);
        if let Some(last_w) = lines[i].words.last_mut() {
            if last_w.duration_ms == 0 {
                if let Some(ns) = next_start {
                    last_w.duration_ms = ns.saturating_sub(last_w.start_ms).min(4000);
                } else {
                    last_w.duration_ms = 500;
                }
            }
        }
        if let Some(last) = lines[i].words.last() {
            let end = last.start_ms.saturating_add(last.duration_ms);
            lines[i].duration_ms = Some(end.saturating_sub(lines[i].start_ms));
        }
    }

    result.lyric_type = Some(if any_verbatim {
        LyricType::Verbatim
    } else {
        LyricType::Line
    });
    result.lines = lines;
    Ok(result)
}

fn parse_elrc_body(body: &str, word_re: &Regex, line_ms: u64) -> (String, Vec<WordSpan>) {
    let matches: Vec<_> = word_re.find_iter(body).collect();
    if matches.is_empty() {
        return (body.trim().to_string(), Vec::new());
    }

    let mut plain = String::new();
    let mut words: Vec<WordSpan> = Vec::new();
    let mut char_cursor = 0usize;

    // Optional text before first `<...>` tag
    if matches[0].start() > 0 {
        let prefix = &body[..matches[0].start()];
        if !prefix.is_empty() {
            let count = prefix.chars().count();
            let first = matches[0];
            let until = parse_timestamp_str(&body[first.start()+1..first.end()-1]).unwrap_or(line_ms);
            words.push(WordSpan {
                start_ms: line_ms, duration_ms: until.saturating_sub(line_ms),
                text: prefix.to_string(), char_start: 0, char_end: count,
            });
            plain.push_str(prefix);
            char_cursor += count;
        }
    }

    for i in 0..matches.len() {
        let m = matches[i];
        let tag_inner = &body[m.start() + 1..m.end() - 1];
        let start_ms = match parse_timestamp_str(tag_inner) {
            Some(v) => v,
            None => continue,
        };
        let seg_start = m.end();
        let seg_end = matches.get(i + 1).map(|nm| nm.start()).unwrap_or(body.len());
        let seg_text = &body[seg_start..seg_end];

        if seg_text.is_empty() {
            // Trailing end-marker tag `<mm:ss.xxx>`: sets previous word's exact duration
            if let Some(prev) = words.last_mut() {
                if start_ms >= prev.start_ms {
                    prev.duration_ms = start_ms - prev.start_ms;
                }
            }
            continue;
        }

        // Compute duration from next tag if present
        let next_ms = matches
            .get(i + 1)
            .and_then(|nm| parse_timestamp_str(&body[nm.start() + 1..nm.end() - 1]));
        let duration_ms = next_ms
            .map(|n| n.saturating_sub(start_ms))
            .unwrap_or(0);

        let char_len = seg_text.chars().count();
        words.push(WordSpan {
            start_ms,
            duration_ms,
            text: seg_text.to_string(),
            char_start: char_cursor,
            char_end: char_cursor + char_len,
        });
        plain.push_str(seg_text);
        char_cursor += char_len;
    }

    (plain, words)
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

/// Serialize `LyricLine`s into standard LRC or Enhanced LRC (when word spans exist).
pub fn serialize_elrc(meta: &SongMeta, lines: &[LyricLine]) -> String {
    let sanitize_tag = |s: &str| s.replace(['\r', '\n'], " ");
    let mut out = String::new();
    if !meta.title.is_empty() {
        out.push_str(&format!("[ti:{}]\n", sanitize_tag(&meta.title)));
    }
    if !meta.artist.is_empty() {
        out.push_str(&format!("[ar:{}]\n", sanitize_tag(&meta.artist)));
    }
    if !meta.album.is_empty() {
        out.push_str(&format!("[al:{}]\n", sanitize_tag(&meta.album)));
    }
    if !meta.source.is_empty() {
        out.push_str(&format!("[by:{}]\n", sanitize_tag(&meta.source)));
    }
    if let Some(offset) = meta.embedded_offset_ms {
        out.push_str(&format!("[offset:{offset}]\n"));
    }

    for line in lines {
        if meta.lyric_type == LyricType::Plain && line.start_ms == 0 && line.words.is_empty() {
            out.push_str(&line.text);
            out.push('\n');
            continue;
        }
        out.push('[');
        out.push_str(&format_timestamp_ms(line.start_ms));
        out.push(']');
        if !line.words.is_empty() {
            for (i,w) in line.words.iter().enumerate() {
                if i > 0 {
                    let prev = &line.words[i-1];
                    let end = prev.start_ms.saturating_add(prev.duration_ms);
                    if end < w.start_ms {
                        out.push_str(&format!("<{}>",format_timestamp_ms(end)));
                    }
                }
                out.push('<');
                out.push_str(&format_timestamp_ms(w.start_ms));
                out.push('>');
                out.push_str(&w.text);
            }
            if let Some(last) = line.words.last() {
                let end_ms = last.start_ms.saturating_add(last.duration_ms);
                out.push('<');
                out.push_str(&format_timestamp_ms(end_ms));
                out.push('>');
            }
        } else {
            out.push_str(&line.text);
        }
        out.push('\n');
    }

    out
}

/// Serialize a clean line-level companion `.lrc` (`trans.lrc` or `roma.lrc`) —
/// free of inline `<...>` word tags so AI tools can edit/translate without corrupting verbatim timings!
pub fn serialize_companion_lrc<F>(header_comment: &str, lines: &[LyricLine], extract: F) -> String
where
    F: Fn(&LyricLine) -> Option<&str>,
{
    let mut out = String::new();
    if !header_comment.is_empty() {
        for cline in header_comment.lines() {
            out.push_str("# ");
            out.push_str(cline);
            out.push('\n');
        }
    }
    for line in lines {
        if let Some(val) = extract(line) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                out.push('[');
                out.push_str(&format_timestamp_ms(line.start_ms));
                out.push(']');
                out.push_str(trimmed);
                out.push('\n');
            }
        }
    }
    out
}

/// Parse a simple `[mm:ss.xx]text` companion file into `(timestamp_ms, text)` pairs.
pub fn parse_companion_lrc(input: &str) -> Vec<(u64, String)> {
    parse_companion_lrc_inner(input, false).unwrap_or_default()
}

/// Bounded companion parser that rejects pathological multi-timestamp / oversized inputs.
pub fn parse_companion_lrc_checked(input: &str) -> Result<Vec<(u64, String)>, String> {
    parse_companion_lrc_inner(input, true)
}

/// Parse a companion file and map its own `[offset:ms]` into the primary lyric's timestamp space.
pub fn parse_companion_lrc_for_target(
    input: &str,
    target_offset: Option<i64>,
) -> Result<Vec<(u64, String)>, String> {
    let companion_offset = extract_lrc_offset_ms(input);
    let pairs = parse_companion_lrc_checked(input)?;
    Ok(map_companion_pairs_offset(pairs, companion_offset, target_offset))
}

fn parse_companion_lrc_inner(input: &str, strict_limits: bool) -> Result<Vec<(u64, String)>, String> {
    static TS_RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"^\[(\d{1,3}:\d{2}(?:[.:]\d{1,3})?)\]").unwrap());
    if input.len() > MAX_LYRIC_FILE_BYTES {
        if strict_limits {
            return Err("附属歌词文件超出 4 MiB 上限".into());
        }
        return Ok(Vec::new());
    }
    let input = input.trim_start_matches('\u{feff}');
    let ts_re = &*TS_RE;
    let mut pairs = Vec::new();
    let mut expanded_bytes: usize = 0;
    for raw in input.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || is_netease_json_meta_line(line) {
            continue;
        }
        if line.len() > MAX_LRC_LINE_BYTES {
            if strict_limits {
                return Err(format!(
                    "附属文件单行长度超出上限（{} > {} 字节）",
                    line.len(),
                    MAX_LRC_LINE_BYTES
                ));
            }
            continue;
        }
        let mut rest = line;
        let mut times = Vec::new();
        while let Some(caps) = ts_re.captures(rest) {
            if times.len() >= MAX_LRC_TIMESTAMPS_PER_LINE {
                if strict_limits {
                    return Err(format!(
                        "附属文件单行时间戳数量超出上限（最多 {} 个）",
                        MAX_LRC_TIMESTAMPS_PER_LINE
                    ));
                }
                break;
            }
            if let Some(ms) = parse_timestamp_str(&caps[1]) { times.push(ms); }
            rest = &rest[caps.get(0).unwrap().end()..];
        }
        let text = rest.trim();
        if !text.is_empty() && !times.is_empty() {
            let add_bytes = expanded_bytes.saturating_add(text.len().saturating_mul(times.len()));
            let add_lines = pairs.len().saturating_add(times.len());
            if add_bytes > MAX_LRC_EXPANDED_BYTES || add_lines > MAX_LRC_TOTAL_LINES {
                if strict_limits {
                    return Err("附属歌词展开后超出安全内存上限".into());
                }
                break;
            }
            expanded_bytes = add_bytes;
            pairs.extend(times.into_iter().map(|ms| (ms, text.to_owned())));
        }
    }
    Ok(pairs)
}

// Reserve exact matches before looking at neighboring timestamps. Equal distances
// prefer the earlier input row, including duplicate timestamps.
fn match_rows(
    lines: &[LyricLine],
    pairs: &[(u64, String)],
    skip_fuzzy: impl Fn(&LyricLine) -> bool,
) -> Vec<Option<usize>> {
    let mut by_time: BTreeMap<u64, VecDeque<usize>> = BTreeMap::new();
    for (i, (ts, _)) in pairs.iter().enumerate() {
        by_time.entry(*ts).or_default().push_back(i);
    }
    let mut result = vec![None; lines.len()];
    for exact in [true, false] {
        for (row, line) in lines.iter().enumerate() {
            if result[row].is_some() || line.text.trim().is_empty() || (!exact && skip_fuzzy(line))
            {
                continue;
            }
            let t = line.start_ms;
            let timestamp = if exact {
                Some(t)
            } else {
                by_time
                    .range(..=t)
                    .next_back()
                    .into_iter()
                    .chain(by_time.range(t..).next())
                    .min_by_key(|(ts, queue)| (t.abs_diff(**ts), queue[0]))
                    .map(|(&ts, _)| ts)
                    .filter(|ts| t.abs_diff(*ts) <= 150)
            };
            if let Some(ts) = timestamp {
                if let Some(queue) = by_time.get_mut(&ts) {
                    result[row] = queue.pop_front();
                    if queue.is_empty() {
                        by_time.remove(&ts);
                    }
                }
            }
        }
    }
    result
}

pub fn merge_companion_lines(
    lines: &mut [LyricLine],
    pairs: &[(u64, String)],
    is_translation: bool,
) -> usize {
    let matches = match_rows(lines, pairs, |line| {
        if is_translation {
            line.translation.is_some()
        } else {
            line.romaji.is_some()
        }
    });
    let mut count = 0;
    for (line, index) in lines.iter_mut().zip(matches) {
        if let Some(i) = index {
            let field = if is_translation {
                &mut line.translation
            } else {
                &mut line.romaji
            };
            *field = Some(pairs[i].1.clone());
            count += 1;
        }
    }
    count
}

#[path = "lrc_ruby.rs"]
mod lrc_ruby;
pub use lrc_ruby::*;

#[cfg(test)]
#[path = "lrc_tests.rs"]
mod tests;

#[test]
fn repeated_companions_and_elrc_boundaries() {
    assert_eq!(parse_companion_lrc("[00:01][00:03]word"), vec![(1000,"word".into()),(3000,"word".into())]);
    let lines = parse_lrc("[00:00]one\n[00:00]two\n[00:01]前<00:02>後<00:03>\n[00:04]<00:07>tail").lines;
    assert_eq!(lines.len(),4);
    assert_eq!(lines[2].words[0].text,"前");
    assert_eq!(lines[3].words[0].start_ms,7000);
    assert_eq!(lines[3].duration_ms,Some(3500));
}
