use regex::Regex;

use super::{LyricLine, LyricType, RubyValidationStatus, SongMeta, WordSpan};

#[path = "lrc_companion.rs"]
mod lrc_companion;
#[path = "lrc_quality.rs"]
mod lrc_quality;
pub use lrc_companion::*;
pub use lrc_quality::*;
use lrc_companion::match_rows;

/// Format milliseconds as `mm:ss.xx` (hundredths of a second, standard LRC precision).
/// Uses rounding to nearest 10ms so timestamps stay clean and accurate.
pub fn format_timestamp(ms: u64) -> String {
    let total_cs = ms / 10 + u64::from(ms % 10 >= 5);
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
    let ms = min.checked_mul(60_000)?
        .checked_add(sec.checked_mul(1000)?)?
        .checked_add(frac_ms)?;
    (ms <= MAX_TIMESTAMP_MS).then_some(ms)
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

// JSON and the React timeline must represent every accepted millisecond exactly.
pub(crate) const MAX_TIMESTAMP_MS: u64 = (1u64 << 53) - 1;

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

fn valid_timeline_span(start: u64, duration: u64) -> bool {
    start.checked_add(duration).is_some_and(|end| end <= MAX_TIMESTAMP_MS)
}

/// Native QRC/YRC numbers are unbounded decimal strings on input. Reject overflow
/// rather than turning an invalid timestamp into zero and silently corrupting timing.
pub(crate) fn parse_native_timing(start: &str, duration: &str, fallback: u64, strict: bool) -> Result<(u64, u64), String> {
    let start_ms = start.parse::<u64>();
    let duration_ms = duration.parse::<u64>();
    if !strict {
        return Ok((start_ms.unwrap_or(fallback), duration_ms.unwrap_or(0)));
    }
    let start_ms = start_ms.map_err(|_| "Invalid native lyric timestamp")?;
    let duration_ms = duration_ms.map_err(|_| "Invalid native lyric duration")?;
    if !valid_timeline_span(start_ms, duration_ms) {
        return Err("Native lyric timestamp exceeds safe range".into());
    }
    Ok((start_ms, duration_ms))
}

pub(crate) fn validate_native_lyric_lines(lines: &[LyricLine]) -> Result<(), String> {
    if lines.len() > MAX_LRC_TOTAL_LINES
        || lines.iter().map(|line| line.words.len()).sum::<usize>() > MAX_LRC_TOTAL_WORD_SPANS
        || lines.iter().map(|line| line.text.len()).sum::<usize>() > MAX_LRC_EXPANDED_BYTES
        || lines.iter().any(|line| {
            !valid_timeline_span(line.start_ms, line.duration_ms.unwrap_or_default())
                || line.words.iter().any(|word| !valid_timeline_span(word.start_ms, word.duration_ms))
        })
    {
        return Err("Parsed lyric exceeds safe limits".into());
    }
    Ok(())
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
        std::sync::LazyLock::new(|| Regex::new(r"\[(\d{1,12}:\d{2}(?:[.:]\d{1,3})?)\]").unwrap());
    static WORD_RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"<(\d{1,12}:\d{2}(?:[.:]\d{1,3})?)>").unwrap());
    static TAG_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?i)^\[(ti|ar|al|by|offset|length|au|re|ve|la|total|hash|id|tool|encoder)\s*:(.*)\]$").unwrap()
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
                "ti" => { if !val.is_empty() { result.title = Some(val); } },
                "ar" => { if !val.is_empty() { result.artist = Some(val); } },
                "al" => { if !val.is_empty() { result.album = Some(val); } },
                "by" => { if !val.is_empty() { result.by = Some(val); } },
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
                    } else if strict_limits {
                        return Err("歌词时间戳超出安全范围".into());
                    } else {
                        break;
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
        if strict_limits && word_re.find_iter(body).any(|m|
            parse_timestamp_str(&body[m.start() + 1..m.end() - 1]).is_none()
        ) {
            return Err("逐字歌词时间戳超出安全范围".into());
        }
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
    if strict_limits {
        validate_native_lyric_lines(&lines)?;
    }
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
            out.push_str(&line.text.replace(['\r', '\n'], " "));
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
                out.push_str(&w.text.replace(['\r', '\n'], " "));
            }
            if let Some(last) = line.words.last() {
                let end_ms = last.start_ms.saturating_add(last.duration_ms);
                out.push('<');
                out.push_str(&format_timestamp_ms(end_ms));
                out.push('>');
            }
        } else {
            out.push_str(&line.text.replace(['\r', '\n'], " "));
        }
        out.push('\n');
    }

    out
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

#[test]
fn audit_empty_metadata_never_overrides_nonempty_tags() {
    let parsed = parse_lrc_checked("[ti:Title]\n[ti:]\n[ar: ]\n[00:01.000]test").unwrap();
    assert_eq!(parsed.title.as_deref(), Some("Title"));
    assert!(parsed.artist.is_none());
}
