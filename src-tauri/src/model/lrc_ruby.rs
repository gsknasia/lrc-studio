use regex::Regex;

use crate::model::lrc::{format_timestamp_ms, parse_timestamp_str};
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

/// Parse `[mm:ss.xxx]...` pairs for `ruby.lrc` WITHOUT trimming leading/trailing spaces of the lyric body
/// (preserving exact Unicode character positions for verbatim lines).
fn parse_ruby_companion_lrc(input: &str) -> Vec<(u64, String)> {
    let input = input.trim_start_matches('\u{feff}');
    let ts_re = Regex::new(r"^\[(\d{1,3}:\d{2}(?:[.:]\d{1,3})?)\](.*)$").unwrap();
    let mut pairs = Vec::new();
    for raw in input.lines() {
        let line = raw.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(caps) = ts_re.captures(line.trim_start()) {
            if let Some(ms) = parse_timestamp_str(&caps[1]) {
                pairs.push((ms, caps[2].to_string()));
            }
        }
    }
    pairs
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
    let pairs = parse_ruby_companion_lrc(ruby_lrc_content);
    let mut used = vec![false; pairs.len()];
    let mut matched_pair: Vec<Option<usize>> = vec![None; lines.len()];

    // Pass 1: exact timestamp matches on non-empty lines first
    for (li, line) in lines.iter().enumerate() {
        if line.text.trim().is_empty() {
            continue;
        }
        if let Some((pi, _)) = pairs
            .iter()
            .enumerate()
            .find(|(idx, (ts, _))| !used[*idx] && *ts == line.start_ms)
        {
            used[pi] = true;
            matched_pair[li] = Some(pi);
        }
    }

    // Pass 2: fuzzy <= 150ms matches for remaining unmatched non-empty lines
    for (li, line) in lines.iter().enumerate() {
        if line.text.trim().is_empty() || matched_pair[li].is_some() {
            continue;
        }
        if let Some((pi, _)) = pairs
            .iter()
            .enumerate()
            .filter(|(idx, _)| !used[*idx])
            .map(|(idx, (ts, _))| (idx, line.start_ms.abs_diff(*ts)))
            .filter(|(_, d)| *d <= 150)
            .min_by_key(|(_, d)| *d)
        {
            used[pi] = true;
            matched_pair[li] = Some(pi);
        }
    }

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
                        let new_start =
                            (r.char_start as isize - lead_rec as isize + lead_line as isize)
                                as usize;
                        let new_end =
                            (r.char_end as isize - lead_rec as isize + lead_line as isize) as usize;
                        if new_end <= line_chars.len()
                            && line_chars[new_start..new_end].iter().collect::<String>() == r.base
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
