use regex::Regex;

use crate::model::lrc::{
    extract_lrc_offset_ms, format_timestamp_ms, map_companion_pairs_offset, parse_timestamp_str,
    MAX_LRC_EXPANDED_BYTES, MAX_LRC_LINE_BYTES, MAX_LRC_TIMESTAMPS_PER_LINE, MAX_LRC_TOTAL_LINES,
    MAX_LYRIC_FILE_BYTES,
};
use crate::model::{LyricLine, RubySpan, RubyValidationStatus};

/// Serialize verified `RubySpan`s into the human & AI friendly `ruby.lrc` format:
/// `[00:01.200]{沈|しず}むように{溶|と}けてゆくように`
pub fn serialize_ruby_lrc(lines: &[LyricLine]) -> String {
    let mut out = String::from(
        "# LrcStudio 日语汉字注音文件 (可人工或交由 AI 修改)\n\
         # 格式：{汉字|读音}，例如 {明日|あした} 或 {宇宙|そら}\n\
         # 重要：请仅修改 | 后的假名读音，不要增删或修改原文汉字与假名；加载时会逐字严格校验，绝不标错字符。\n",
    );

    for line in lines {
        if line.text.trim().is_empty() {
            continue;
        }
        out.push('[');
        out.push_str(&format_timestamp_ms(line.start_ms));
        out.push(']');
        out.push_str(&render_inline_ruby(&line.text, &line.rubies));
        out.push('\n');
    }
    out
}

pub fn render_inline_ruby(text: &str, rubies: &[RubySpan]) -> String {
    if rubies.is_empty() {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut sorted = rubies.to_vec();
    sorted.sort_by_key(|r| r.char_start);

    let mut out = String::new();
    let mut cursor = 0usize;
    for r in sorted {
        if r.char_start < cursor || r.char_end > chars.len() || r.char_start >= r.char_end {
            continue;
        }
        if r.char_start > cursor {
            for c in &chars[cursor..r.char_start] {
                out.push(*c);
            }
        }
        out.push('{');
        for c in &chars[r.char_start..r.char_end] {
            out.push(*c);
        }
        out.push('|');
        out.push_str(&r.reading);
        out.push('}');
        cursor = r.char_end;
    }
    if cursor < chars.len() {
        for c in &chars[cursor..] {
            out.push(*c);
        }
    }
    out
}

/// Parse a single inline ruby expression `{base|reading}` into plain text + exact `RubySpan`s.
pub fn parse_inline_ruby_expr(expr: &str) -> Result<(String, Vec<RubySpan>), String> {
    let mut plain = String::new();
    let mut rubies = Vec::new();
    let chars: Vec<char> = expr.chars().collect();
    let mut i = 0usize;
    let mut plain_char_idx = 0usize;

    while i < chars.len() {
        if chars[i] == '{' {
            let start = i + 1;
            let mut pipe_pos = None;
            let mut end_pos = None;
            let mut j = start;
            while j < chars.len() {
                if chars[j] == '|' && pipe_pos.is_none() {
                    pipe_pos = Some(j);
                } else if chars[j] == '}' {
                    end_pos = Some(j);
                    break;
                } else if chars[j] == '{' {
                    return Err("嵌套或未闭合的 `{` 标记".to_string());
                }
                j += 1;
            }
            if let (Some(p), Some(e)) = (pipe_pos, end_pos) {
                let base: String = chars[start..p].iter().collect();
                let reading: String = chars[p + 1..e].iter().collect();
                let base_len = base.chars().count();
                if base_len == 0 {
                    return Err("发现空的注音基底 `{|...}`".to_string());
                }
                let reading_trimmed = reading.trim().to_string();
                if !reading_trimmed.is_empty() {
                    rubies.push(RubySpan {
                        char_start: plain_char_idx,
                        char_end: plain_char_idx + base_len,
                        base: base.clone(),
                        reading: reading_trimmed,
                    });
                }
                plain.push_str(&base);
                plain_char_idx += base_len;
                i = e + 1;
            } else {
                plain.push(chars[i]);
                plain_char_idx += 1;
                i += 1;
            }
        } else {
            plain.push(chars[i]);
            plain_char_idx += 1;
            i += 1;
        }
    }

    Ok((plain, rubies))
}

/// Parse `[mm:ss.xxx]...` pairs for `ruby.lrc` (supporting multiple leading timestamps per line)
/// WITHOUT trimming leading/trailing spaces of the lyric body (preserving exact Unicode character
/// positions for verbatim lines).
pub(crate) fn parse_ruby_companion_lrc(input: &str) -> Vec<(u64, String)> {
    parse_ruby_companion_lrc_inner(input, false).unwrap_or_default()
}

pub(crate) fn parse_ruby_companion_lrc_checked(input: &str) -> Result<Vec<(u64, String)>, String> {
    parse_ruby_companion_lrc_inner(input, true)
}

fn parse_ruby_companion_lrc_inner(
    input: &str,
    strict_limits: bool,
) -> Result<Vec<(u64, String)>, String> {
    static LEADING_TS_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"^\[(\d{1,12}:\d{2}(?:[.:]\d{1,3})?)\]").unwrap()
    });
    if input.len() > MAX_LYRIC_FILE_BYTES {
        if strict_limits {
            return Err("注音文件超出 4 MiB 上限".into());
        }
        return Ok(Vec::new());
    }
    let input = input.trim_start_matches('\u{feff}');
    let mut pairs = Vec::new();
    let mut expanded_bytes: usize = 0;
    for raw in input.lines() {
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if line.len() > MAX_LRC_LINE_BYTES {
            if strict_limits {
                return Err(format!(
                    "注音单行长度超出上限（{} > {} 字节）",
                    line.len(),
                    MAX_LRC_LINE_BYTES
                ));
            }
            continue;
        }
        let mut rest = line.trim_start();
        let mut timestamps = Vec::new();
        while let Some(caps) = LEADING_TS_RE.captures(rest) {
            if timestamps.len() >= MAX_LRC_TIMESTAMPS_PER_LINE {
                if strict_limits {
                    return Err(format!(
                        "注音单行时间戳数量超出上限（最多 {} 个）",
                        MAX_LRC_TIMESTAMPS_PER_LINE
                    ));
                }
                break;
            }
            let Some(ms) = parse_timestamp_str(&caps[1]) else {
                if strict_limits { return Err("注音时间戳超出安全范围".into()); }
                break;
            };
            timestamps.push(ms);
            rest = &rest[caps.get(0).unwrap().end()..];
        }
        if !timestamps.is_empty() {
            let add_bytes =
                expanded_bytes.saturating_add(rest.len().saturating_mul(timestamps.len()));
            let add_lines = pairs.len().saturating_add(timestamps.len());
            if add_bytes > MAX_LRC_EXPANDED_BYTES || add_lines > MAX_LRC_TOTAL_LINES {
                if strict_limits {
                    return Err("注音文件展开后超出安全内存上限".into());
                }
                break;
            }
            expanded_bytes = add_bytes;
            for ms in timestamps {
                pairs.push((ms, rest.to_string()));
            }
        }
    }
    Ok(pairs)
}

/// Update ONLY `line_index`'s entry inside an existing `ruby.lrc`, preserving all other lines
/// (including lines currently in `Mismatch` state so single-line fixes never erase unrelated drafts).
pub fn patch_single_line_ruby_lrc(
    existing_ruby_lrc: Option<&str>,
    lines: &[LyricLine],
    line_index: usize,
) -> String {
    static LEADING_TS_RE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"^\[(\d{1,12}:\d{2}(?:[.:]\d{1,3})?)\]").unwrap()
    });
    let Some(existing) = existing_ruby_lrc.filter(|s| !s.trim().is_empty()) else {
        return serialize_ruby_lrc(lines);
    };
    let Some(target) = lines.get(line_index) else {
        return serialize_ruby_lrc(lines);
    };
    let rendered = format!(
        "[{}]{}",
        format_timestamp_ms(target.start_ms),
        render_inline_ruby(&target.text, &target.rubies)
    );
    let pairs = parse_ruby_companion_lrc(existing);
    let matched = super::match_rows(lines, &pairs, |_| false);
    let target_pair_idx = matched.get(line_index).copied().flatten();

    let clean_existing = existing.trim_start_matches('\u{feff}');
    let mut out_lines: Vec<String> = Vec::new();
    let mut pair_cursor = 0usize;
    let mut inserted = false;

    for raw in clean_existing.lines() {
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            out_lines.push(line.to_string());
            continue;
        }
        let mut rest = line.trim_start();
        let mut tags: Vec<(String, u64)> = Vec::new();
        while let Some(caps) = LEADING_TS_RE.captures(rest) {
            let Some(ms) = parse_timestamp_str(&caps[1]) else {
                break;
            };
            let full = caps.get(0).unwrap();
            tags.push((full.as_str().to_string(), ms));
            rest = &rest[full.end()..];
        }
        if tags.is_empty() {
            out_lines.push(line.to_string());
            continue;
        }
        if target_pair_idx.is_none()
            && !inserted
            && tags.iter().any(|(_, ms)| *ms > target.start_ms)
        {
            out_lines.push(rendered.clone());
            inserted = true;
        }
        let start_idx = pair_cursor;
        pair_cursor += tags.len();
        if let Some(hit_idx) = target_pair_idx {
            if hit_idx >= start_idx && hit_idx < pair_cursor {
                let rel = hit_idx - start_idx;
                if tags.len() == 1 {
                    out_lines.push(rendered.clone());
                } else {
                    if rel > 0 {
                        let before: String =
                            tags[..rel].iter().map(|(tag, _)| tag.as_str()).collect();
                        out_lines.push(format!("{before}{rest}"));
                    }
                    out_lines.push(rendered.clone());
                    if rel + 1 < tags.len() {
                        let after: String = tags[rel + 1..]
                            .iter()
                            .map(|(tag, _)| tag.as_str())
                            .collect();
                        out_lines.push(format!("{after}{rest}"));
                    }
                }
                inserted = true;
                continue;
            }
        }
        out_lines.push(line.to_string());
    }

    if !inserted {
        out_lines.push(rendered);
    }
    let mut out = out_lines.join("\n");
    out.push('\n');
    out
}

/// Strictly apply a `ruby.lrc` file onto `LyricLine`s.
/// **Zero-misalignment invariant**:
/// - Empty spacer lines are skipped (never steal adjacent lines' rubies!).
/// - Pass 1 binds ALL exact timestamp matches first; Pass 2 binds remaining non-empty lines
///   within 150ms tolerance.
/// - A line's ruby annotations are ONLY applied when stripping `{base|reading}` produces
///   the EXACT same Unicode scalar sequence as `line.text`!
/// - If a mismatch is detected, `line.rubies` is cleared and `line.ruby_status` becomes
///   `Mismatch { expected, actual }` so NO character is ever mis-annotated.
pub fn apply_ruby_lrc_strict(lines: &mut [LyricLine], ruby_lrc_content: &str) {
    apply_ruby_lrc_strict_with_offset(lines, ruby_lrc_content, None);
}

pub fn apply_ruby_lrc_strict_with_offset(
    lines: &mut [LyricLine],
    ruby_lrc_content: &str,
    target_offset: Option<i64>,
) {
    let ruby_offset = extract_lrc_offset_ms(ruby_lrc_content);
    let pairs = map_companion_pairs_offset(
        parse_ruby_companion_lrc(ruby_lrc_content),
        ruby_offset,
        target_offset,
    );
    let matched_pair = super::match_rows(lines, &pairs, |_| false);

    for (li, line) in lines.iter_mut().enumerate() {
        let Some(pi) = matched_pair[li] else {
            continue;
        };

        let expr = &pairs[pi].1;
        match parse_inline_ruby_expr(expr) {
            Ok((reconstructed, mut rubies)) => {
                if reconstructed == line.text {
                    line.rubies = rubies;
                    line.ruby_status = if line.rubies.is_empty() {
                        RubyValidationStatus::None
                    } else {
                        RubyValidationStatus::Verified
                    };
                } else if reconstructed.trim() == line.text.trim() {
                    let lead_line = line.text.chars().take_while(|c| c.is_whitespace()).count();
                    let lead_rec = reconstructed.chars().take_while(|c| c.is_whitespace()).count();
                    let line_chars: Vec<char> = line.text.chars().collect();
                    let mut ok = true;
                    for r in &mut rubies {
                        let shift = |i: usize| i.checked_add(lead_line)?.checked_sub(lead_rec);
                        let (Some(new_start), Some(new_end)) = (shift(r.char_start), shift(r.char_end)) else {
                            ok = false;
                            break;
                        };
                        if line_chars.get(new_start..new_end).is_some_and(|span| span.iter().copied().eq(r.base.chars()))
                        {
                            r.char_start = new_start;
                            r.char_end = new_end;
                        } else {
                            ok = false;
                            break;
                        }
                    }
                    if ok {
                        line.rubies = rubies;
                        line.ruby_status = if line.rubies.is_empty() {
                            RubyValidationStatus::None
                        } else {
                            RubyValidationStatus::Verified
                        };
                    } else {
                        line.rubies.clear();
                        line.ruby_status = RubyValidationStatus::Mismatch {
                            expected: line.text.clone(),
                            actual: reconstructed,
                        };
                    }
                } else {
                    line.rubies.clear();
                    line.ruby_status = RubyValidationStatus::Mismatch {
                        expected: line.text.clone(),
                        actual: reconstructed,
                    };
                }
            }
            Err(err) => {
                line.rubies.clear();
                line.ruby_status = RubyValidationStatus::Mismatch {
                    expected: line.text.clone(),
                    actual: format!("<语法错误: {}> {}", err, expr),
                };
            }
        }
    }
}

#[test]
fn ruby_over_trimmed_whitespace_is_a_mismatch() {
    for raw in ["{ 漢字|かんじ}", "{ 漢|かん}字"] {
        let mut lines = crate::model::lrc::parse_lrc("[00:01.000]漢字").lines;
        apply_ruby_lrc_strict(&mut lines, &format!("[00:01.000]{raw}"));
        assert!(matches!(lines[0].ruby_status, RubyValidationStatus::Mismatch { .. }));
        assert!(lines[0].rubies.is_empty());
    }
}

#[test]
fn multi_timestamp_ruby_and_single_line_patch_preserve_other_lines() {
    let pairs = parse_ruby_companion_lrc("[00:01.00][00:10.00]{漢|かん}字");
    assert_eq!(pairs.len(), 2);
    assert_eq!(pairs[0], (1000, "{漢|かん}字".to_string()));
    assert_eq!(pairs[1], (10000, "{漢|かん}字".to_string()));

    let mut lines = crate::model::lrc::parse_lrc("[00:01.000]明日\n[00:05.000]宇宙").lines;
    let existing = "# header\n[00:01.000]{明日|あす}\n[00:05.000]{古い原文|そら}\n";
    lines[0].rubies = vec![RubySpan {
        char_start: 0,
        char_end: 2,
        base: "明日".into(),
        reading: "あした".into(),
    }];
    let patched = patch_single_line_ruby_lrc(Some(existing), &lines, 0);
    assert!(patched.contains("[00:01.000]{明日|あした}"));
    // Line 1's mismatched custom draft MUST remain intact!
    assert!(patched.contains("[00:05.000]{古い原文|そら}"));

    // Duplicate timestamps on a multi-tag line preserve relative order when patching the first tag.
    let mut dup_lines = crate::model::lrc::parse_lrc("[00:01.000]明日\n[00:01.000]明日").lines;
    dup_lines[0].rubies = vec![RubySpan {
        char_start: 0,
        char_end: 2,
        base: "明日".into(),
        reading: "あした".into(),
    }];
    let dup_patched = patch_single_line_ruby_lrc(
        Some("[00:01.000][00:01.000]{明日|あす}\n"),
        &dup_lines,
        0,
    );
    let reparsed = parse_ruby_companion_lrc(&dup_patched);
    assert_eq!(
        reparsed,
        vec![
            (1000, "{明日|あした}".to_string()),
            (1000, "{明日|あす}".to_string()),
        ]
    );
}
