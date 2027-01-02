use std::collections::{BTreeMap, VecDeque};

use regex::Regex;

use super::{
    extract_lrc_offset_ms, format_timestamp_ms, is_netease_json_meta_line, parse_timestamp_str,
    MAX_LRC_EXPANDED_BYTES, MAX_LRC_LINE_BYTES, MAX_LRC_TIMESTAMPS_PER_LINE, MAX_LRC_TOTAL_LINES,
    MAX_LYRIC_FILE_BYTES, MAX_TIMESTAMP_MS,
};
use crate::model::LyricLine;

/// Map a timestamp from a companion file's `[offset]` coordinate space onto the primary lyric's
/// `[offset]` coordinate space (`displayed_position = wall_clock + embedded_offset`).
pub fn adjust_companion_timestamp(
    time: u64,
    companion_offset: Option<i64>,
    target_offset: Option<i64>,
) -> Option<u64> {
    let adjusted = time as i128 - companion_offset.unwrap_or_default() as i128
        + target_offset.unwrap_or_default() as i128;
    u64::try_from(adjusted)
        .ok()
        .filter(|time| *time <= MAX_TIMESTAMP_MS)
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
            adjust_companion_timestamp(ts, companion_offset, target_offset)
                .map(|mapped| (mapped, text))
        })
        .collect()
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
                out.push_str(&trimmed.replace(['\r', '\n'], " "));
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
    Ok(map_companion_pairs_offset(
        pairs,
        companion_offset,
        target_offset,
    ))
}

fn parse_companion_lrc_inner(
    input: &str,
    strict_limits: bool,
) -> Result<Vec<(u64, String)>, String> {
    static TS_RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"^\[(\d{1,12}:\d{2}(?:[.:]\d{1,3})?)\]").unwrap());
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
            if let Some(ms) = parse_timestamp_str(&caps[1]) {
                times.push(ms);
            } else if strict_limits {
                return Err("附属歌词时间戳超出安全范围".into());
            } else {
                break;
            }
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
pub(super) fn match_rows(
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
