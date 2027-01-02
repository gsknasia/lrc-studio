pub mod korean;
pub mod romaji;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tokio::sync::OnceCell;
use std::time::{Duration, Instant};

use lindera::analysis::tokenizer::Tokenizer;
use lindera::dictionary::load_dictionary;
use lindera::mode::Mode;
use lindera::segmenter::Segmenter;

use crate::model::{LyricLine, RubySpan, RubyValidationStatus};
use korean::{contains_hangul, hangul_to_romaji, is_hangul_syllable};
use romaji::{contains_kanji, is_hiragana, is_kana, is_kanji, is_katakana, kana_to_romaji, katakana_to_hiragana};

/// Idle-reclaimable Lindera IPADIC tokenizer cache (~70–90MB when loaded).
/// Automatically dropped after idle timeout via `trim_idle_tokenizer` so pure playback
/// does not hold the full Japanese dictionary in RAM forever!
static TOKENIZER_CACHE: Mutex<Option<(Arc<Tokenizer>, Instant)>> = Mutex::new(None);
static JMDICT_READY: OnceCell<()> = OnceCell::const_new();

pub async fn init_annotator_async() {
    JMDICT_READY.get_or_init(|| async { jmdict_furigana::init().await; }).await;
    let _ = tokio::task::spawn_blocking(get_tokenizer).await;
}

/// Drop the cached Lindera IPADIC tokenizer if it has been idle for at least `max_idle`.
pub fn trim_idle_tokenizer(max_idle: Duration) -> bool {
    if let Ok(mut guard) = TOKENIZER_CACHE.try_lock() {
        if let Some((tok, last_used)) = guard.as_ref() {
            if Arc::strong_count(tok) == 1 && last_used.elapsed() >= max_idle {
                *guard = None;
                return true;
            }
        }
    }
    false
}

fn get_tokenizer() -> Result<Arc<Tokenizer>, String> {
    let mut guard = TOKENIZER_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((tok, last_used)) = guard.as_mut() {
        *last_used = Instant::now();
        return Ok(Arc::clone(tok));
    }
    let dict = load_dictionary("embedded://ipadic")
        .map_err(|e| format!("加载 Lindera IPADIC 词典失败: {e}"))?;
    let segmenter = Segmenter::new(Mode::Normal, dict, None);
    let tok = Arc::new(Tokenizer::new(segmenter));

    *guard = Some((Arc::clone(&tok), Instant::now()));
    Ok(tok)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectedLanguage {
    Japanese,
    Korean,
    Chinese,
    Other,
}

/// Detect the primary lyric language across the whole song so:
/// - Pure Chinese songs (even with a few stray `ー` or loanwords) are NEVER falsely marked Japanese!
/// - Korean songs get clean Revised Romanization (`roma.lrc`) with NO top ruby clutter.
/// - Japanese songs get Kanji furigana (`ruby.lrc`) + Hepburn romaji (`roma.lrc`).
pub fn detect_song_language(lines: &[LyricLine]) -> DetectedLanguage {
    let mut kana_count = 0usize;
    let mut hangul_count = 0usize;
    let mut kanji_count = 0usize;

    for line in lines {
        if crate::model::lrc::is_credit_or_meta_line(&line.text) {
            continue;
        }
        for c in line.text.chars() {
            if is_hangul_syllable(c) {
                hangul_count += 1;
            } else if is_hiragana(c) || (is_katakana(c) && c != 'ー' && c != '・') {
                kana_count += 1;
            } else if is_kanji(c) {
                kanji_count += 1;
            }
        }
    }

    if hangul_count >= 6 && hangul_count >= kana_count {
        return DetectedLanguage::Korean;
    }

    // Real Japanese songs have a high proportion of kana relative to kanji (typically 40–80%).
    if kana_count >= 6 && kana_count * 8 >= kanji_count {
        return DetectedLanguage::Japanese;
    }

    if kanji_count >= 4 {
        return DetectedLanguage::Chinese;
    }

    DetectedLanguage::Other
}

/// Determine whether a song's lyrics are Japanese.
pub fn is_japanese_song(lines: &[LyricLine]) -> bool {
    detect_song_language(lines) == DetectedLanguage::Japanese
}

/// Determine whether a song's lyrics are Korean.
pub fn is_korean_song(lines: &[LyricLine]) -> bool {
    detect_song_language(lines) == DetectedLanguage::Korean
}

/// Annotate all lines in a song:
/// - **Japanese**: verified Kanji furigana (`rubies`) + Hepburn romaji (`romaji`), preserving
///   source-provided `rubies` and `romaji` by default unless missing or explicitly forced.
/// - **Korean**: clean Revised Romanization (`romaji`) only (no top ruby), preserving
///   source-provided `romaji` unless missing or explicitly overwritten.
/// - **Chinese / Other**: never auto-generates Japanese ruby or romaji (unless `force_japanese`).
pub fn annotate_song_lines(
    lines: &mut [LyricLine],
    custom_readings: &BTreeMap<String, String>,
    force_japanese: bool,
    generate_ruby: bool,
    generate_romaji: bool,
    overwrite_existing_romaji: bool,
) -> Result<(), String> {
    annotate_song_lines_with_options(
        lines,
        custom_readings,
        force_japanese,
        generate_ruby,
        false,
        generate_romaji,
        overwrite_existing_romaji,
    )
}

pub fn annotate_song_lines_with_options(
    lines: &mut [LyricLine],
    custom_readings: &BTreeMap<String, String>,
    force_japanese: bool,
    generate_ruby: bool,
    overwrite_existing_ruby: bool,
    generate_romaji: bool,
    overwrite_existing_romaji: bool,
) -> Result<(), String> {
    let lang = if force_japanese {
        DetectedLanguage::Japanese
    } else {
        detect_song_language(lines)
    };

    match lang {
        DetectedLanguage::Japanese => {
            for line in lines.iter_mut() {
                if line.text.trim().is_empty() {
                    continue;
                }
                let has_existing_ruby = !line.rubies.is_empty()
                    && matches!(line.ruby_status, RubyValidationStatus::Verified);
                if generate_ruby && (overwrite_existing_ruby || !has_existing_ruby) {
                    let rubies = annotate_line(&line.text, custom_readings)?;
                    line.rubies = rubies;
                    line.ruby_status = if line.rubies.is_empty() {
                        RubyValidationStatus::None
                    } else {
                        RubyValidationStatus::Verified
                    };
                }
                if generate_romaji
                    && (overwrite_existing_romaji
                        || line
                            .romaji
                            .as_deref()
                            .map(|s| s.trim().is_empty())
                            .unwrap_or(true))
                {
                    let temporary;
                    let spans = if !generate_ruby && !has_existing_ruby {
                        temporary = annotate_line(&line.text, custom_readings)?;
                        &temporary
                    } else { &line.rubies };
                    let roma = generate_line_romaji(&line.text, spans);
                    if !roma.trim().is_empty() {
                        line.romaji = Some(roma);
                    }
                }
            }
        }
        DetectedLanguage::Korean => {
            // Korean songs do NOT need top furigana; only fill clean Revised Romanization
            // when the lyric source did not provide one (or when explicitly regenerating).
            for line in lines.iter_mut() {
                if line.text.trim().is_empty() || !contains_hangul(&line.text) {
                    continue;
                }
                if generate_romaji
                    && (overwrite_existing_romaji
                        || line
                            .romaji
                            .as_deref()
                            .map(|s| s.trim().is_empty())
                            .unwrap_or(true))
                {
                    let roma = hangul_to_romaji(&line.text);
                    if !roma.trim().is_empty() {
                        line.romaji = Some(roma);
                    }
                }
            }
        }
        DetectedLanguage::Chinese | DetectedLanguage::Other => {
            // Never auto-annotate Chinese or English songs!
            return Ok(());
        }
    }
    Ok(())
}

/// Generate verified, strictly aligned `RubySpan`s for a single Japanese lyric line.
/// Guarantee: every emitted `RubySpan` matches `line[char_start..char_end]` EXACTLY,
/// contains at least one Kanji, and never wraps trailing/leading okurigana kana.
pub fn annotate_line(
    line: &str,
    custom_readings: &BTreeMap<String, String>,
) -> Result<Vec<RubySpan>, String> {
    if !contains_kanji(line) {
        return Ok(Vec::new());
    }

    let tokenizer = get_tokenizer()?;
    let chars: Vec<char> = line.chars().collect();
    let total_chars = chars.len();

    // Avoid partially covering an IPADIC kanji compound (e.g. 大人 must not split 大人数),
    // while still allowing a user-saved kanji stem whose remaining token tail is pure kana
    // okurigana (e.g. custom reading for 食 in 食べる).
    let mut tokens = tokenizer.tokenize(line).map_err(|e| format!("日语分词失败: {e}"))?;
    let mut boundaries = vec![true; total_chars + 1];
    let mut token_ends = vec![0usize; total_chars + 1];
    let mut byte_to_char = vec![0usize; line.len() + 1];
    for (ci, (bi, ch)) in line.char_indices().enumerate() {
        byte_to_char[bi] = ci;
        byte_to_char[bi + ch.len_utf8()] = ci + 1;
    }
    for token in &tokens {
        if let Some(&start) = byte_to_char.get(token.byte_start) {
            let end = start.saturating_add(token.surface.chars().count());
            if end <= total_chars && end > start {
                token_ends[start] = end;
                if end > start + 1 {
                    boundaries[start + 1..end].fill(false);
                }
            }
        }
    }
    let mut custom_occupied = vec![false; total_chars];
    let mut custom_spans: Vec<RubySpan> = Vec::new();
    if !custom_readings.is_empty() {
        let mut keys: Vec<_> = custom_readings
            .iter()
            .filter(|(k, v)| !k.is_empty() && !v.trim().is_empty() && contains_kanji(k))
            .map(|(k, v)| (k, v, k.chars().collect::<Vec<_>>()))
            .collect();
        keys.sort_by_key(|k| std::cmp::Reverse(k.2.len()));

        let mut i = 0usize;
        while i < total_chars {
            let mut matched = false;
            for (surface, reading, s_chars) in &keys {
                let slen = s_chars.len();
                let end = i + slen;
                let end_ok = end <= total_chars
                    && boundaries[i]
                    && (boundaries[end]
                        || (token_ends[i] > end
                            && chars[end..token_ends[i]].iter().all(|&c| !is_kanji(c))));
                if end_ok
                    && chars[i..end] == s_chars[..]
                    && !custom_occupied[i..end].iter().any(|&b| b)
                {
                    let hira = katakana_to_hiragana(reading.trim());
                    let sub_spans = align_surface_and_reading(surface, &hira, i);
                    for sp in sub_spans {
                        for idx in sp.char_start..sp.char_end {
                            custom_occupied[idx] = true;
                        }
                        custom_spans.push(sp);
                    }
                    i += slen;
                    matched = true;
                    break;
                }
            }
            if !matched {
                i += 1;
            }
        }
    }

    let mut rubies = custom_spans;
    let mut char_cursor = 0usize;

    for token in tokens.iter_mut() {
        let surface = token.surface.as_ref().to_string();
        let surf_chars: Vec<char> = surface.chars().collect();
        let surf_len = surf_chars.len();
        if surf_len == 0 || surf_len > total_chars {
            continue;
        }

        // Anchor token start accurately using `token.byte_start`, falling back to forward scan
        let mut tok_start = if token.byte_start <= line.len() {
            byte_to_char[token.byte_start]
        } else {
            char_cursor
        };

        if tok_start + surf_len > total_chars || chars[tok_start..tok_start + surf_len] != surf_chars[..] {
            // Forward scan from char_cursor in case byte_start differed
            let mut found = None;
            for pos in char_cursor..=total_chars.saturating_sub(surf_len) {
                if chars[pos..pos + surf_len] == surf_chars[..] {
                    found = Some(pos);
                    break;
                }
            }
            let Some(pos) = found else {
                continue;
            };
            tok_start = pos;
        }

        let tok_end = tok_start + surf_len;
        char_cursor = tok_end;

        if !contains_kanji(&surface) {
            continue;
        }
        // Skip if already covered by user's custom dictionary
        if custom_occupied[tok_start..tok_end].iter().any(|&b| b) {
            continue;
        }

        let details = token.details();
        // IPADIC detail format:
        // [0] pos, [1..4] subpos, [4] conj_type, [5] conj_form, [6] base_form, [7] reading, [8] pron
        let raw_reading = details
            .get(7)
            .copied()
            .filter(|r| !r.is_empty() && *r != "*")
            .or_else(|| {
                details
                    .get(8)
                    .copied()
                    .filter(|r| !r.is_empty() && *r != "*")
            });

        let Some(katakana_reading) = raw_reading else {
            continue;
        };
        let hira_reading = katakana_to_hiragana(katakana_reading);
        if hira_reading.trim().is_empty() {
            continue;
        }

        let aligned = align_surface_and_reading(&surface, &hira_reading, tok_start);
        rubies.extend(aligned);
    }

    rubies.sort_by_key(|r| r.char_start);

    // Final invariant verification: ensure no overlaps & exact base text match
    let mut verified: Vec<RubySpan> = Vec::with_capacity(rubies.len());
    let mut last_end = 0usize;
    for r in rubies {
        if r.char_start < last_end || r.char_end > total_chars || r.char_start >= r.char_end {
            continue;
        }
        let actual_base: String = chars[r.char_start..r.char_end].iter().collect();
        if actual_base == r.base && contains_kanji(&actual_base) && !r.reading.is_empty() {
            last_end = r.char_end;
            verified.push(r);
        }
    }

    Ok(verified)
}

/// Split a token `(surface, hiragana_reading)` into exact kanji-only `RubySpan`s:
/// 1. Check `jmdict_furigana` for exact per-kanji decomposition (e.g. `面白い` -> `面[おも]白[しろ]い`).
/// 2. Strip leading and trailing matching kana (okurigana) so kana are NEVER wrapped in ruby.
/// 3. Split around internal kana anchors (e.g. `駆け抜ける` -> `駆[か]け抜[ぬ]ける`).
fn align_surface_and_reading(
    surface: &str,
    hira_reading: &str,
    line_char_offset: usize,
) -> Vec<RubySpan> {
    // 1. Try JmdictFurigana exact dictionary lookup if initialized
    if JMDICT_READY.get().is_some() {
        if let Some(parts) = jmdict_furigana::get(surface, hira_reading) {
            let mut spans = Vec::new();
            let mut cursor = line_char_offset;
            let mut reconstructed = String::new();
            for &(ruby_text, rt_text) in parts {
                reconstructed.push_str(ruby_text);
                let len = ruby_text.chars().count();
                if contains_kanji(ruby_text) && !rt_text.is_empty() {
                    spans.push(RubySpan {
                        char_start: cursor,
                        char_end: cursor + len,
                        base: ruby_text.to_string(),
                        reading: katakana_to_hiragana(rt_text),
                    });
                }
                cursor += len;
            }
            if reconstructed == surface && !spans.is_empty() {
                return spans;
            }
        }
    }

    // 2. Algorithmic okurigana stripping + internal kana anchoring
    let s_chars: Vec<char> = surface.chars().collect();
    let r_chars: Vec<char> = hira_reading.chars().collect();

    // Strip leading matching kana
    let mut s_start = 0usize;
    let mut r_start = 0usize;
    while s_start < s_chars.len() && r_start < r_chars.len() {
        let sc = s_chars[s_start];
        if is_kana(sc) && katakana_to_hiragana(&sc.to_string()) == r_chars[r_start].to_string() {
            s_start += 1;
            r_start += 1;
        } else {
            break;
        }
    }

    // Strip trailing matching kana
    let mut s_end = s_chars.len();
    let mut r_end = r_chars.len();
    while s_end > s_start && r_end > r_start {
        let sc = s_chars[s_end - 1];
        if is_kana(sc) && katakana_to_hiragana(&sc.to_string()) == r_chars[r_end - 1].to_string() {
            s_end -= 1;
            r_end -= 1;
        } else {
            break;
        }
    }

    if s_start >= s_end || r_start >= r_end {
        return Vec::new();
    }

    let core_s = &s_chars[s_start..s_end];
    let core_r = &r_chars[r_start..r_end];

    // Check if core contains internal kana (e.g. 駆け抜, 取り戻)
    if let Some(sub_spans) = split_by_internal_kana(core_s, core_r, line_char_offset + s_start) {
        return sub_spans;
    }

    // Whole kanji block
    let base: String = core_s.iter().collect();
    let reading: String = core_r.iter().collect();
    if !contains_kanji(&base) || reading.is_empty() {
        return Vec::new();
    }

    // Final check: try jmdict_furigana on the stripped stem too!
    if JMDICT_READY.get().is_some() {
        if let Some(parts) = jmdict_furigana::get(&base, &reading) {
            let mut spans = Vec::new();
            let mut cursor = line_char_offset + s_start;
            let mut reconstructed = String::new();
            for &(ruby_text, rt_text) in parts {
                reconstructed.push_str(ruby_text);
                let len = ruby_text.chars().count();
                if contains_kanji(ruby_text) && !rt_text.is_empty() {
                    spans.push(RubySpan {
                        char_start: cursor,
                        char_end: cursor + len,
                        base: ruby_text.to_string(),
                        reading: katakana_to_hiragana(rt_text),
                    });
                }
                cursor += len;
            }
            if reconstructed == base && !spans.is_empty() {
                return spans;
            }
        }
    }

    vec![RubySpan {
        char_start: line_char_offset + s_start,
        char_end: line_char_offset + s_end,
        base,
        reading,
    }]
}

/// Split mixed kanji+kana cores like `駆け抜` + `かけぬ` using unambiguous internal kana runs.
fn split_by_internal_kana(
    core_s: &[char],
    core_r: &[char],
    base_offset: usize,
) -> Option<Vec<RubySpan>> {
    // Partition `core_s` into alternating (is_kanji_chunk, start, end) segments
    let mut segs: Vec<(bool, usize, usize)> = Vec::new();
    let mut i = 0usize;
    while i < core_s.len() {
        let k = is_kanji(core_s[i]);
        let start = i;
        while i < core_s.len() && is_kanji(core_s[i]) == k {
            i += 1;
        }
        segs.push((k, start, i));
    }

    // Need at least 3 segments (kanji - kana - kanji) to split
    if segs.len() < 3 {
        return None;
    }

    let mut spans = Vec::new();
    let mut r_pos = 0usize;

    for idx in 0..segs.len() {
        let (is_k, s_a, s_b) = segs[idx];
        if !is_k {
            // Exact kana anchor must match at r_pos
            let kana_seg: Vec<char> = core_s[s_a..s_b]
                .iter()
                .map(|c| katakana_to_hiragana(&c.to_string()).chars().next().unwrap_or(*c))
                .collect();
            if r_pos + kana_seg.len() > core_r.len()
                || core_r[r_pos..r_pos + kana_seg.len()] != kana_seg[..]
            {
                return None;
            }
            r_pos += kana_seg.len();
        } else {
            // Find where the next kana anchor starts in core_r (starting at least 1 kana ahead)
            let r_end = if idx + 1 < segs.len() {
                let (_, next_a, next_b) = segs[idx + 1];
                let anchor: Vec<char> = core_s[next_a..next_b]
                    .iter()
                    .map(|c| katakana_to_hiragana(&c.to_string()).chars().next().unwrap_or(*c))
                    .collect();
                let mut found = None;
                for pos in (r_pos + 1)..=core_r.len().saturating_sub(anchor.len()) {
                    if core_r[pos..pos + anchor.len()] == anchor[..] {
                        if found.is_some() { return None; }
                        found = Some(pos);
                    }
                }
                found?
            } else {
                core_r.len()
            };

            if r_end <= r_pos {
                return None;
            }
            spans.push(RubySpan {
                char_start: base_offset + s_a,
                char_end: base_offset + s_b,
                base: core_s[s_a..s_b].iter().collect(),
                reading: core_r[r_pos..r_end].iter().collect(),
            });
            r_pos = r_end;
        }
    }

    if r_pos == core_r.len() && !spans.is_empty() {
        Some(spans)
    } else {
        None
    }
}

/// Generate clean spaced Hepburn Romaji directly from a line and its verified `RubySpan`s.
/// Because it uses the verified `rubies`, fixing a custom reading (e.g. `{宇宙|そら}`)
/// automatically updates the generated romaji to `sora`!
pub fn generate_line_romaji(line: &str, rubies: &[RubySpan]) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut sorted = rubies.to_vec();
    sorted.sort_by_key(|r| r.char_start);

    // Build kana-expanded text with light word boundaries via Lindera if available,
    // falling back to direct ruby substitution.
    let mut kana_line = String::new();
    let mut cursor = 0usize;
    let mut prev_ruby_end: Option<usize> = None;
    for r in &sorted {
        if r.char_start < cursor || r.char_start >= r.char_end || r.char_end > chars.len() {
            continue;
        }
        if r.char_start > cursor {
            for &c in &chars[cursor..r.char_start] {
                kana_line.push(c);
            }
        }
        // Only insert a word separator before a new ruby span if it is NOT immediately
        // adjacent to the previous kanji span (preserves compound words like `普段着` -> `fudangi`
        // and `世界` -> `sekai` instead of `fu dan gi` / `se kai`).
        let adjacent_to_prev_kanji = prev_ruby_end == Some(r.char_start);
        if !adjacent_to_prev_kanji
            && !kana_line.is_empty()
            && !kana_line.ends_with(|c: char| c.is_whitespace() || matches!(c, 'っ' | 'ッ' | '「' | '『' | '（' | '('))
        {
            kana_line.push(' ');
        }
        kana_line.push_str(&r.reading);
        cursor = r.char_end;
        prev_ruby_end = Some(r.char_end);
    }
    if cursor < chars.len() {
        for &c in &chars[cursor..] {
            kana_line.push(c);
        }
    }

    // Add natural spacing on common Japanese particles when generating readable romaji
    kana_to_romaji(&kana_line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_okurigana_never_wrapped_in_ruby() {
        let empty = BTreeMap::new();
        let spans = annotate_line("食べる", &empty).expect("annotate");
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].base, "食");
        assert_eq!(spans[0].reading, "た");
        assert_eq!(spans[0].char_start, 0);
        assert_eq!(spans[0].char_end, 1);
    }

    #[test]
    fn test_custom_reading_override_and_romaji_sync() {
        let mut custom = BTreeMap::new();
        custom.insert("宇宙".to_string(), "そら".to_string());
        let spans = annotate_line("青い宇宙を見上げて", &custom).expect("annotate");
        let sora = spans.iter().find(|s| s.base == "宇宙").expect("should match 宇宙");
        assert_eq!(sora.reading, "そら");

        let roma = generate_line_romaji("青い宇宙を見上げて", &spans);
        assert!(roma.contains("sora"), "romaji should sync to custom reading sora: {roma}");
    }

    #[test]
    fn test_spaces_in_japanese_line_do_not_break_later_kanji() {
        let empty = BTreeMap::new();
        let spans = annotate_line("聴こえた 誰かが名前を呼ぶ", &empty).expect("annotate");
        let bases: Vec<&str> = spans.iter().map(|s| s.base.as_str()).collect();
        assert!(bases.contains(&"聴"), "missing 聴: {:?}", bases);
        assert!(bases.contains(&"誰"), "missing 誰 after space: {:?}", bases);
        assert!(bases.contains(&"呼"), "missing 呼 after space: {:?}", bases);

        // Regression test for multi-space lines (e.g. `invisible`) & compound word romaji
        let l1 = "普段着で心を隠そう あなたに見えないから ああ リセットしよう";
        let s1 = annotate_line(l1, &empty).expect("annotate l1");
        let r1 = generate_line_romaji(l1, &s1);
        assert!(!contains_kanji(&r1), "romaji must not leak raw kanji: {r1}");
        assert!(r1.contains("fudangi"), "compound 普段着 should not split: {r1}");

        let l2 = "醒めない夢 冷たいけど きっと終わらないもの";
        let s2 = annotate_line(l2, &empty).expect("annotate l2");
        let r2 = generate_line_romaji(l2, &s2);
        assert!(!contains_kanji(&r2), "romaji must not leak raw kanji: {r2}");
    }

    #[test]
    fn test_chinese_song_not_mistakenly_annotated_as_japanese() {
        let mut lines = vec![LyricLine {
            index: 0,
            start_ms: 0,
            duration_ms: None,
            text: "故事的小黄花 从出生那年就飘着".to_string(),
            words: vec![],
            translation: None,
            romaji: None,
            rubies: vec![],
            ruby_status: RubyValidationStatus::None,
        }];
        annotate_song_lines(&mut lines, &BTreeMap::new(), false, true, true, false).unwrap();
        assert!(lines[0].rubies.is_empty());
        assert!(lines[0].romaji.is_none());

        // Even a Chinese song with a few stray `ー` or Japanese particles must NOT be annotated as Japanese
        let mut zh_lines = vec![
            LyricLine {
                index: 0,
                start_ms: 0,
                duration_ms: None,
                text: "我不说 过于多余多余的 概括一切都".to_string(),
                words: vec![],
                translation: None,
                romaji: None,
                rubies: vec![],
                ruby_status: RubyValidationStatus::None,
            },
            LyricLine {
                index: 1,
                start_ms: 3000,
                duration_ms: None,
                text: "过去或许看不清 冬天的夜晚 啦ー啦ー啦ー".to_string(),
                words: vec![],
                translation: None,
                romaji: None,
                rubies: vec![],
                ruby_status: RubyValidationStatus::None,
            },
        ];
        assert_eq!(detect_song_language(&zh_lines), DetectedLanguage::Chinese);
        annotate_song_lines(&mut zh_lines, &BTreeMap::new(), false, true, true, false).unwrap();
        assert!(zh_lines.iter().all(|l| l.rubies.is_empty() && l.romaji.is_none()));
    }

    #[test]
    fn test_korean_song_generates_romaji_without_top_ruby() {
        let mut kr_lines = vec![LyricLine {
            index: 0,
            start_ms: 0,
            duration_ms: None,
            text: "너무 반짝반짝 눈이 부셔 No No No".to_string(),
            words: vec![],
            translation: None,
            romaji: None,
            rubies: vec![],
            ruby_status: RubyValidationStatus::None,
        }];
        assert_eq!(detect_song_language(&kr_lines), DetectedLanguage::Korean);
        annotate_song_lines(&mut kr_lines, &BTreeMap::new(), false, true, true, false).unwrap();
        assert!(kr_lines[0].rubies.is_empty(), "Korean must not add top ruby");
        assert_eq!(
            kr_lines[0].romaji.as_deref(),
            Some("neomu banjjakbanjjak nuni busyeo No No No")
        );
    }

    #[test]
    fn test_existing_source_ruby_and_romaji_preserved_by_default() {
        let mut lines = vec![LyricLine {
            index: 0,
            start_ms: 0,
            duration_ms: None,
            text: "青い宇宙を見上げて 沈むように溶けてゆく".to_string(),
            words: vec![],
            translation: None,
            romaji: Some("aoi sora wo miagete".to_string()),
            rubies: vec![RubySpan {
                char_start: 2,
                char_end: 4,
                base: "宇宙".to_string(),
                reading: "そら".to_string(),
            }],
            ruby_status: RubyValidationStatus::Verified,
        }];
        annotate_song_lines(&mut lines, &BTreeMap::new(), false, true, true, false).unwrap();
        assert_eq!(lines[0].rubies.len(), 1);
        assert_eq!(lines[0].rubies[0].reading, "そら");
        assert_eq!(lines[0].romaji.as_deref(), Some("aoi sora wo miagete"));
    }
}

#[test]
fn custom_readings_do_not_split_compounds_and_romaji_only_is_transient() {
    let custom = BTreeMap::from([
        ("大人".into(), "おとな".into()),
        ("一人".into(), "ひとり".into()),
        ("二人".into(), "ふたり".into()),
        ("食".into(), "く".into()),
    ]);
    for word in ["大人数", "一人旅", "二人三脚", "青い宇宙を見上げて"] {
        let mut lines = crate::model::lrc::parse_lrc(&format!("[00:01]{word}")).lines;
        annotate_song_lines(&mut lines, &custom, true, false, true, false).unwrap();
        assert!(lines[0].rubies.is_empty());
        let roma = lines[0].romaji.as_deref().unwrap();
        assert!(!contains_kanji(roma), "{word}: {roma}");
    }
    // User-saved kanji stem followed only by kana okurigana still applies cleanly.
    let rubies = annotate_line("食べる", &custom).unwrap();
    assert_eq!(rubies.len(), 1);
    assert_eq!(rubies[0].base, "食");
    assert_eq!(rubies[0].reading, "く");

    let text = format!("[00:01]{}{}", "汉字".repeat(100), "さよなら".repeat(4));
    assert_eq!(
        detect_song_language(&crate::model::lrc::parse_lrc(&text).lines),
        DetectedLanguage::Chinese
    );
}


#[test]
fn romaji_skips_malformed_ruby_ranges() {
    let spans = [
        RubySpan { char_start: usize::MAX, char_end: 1, base: "x".into(), reading: "あ".into() },
        RubySpan { char_start: 1, char_end: 1, base: "".into(), reading: "あ".into() },
    ];
    assert_eq!(generate_line_romaji("かな", &spans), kana_to_romaji("かな"));
}
