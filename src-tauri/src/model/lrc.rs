use std::collections::HashMap;

use regex::Regex;

use super::{LyricLine, LyricType, RubySpan, RubyValidationStatus, SongMeta, WordSpan};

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

#[derive(Debug, Default)]
pub struct ParsedLrc {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub by: Option<String>,
    pub offset_ms: i64,
    pub lyric_type: Option<LyricType>,
    pub lines: Vec<LyricLine>,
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

/// Parse Enhanced LRC (`[mm:ss.xx]<mm:ss.xxx>word...`) or standard LRC (`[mm:ss.xx]line`)
/// or plain text lyrics into a normalized `ParsedLrc`.
pub fn parse_lrc(input: &str) -> ParsedLrc {
    let input = input.trim_start_matches('\u{feff}');
    let ts_re = Regex::new(r"\[(\d{1,3}:\d{2}(?:[.:]\d{1,3})?)\]").unwrap();
    let word_re = Regex::new(r"<(\d{1,3}:\d{2}(?:[.:]\d{1,3})?)>").unwrap();
    let tag_re = Regex::new(r"^\[(ti|ar|al|by|offset):(.*)\]$").unwrap();

    let mut result = ParsedLrc::default();
    let mut raw_entries: Vec<(u64, String, Vec<WordSpan>)> = Vec::new();
    let mut plain_lines: Vec<String> = Vec::new();
    let mut any_verbatim = false;

    for raw_line in input.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || is_netease_json_meta_line(line) {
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
                    if let Ok(off) = val.parse::<i64>() {
                        result.offset_ms = off;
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
            plain_lines.push(line.to_string());
            continue;
        }

        let body = &line[content_start..];
        let (plain_text, words) = parse_elrc_body(body, &word_re);
        if !words.is_empty() {
            any_verbatim = true;
        }

        for ts in timestamps {
            let shifted_words = if words.is_empty() {
                Vec::new()
            } else {
                // If the line had multiple leading timestamps, shift relative word timings
                let base_shift = ts as i64 - words[0].start_ms as i64;
                if base_shift.abs() > 2000 {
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
        return result;
    }

    // Sort by timestamp (stable sort preserves original order for dual-line translations)
    raw_entries.sort_by_key(|(ts, _, _)| *ts);

    // Merge dual-line translations if two consecutive lines have identical timestamps
    // and the second line has no word spans (common in imported dual-language `.lrc` files).
    let mut lines: Vec<LyricLine> = Vec::new();
    for (ts, text, words) in raw_entries {
        if let Some(prev) = lines.last_mut() {
            if prev.start_ms == ts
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
    }

    result.lyric_type = Some(if any_verbatim {
        LyricType::Verbatim
    } else {
        LyricType::Line
    });
    result.lines = lines;
    result
}

fn parse_elrc_body(body: &str, word_re: &Regex) -> (String, Vec<WordSpan>) {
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
    let mut out = String::new();
    if !meta.title.is_empty() {
        out.push_str(&format!("[ti:{}]\n", meta.title));
    }
    if !meta.artist.is_empty() {
        out.push_str(&format!("[ar:{}]\n", meta.artist));
    }
    if !meta.album.is_empty() {
        out.push_str(&format!("[al:{}]\n", meta.album));
    }
    if !meta.source.is_empty() {
        out.push_str(&format!("[by:{}]\n", meta.source));
    }
    if meta.offset_ms != 0 {
        out.push_str(&format!("[offset:{}]\n", meta.offset_ms));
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
            for w in &line.words {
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
    let input = input.trim_start_matches('\u{feff}');
    let ts_re = Regex::new(r"^\[(\d{1,3}:\d{2}(?:[.:]\d{1,3})?)\](.*)$").unwrap();
    let mut pairs = Vec::new();
    for raw in input.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || is_netease_json_meta_line(line) {
            continue;
        }
        if let Some(caps) = ts_re.captures(line) {
            if let Some(ms) = parse_timestamp_str(&caps[1]) {
                let text = caps[2].trim();
                if !text.is_empty() {
                    pairs.push((ms, text.to_string()));
                }
            }
        }
    }
    pairs
}

/// Merge companion line-level translations or romaji onto `LyricLine`s by nearest timestamp
/// (within 150ms tolerance, preferring exact match).
pub fn merge_companion_lines(lines: &mut [LyricLine], pairs: &[(u64, String)], is_translation: bool) {
    // First pass: exact ms matches
    let mut used = vec![false; pairs.len()];
    let mut exact_map: HashMap<u64, Vec<usize>> = HashMap::new();
    for (idx, (ts, _)) in pairs.iter().enumerate() {
        exact_map.entry(*ts).or_default().push(idx);
    }

    for line in lines.iter_mut() {
        if let Some(idxs) = exact_map.get_mut(&line.start_ms) {
            if let Some(p_idx) = idxs.iter().copied().find(|&i| !used[i]) {
                used[p_idx] = true;
                if is_translation {
                    line.translation = Some(pairs[p_idx].1.clone());
                } else {
                    line.romaji = Some(pairs[p_idx].1.clone());
                }
            }
        }
    }

    // Second pass: fuzzy within 150ms for lines still missing
    for line in lines.iter_mut() {
        let already = if is_translation {
            line.translation.is_some()
        } else {
            line.romaji.is_some()
        };
        if already {
            continue;
        }
        let mut best: Option<(usize, u64)> = None;
        for (idx, (ts, _)) in pairs.iter().enumerate() {
            if used[idx] {
                continue;
            }
            let diff = line.start_ms.abs_diff(*ts);
            if diff <= 150 && best.map_or(true, |(_, d)| diff < d) {
                best = Some((idx, diff));
            }
        }
        if let Some((idx, _)) = best {
            used[idx] = true;
            if is_translation {
                line.translation = Some(pairs[idx].1.clone());
            } else {
                line.romaji = Some(pairs[idx].1.clone());
            }
        }
    }
}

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
            // Find matching `}`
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
                // Treat literal `{` if not a `{base|reading}` tag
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
                    // Safe edge-whitespace normalization: shift ruby indices by exact leading char diff
                    let lead_line = line.text.chars().take_while(|c| c.is_whitespace()).count();
                    let lead_rec = reconstructed.chars().take_while(|c| c.is_whitespace()).count();
                    let line_chars: Vec<char> = line.text.chars().collect();
                    let mut ok = true;
                    for r in &mut rubies {
                        let new_start = (r.char_start as isize - lead_rec as isize + lead_line as isize) as usize;
                        let new_end = (r.char_end as isize - lead_rec as isize + lead_line as isize) as usize;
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
                    // Strict rejection: NEVER apply shifted indices!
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_elrc_roundtrip() {
        let meta = SongMeta {
            title: "夜に駆ける".into(),
            artist: "YOASOBI".into(),
            album: "".into(),
            duration_ms: 261000,
            source: "qqmusic-qrc".into(),
            source_id: Some("123".into()),
            offset_ms: 0,
            lyric_type: LyricType::Verbatim,
            folder_name: "YOASOBI - 夜に駆ける".into(),
            song_number: None,
            updated_at: "2026-01-01".into(),
            cover_url: None,
        };
        let input = "[00:01.200]<00:01.200>沈<00:01.450>む<00:01.600>よう<00:01.950>に<00:02.100>\n";
        let parsed = parse_lrc(input);
        assert_eq!(parsed.lyric_type, Some(LyricType::Verbatim));
        assert_eq!(parsed.lines.len(), 1);
        assert_eq!(parsed.lines[0].text, "沈むように");
        assert_eq!(parsed.lines[0].words.len(), 4);
        assert_eq!(parsed.lines[0].words[0].text, "沈");
        assert_eq!(parsed.lines[0].words[0].start_ms, 1200);
        assert_eq!(parsed.lines[0].words[0].duration_ms, 250);
        assert_eq!(parsed.lines[0].words[3].text, "に");
        assert_eq!(parsed.lines[0].words[3].duration_ms, 150);

        let serialized = serialize_elrc(&meta, &parsed.lines);
        let reparsed = parse_lrc(&serialized);
        assert_eq!(reparsed.lines[0].text, parsed.lines[0].text);
        assert_eq!(reparsed.lines[0].words, parsed.lines[0].words);
    }

    #[test]
    fn test_ruby_strict_verification_blocks_misalignment() {
        let mut lines = vec![LyricLine {
            index: 0,
            start_ms: 1200,
            duration_ms: Some(2000),
            text: "沈むように溶けてゆくように".into(),
            words: vec![],
            translation: None,
            romaji: None,
            rubies: vec![],
            ruby_status: RubyValidationStatus::None,
        }];

        // Valid ruby.lrc
        let good_ruby = "[00:01.200]{沈|しず}むように{溶|と}けてゆくように\n";
        apply_ruby_lrc_strict(&mut lines, good_ruby);
        assert_eq!(lines[0].ruby_status, RubyValidationStatus::Verified);
        assert_eq!(lines[0].rubies.len(), 2);
        assert_eq!(lines[0].rubies[0].base, "沈");
        assert_eq!(lines[0].rubies[0].char_start, 0);
        assert_eq!(lines[0].rubies[0].char_end, 1);
        assert_eq!(lines[0].rubies[1].base, "溶");
        assert_eq!(lines[0].rubies[1].char_start, 5);
        assert_eq!(lines[0].rubies[1].char_end, 6);

        // Corrupted ruby.lrc (deleted a character `む`): MUST reject, zero misaligned rubies!
        let bad_ruby = "[00:01.200]{沈|しず}ように{溶|と}けてゆくように\n";
        apply_ruby_lrc_strict(&mut lines, bad_ruby);
        assert!(lines[0].rubies.is_empty());
        assert!(matches!(
            lines[0].ruby_status,
            RubyValidationStatus::Mismatch { .. }
        ));
    }

    #[test]
    fn test_empty_spacer_line_within_150ms_never_steals_ruby() {
        let mut lines = vec![
            LyricLine {
                index: 0,
                start_ms: 29_980,
                duration_ms: Some(119),
                text: "".into(),
                words: vec![],
                translation: None,
                romaji: None,
                rubies: vec![],
                ruby_status: RubyValidationStatus::None,
            },
            LyricLine {
                index: 1,
                start_ms: 30_099,
                duration_ms: Some(2500),
                text: "実際自分は死んでもよくて".into(),
                words: vec![],
                translation: None,
                romaji: None,
                rubies: vec![],
                ruby_status: RubyValidationStatus::None,
            },
        ];

        let ruby = "[00:30.099]{実際|じっさい}{自分|じぶん}は{死|し}んでもよくて\n";
        apply_ruby_lrc_strict(&mut lines, ruby);
        assert_eq!(lines[0].ruby_status, RubyValidationStatus::None);
        assert_eq!(lines[1].ruby_status, RubyValidationStatus::Verified);
        assert_eq!(lines[1].rubies.len(), 3);
    }

    #[test]
    fn test_netease_json_credits_and_zero_timestamp_rejected() {
        // Case 1: NetEase JSON credits-only response (`夜梟しみたいに。`)
        let json_only = r#"{"t":-1,"c":[{"tx":"作詞: "},{"tx":"アメリカ民謡研究会"}]}
{"t":-1,"c":[{"tx":"作曲: "},{"tx":"アメリカ民謡研究会"}]}"#;
        let parsed1 = parse_lrc(json_only);
        assert!(parsed1.lines.is_empty(), "NetEase JSON credit lines must be stripped");

        // Case 2: NetEase JSON credit + unsynced 00:00 plain lines (`インドア系ならトラックメイカー`)
        let unsynced = r#"{"c":[{"tx":"编曲: "},{"tx":"Veylak","li":"http://p1.music.126.net/a.jpg"}]}
マイハウス is 段ボール
NEWハウス エレクトロハウス
トラックドライバー 通勤ラッシュ"#;
        let parsed2 = parse_lrc(unsynced);
        assert_eq!(parsed2.lines.len(), 3);
        assert_eq!(parsed2.lines[0].text, "マイハウス is 段ボール");
        assert_eq!(
            classify_lyric_quality(&parsed2.lines, parsed2.lyric_type.unwrap_or(LyricType::Plain)),
            LyricQualityIssue::UnsyncedZeroTimestamps
        );
        assert!(!has_valid_timeline(&parsed2.lines));

        // Case 3: Timestamped credits-only lyrics (`作词 / 作曲 / 编曲` with non-zero timestamps)
        let credits_only = "[00:00.00]作词 : アメリカ民謡研究会\n[00:02.00]作曲 : アメリカ民謡研究会\n[00:06.00]编曲 : Veylak\n";
        let parsed3 = parse_lrc(credits_only);
        assert_eq!(
            classify_lyric_quality(&parsed3.lines, parsed3.lyric_type.unwrap_or(LyricType::Line)),
            LyricQualityIssue::CreditsOnly
        );
        assert!(!has_valid_timeline(&parsed3.lines));
    }
}
