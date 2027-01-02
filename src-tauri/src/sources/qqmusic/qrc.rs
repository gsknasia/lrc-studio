use regex::Regex;

use crate::model::{LyricLine, RubyValidationStatus, WordSpan};

pub fn extract_qrc_lyric_content(text: &str) -> String {
    if !text.contains("LyricContent=") {
        return text.to_string();
    }
    // Some QRC writers leave literal quotes in the lyrics. Only a quote at
    // the end of the attribute can close it, never a quote inside a word.
    if let Some(pos) = text.find("LyricContent=\"") {
        let rest = &text[pos + "LyricContent=\"".len()..];
        static END_DQ: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
            Regex::new(r#""(?:\s*/?>|\s+[A-Za-z_:][\w:.-]*\s*=\s*["']|\s*\z)"#).unwrap()
        });
        if let Some(end) = END_DQ.find(rest) {
            return unescape_xml(&rest[..end.start()]);
        }
    }
    if let Some(pos) = text.find("LyricContent='") {
        let rest = &text[pos + "LyricContent='".len()..];
        static END_SQ: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
            Regex::new(r#"'(?:\s*/?>|\s+[A-Za-z_:][\w:.-]*\s*=\s*["']|\s*\z)"#).unwrap()
        });
        if let Some(end) = END_SQ.find(rest) {
            return unescape_xml(&rest[..end.start()]);
        }
    }
    text.to_string()
}

/// Extract `[ti:...]`, `[ar:...]`, `[al:...]` metadata tags from QRC text if present.
pub fn extract_qrc_meta_tags(content: &str) -> (Option<String>, Option<String>, Option<String>) {
    let mut ti = None;
    let mut ar = None;
    let mut al = None;
    for raw in content.trim_start_matches('\u{feff}').lines() {
        let Some(tag) = raw.trim().strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
            continue;
        };
        let Some((key, value)) = tag.split_once(':') else { continue };
        let value = value.trim();
        if value.is_empty() { continue; }
        if key.eq_ignore_ascii_case("ti") {
            ti = Some(value.to_string());
        } else if key.eq_ignore_ascii_case("ar") {
            ar = Some(value.to_string());
        } else if key.eq_ignore_ascii_case("al") {
            al = Some(value.to_string());
        }
    }
    (ti, ar, al)
}

pub(super) fn unescape_xml(s: &str) -> String {
    s.replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&#34;", "\"")
        .replace("&#x22;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&#10;", "\n")
        .replace("&#13;", "")
        .replace("&amp;", "&")
}

/// Strip orphan QQ Music QRC timing artifacts such as `(14974,283)` or `<14974,283>`
/// that frequently leak into QQ's `roma` / `trans` / `lyric` payloads (e.g. English lines
/// inside K-pop songs like `Gee`), while preserving legitimate parenthesized lyrics like `(Yeah)`.
pub fn sanitize_qq_qrc_text(text: &str) -> String {
    static TIMING_PAREN_RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"\(\s*\d+\s*,\s*\d+(?:\s*,\s*\d+)?\s*\)").unwrap());
    static TIMING_ANGLE_RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"<\s*\d+\s*,\s*\d+(?:\s*,\s*\d+)?\s*>").unwrap());
    let step1 = TIMING_PAREN_RE.replace_all(text, "");
    let step2 = TIMING_ANGLE_RE.replace_all(&step1, "");
    let mut cleaned = String::with_capacity(step2.len());
    let mut prev_space = false;
    for ch in step2.trim().chars() {
        if ch.is_whitespace() {
            if !prev_space {
                cleaned.push(' ');
            }
            prev_space = true;
        } else {
            cleaned.push(ch);
            prev_space = false;
        }
    }
    cleaned
}

pub fn looks_like_qrc(content: &str) -> bool {
    static RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"(?m)^\[\d+,\d+\]").unwrap());
    RE.is_match(content)
}

pub fn parse_qrc_content_checked(content: &str) -> Result<Vec<LyricLine>, String> {
    crate::model::lrc::validate_native_lyric_input(content)?;
    let lines = parse_qrc_content_inner(content, true)?;
    crate::model::lrc::validate_native_lyric_lines(&lines)?;
    Ok(lines)
}

/// Parse QQ Music QRC content format:
/// `[line_start_ms,line_dur_ms]字(word_start_ms,word_dur_ms)词(word_start_ms,word_dur_ms)...`
pub fn parse_qrc_content(content: &str) -> Vec<LyricLine> {
    parse_qrc_content_inner(content, false).unwrap_or_default()
}

fn parse_qrc_content_inner(content: &str, strict: bool) -> Result<Vec<LyricLine>, String> {
    use crate::model::lrc::parse_native_timing;
    static LINE_RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"^\[(\d+),(\d+)\](.*)$").unwrap());
    static WORD_RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"(.*?)\((\d+),(\d+)\)").unwrap());

    let mut lines = Vec::new();
    for raw in content.lines() {
        let trimmed = raw.trim();
        let Some(caps) = LINE_RE.captures(trimmed) else {
            continue;
        };
        let (start_ms, duration_ms) = parse_native_timing(&caps[1], &caps[2], 0, strict)?;
        let body = &caps[3];

        let mut words = Vec::new();
        let mut plain = String::new();
        let mut char_cursor = 0usize;

        let mut consumed = 0;
        for wcap in WORD_RE.captures_iter(body) {
            consumed = wcap.get(0).unwrap().end();
            let seg = &wcap[1];
            let (w_start, w_dur) = parse_native_timing(&wcap[2], &wcap[3], start_ms, strict)?;
            if seg.is_empty() {
                continue;
            }
            let char_len = seg.chars().count();
            words.push(WordSpan {
                start_ms: w_start,
                duration_ms: w_dur,
                text: seg.to_string(),
                char_start: char_cursor,
                char_end: char_cursor + char_len,
            });
            plain.push_str(seg);
            char_cursor += char_len;
        }

        // ELRC serialization writes the spans, so keep any untimed suffix
        // in both representations without inventing a new timestamp.
        if let Some(last) = words.last_mut() {
            let suffix = &body[consumed..];
            if !suffix.trim().is_empty() {
                let clean = sanitize_qq_qrc_text(suffix);
                if !clean.is_empty() {
                    let gap = if suffix.starts_with(char::is_whitespace) {
                        " "
                    } else {
                        ""
                    };
                    let tail = format!("{gap}{clean}");
                    last.text.push_str(&tail);
                    last.char_end += tail.chars().count();
                    plain.push_str(&tail);
                }
            }
        }
        if plain.trim().is_empty() {
            let fallback = sanitize_qq_qrc_text(body);
            if fallback.is_empty() {
                continue;
            }
            plain = fallback;
        }

        lines.push(LyricLine {
            index: 0,
            start_ms,
            duration_ms: Some(duration_ms),
            text: plain,
            words,
            translation: None,
            romaji: None,
            rubies: Vec::new(),
            ruby_status: RubyValidationStatus::None,
        });
    }

    lines.sort_by_key(|l| l.start_ms);
    for (i, line) in lines.iter_mut().enumerate() {
        line.index = i;
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::LyricType;
    use crate::sources::qqmusic::build_qq_lyrics;

    #[test]
    fn paired_external_qrc_roundtrip() {
        let (Ok(main), Ok(trans)) = (
            std::env::var("LRCSTUDIO_TEST_QRC"),
            std::env::var("LRCSTUDIO_TEST_QRC_TRANS"),
        ) else {
            return;
        };
        let read = |p| {
            crate::commands::decrypt_local_qrc(std::fs::read(p).unwrap())
                .unwrap()
                .content
        };
        let song = build_qq_lyrics("1", "Test", "Test", "", 0, &read(main), &read(trans), "").unwrap();
        let root = std::env::temp_dir().join(format!("qrc-roundtrip-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let path = crate::storage::create_no_lyrics_song(&root, "Test", "Test", "", 0).unwrap();
        let mut meta = crate::storage::load_song_from_folder(&path).unwrap().meta;
        meta.no_lyrics = false;
        meta.lyric_type = LyricType::Verbatim;
        let saved = crate::storage::save_song_bundle(&root, &mut meta, &song.lines).unwrap();
        let loaded = crate::storage::load_song_from_folder(&saved).unwrap();
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(
            song.lines.last().unwrap().start_ms,
            loaded.lines.last().unwrap().start_ms
        );
        for line in song.lines.iter().filter(|l| l.text.contains('"')) {
            assert!(loaded
                .lines
                .iter()
                .any(|l| l.start_ms == line.start_ms && l.text.trim() == line.text.trim()));
        }
    }

    #[test]
    fn qrc_literal_quotes_preserve_subsequent_lines_in_both_paths() {
        let xml = r#"<Lyric_1 LyricContent="[1000,800]A(1000,200) "B"(1200,600)
[2000,800]C(2000,800)
[3000,800]D(3000,800)" /><Lyric_2 LyricContent="[4000,100]E(4000,100)"/>"#;
        let local = parse_qrc_content(&extract_qrc_lyric_content(xml));
        let online = build_qq_lyrics("1", "Test", "Test", "", 5000, xml, "", "").unwrap();
        for lines in [&local, &online.lines] {
            assert_eq!(lines.len(), 3);
            assert_eq!(lines[0].text, "A \"B\"");
            assert_eq!(lines[2].start_ms, 3000);
        }
    }

    #[test]
    fn qrc_escaped_quotes_and_untimed_suffix_survive() {
        let xml = r#"<Lyric_1 LyricContent="[1000,500]A(1000,500) &quot;尾&quot;!&#10;[2000,400]B(2000,400)" LyricType="1"/>"#;
        let lines = parse_qrc_content(&extract_qrc_lyric_content(xml));
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "A \"尾\"!");
        assert_eq!(lines[0].words[0].text, lines[0].text);
        assert_eq!(lines[0].words[0].char_end, lines[0].text.chars().count());
    }

    #[test]
    fn test_parse_qrc_verbatim() {
        let qrc = "[1790,2062]那(1790,375)一(2165,309)年(2474,400)\n[4000,1500]沈(4000,500)む(4500,500)\n";
        let lines = parse_qrc_content(qrc);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text, "那一年");
        assert_eq!(lines[0].words.len(), 3);
        assert_eq!(lines[0].words[0].char_start, 0);
        assert_eq!(lines[0].words[0].char_end, 1);
        assert_eq!(lines[0].words[2].start_ms, 2474);
        assert_eq!(lines[0].words[2].duration_ms, 400);
    }

    #[test]
    fn test_qq_qrc_orphan_timing_tag_sanitized() {
        // Reproduces QQ Music `Gee` bug where roma line contains bare `(14974,283)`
        assert_eq!(sanitize_qq_qrc_text("(14974,283)"), "");
        assert_eq!(
            sanitize_qq_qrc_text("My angel (14974,283) (Yeah)"),
            "My angel (Yeah)"
        );
        let qrc_roma = "[14974,283](14974,283)\n[16000,1500]neo(16000,500)mu(16500,500)\n";
        let parsed = parse_qrc_content(qrc_roma);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].text, "neomu");
    }

    #[test]
    fn xml_text_is_unescaped_once() {
        assert_eq!(unescape_xml("&#39;&#x27;&amp;#10;"), "''&#10;");
        let single_quoted = "<Lyric_1 LyricType='1' LyricContent='[0,1000]Hello(0,500)'/>";
        assert_eq!(
            extract_qrc_lyric_content(single_quoted),
            "[0,1000]Hello(0,500)"
        );
    }
}


#[test]
fn native_qrc_rejects_numeric_overflow_without_zeroing() {
    assert!(parse_qrc_content_checked("[18446744073709551616,100]a(1,100)").is_err());
    assert!(parse_qrc_content_checked("[1,100]a(1,18446744073709551616)").is_err());
    assert_eq!(parse_qrc_content_checked("[1,100]a(1,100)").unwrap()[0].start_ms, 1);
}

#[test]
fn qrc_meta_tags_handle_bom_and_case_insensitive_keys() {
    assert_eq!(
        extract_qrc_meta_tags("\u{feff}[TI:Title ABC]\r\n[Ar:Artist]\r\n[aL:Album X]\r\n[AL:]"),
        (Some("Title ABC".into()), Some("Artist".into()), Some("Album X".into())),
    );
}
