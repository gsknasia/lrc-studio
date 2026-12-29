//! Revised Romanization of Korean (국어의 로마자 표기법) with standard phonological rules:
//! liaison (연음), nasalization (비음화), liquidization (유음화), palatalization (구개음화),
//! aspiration (거센소리되기), and compound batchim splitting.

/// Return true if `c` is a precomposed Hangul syllable (`가`..=`힣`, U+AC00..=U+D7A3).
pub fn is_hangul_syllable(c: char) -> bool {
    let code = c as u32;
    (0xAC00..=0xD7A3).contains(&code)
}

pub fn contains_hangul(s: &str) -> bool {
    s.chars().any(is_hangul_syllable)
}

// 19 Initial consonants (Choseong)
const CHOSEONG_ROM: [&str; 19] = [
    "g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p",
    "h",
];

// 21 Vowels (Jungseong)
const JUNGSEONG_ROM: [&str; 21] = [
    "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we",
    "wi", "yu", "eu", "ui", "i",
];

// 28 Final consonants (Jongseong, 0 = none) — syllable-final (coda) pronunciation
const JONGSEONG_CODA_ROM: [&str; 28] = [
    "", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "l", "l", "l", "p", "l", "m", "p", "p",
    "t", "t", "ng", "t", "t", "k", "t", "p", "t",
];

// Liaison onset when a jongseong moves into a following silent `ㅇ` (choseong = 11)
// Returns `(remaining_coda_index, linked_choseong_index)`
fn liaison_split(jong: usize) -> (usize, Option<usize>) {
    match jong {
        1 => (0, Some(0)),   // ㄱ -> g
        2 => (0, Some(1)),   // ㄲ -> kk
        3 => (1, Some(9)),   // ㄳ -> k + s
        4 => (0, Some(2)),   // ㄴ -> n
        5 => (4, Some(12)),  // ㄵ -> n + j
        6 => (0, Some(2)),   // ㄶ -> n (ㅎ silent before vowel)
        7 => (0, Some(3)),   // ㄷ -> d
        8 => (0, Some(5)),   // ㄹ -> r
        9 => (8, Some(0)),   // ㄺ -> l + g
        10 => (8, Some(6)),  // ㄻ -> l + m
        11 => (8, Some(7)),  // ㄼ -> l + b
        12 => (8, Some(9)),  // ㄽ -> l + s
        13 => (8, Some(16)), // ㄾ -> l + t
        14 => (8, Some(17)), // ㄿ -> l + p
        15 => (0, Some(5)),  // ㅀ -> r (ㅎ silent before vowel)
        16 => (0, Some(6)),  // ㅁ -> m
        17 => (0, Some(7)),  // ㅂ -> b
        18 => (17, Some(9)), // ㅄ -> p + s
        19 => (0, Some(9)),  // ㅅ -> s
        20 => (0, Some(10)), // ㅆ -> ss
        21 => (21, None),    // ㅇ stays ng coda
        22 => (0, Some(12)), // ㅈ -> j
        23 => (0, Some(14)), // ㅊ -> ch
        24 => (0, Some(15)), // ㅋ -> k
        25 => (0, Some(16)), // ㅌ -> t
        26 => (0, Some(17)), // ㅍ -> p
        27 => (0, None),     // ㅎ silent before vowel (e.g. 좋아요 -> joayo)
        _ => (jong, None),
    }
}

#[derive(Clone, Copy)]
struct Syllable {
    cho: usize,
    jung: usize,
    jong: usize,
}

fn decompose(c: char) -> Option<Syllable> {
    if !is_hangul_syllable(c) {
        return None;
    }
    let code = (c as u32 - 0xAC00) as usize;
    let cho = code / 588;
    let jung = (code % 588) / 28;
    let jong = code % 28;
    Some(Syllable { cho, jung, jong })
}

/// Convert a contiguous run of Hangul syllables into smooth Revised Romanization.
fn romanize_hangul_word(chars: &[char]) -> String {
    let mut syls: Vec<Syllable> = chars.iter().filter_map(|&c| decompose(c)).collect();
    let n = syls.len();
    if n == 0 {
        return String::new();
    }

    // Apply standard Korean inter-syllable phonological assimilation rules left-to-right
    for i in 0..n.saturating_sub(1) {
        let jong = syls[i].jong;
        let next_cho = syls[i + 1].cho;
        let next_jung = syls[i + 1].jung;

        if jong == 0 {
            continue;
        }

        // 1. Palatalization (구개음화): ㄷ/ㅌ + 이(20) -> ㅈ/ㅊ
        if next_cho == 11 && next_jung == 20 {
            if jong == 7 {
                syls[i].jong = 0;
                syls[i + 1].cho = 12; // j
                continue;
            } else if jong == 25 {
                syls[i].jong = 0;
                syls[i + 1].cho = 14; // ch
                continue;
            }
        }

        // 2. Liaison (연음): coda moves into following silent `ㅇ` (11)
        if next_cho == 11 {
            let (rem_coda, linked_cho) = liaison_split(jong);
            syls[i].jong = rem_coda;
            if let Some(lc) = linked_cho {
                syls[i + 1].cho = lc;
            }
            continue;
        }

        // 3. Aspiration with ㅎ (거센소리되기):
        //    a) ㅎ/ㄶ/ㅀ + ㄱ/ㄷ/ㅂ/ㅈ -> ㅋ/ㅌ/ㅍ/ㅊ
        if matches!(jong, 6 | 15 | 27) {
            let aspirated = match next_cho {
                0 => Some(15),  // ㄱ -> ㅋ
                3 => Some(16),  // ㄷ -> ㅌ
                7 => Some(17),  // ㅂ -> ㅍ
                12 => Some(14), // ㅈ -> ㅊ
                _ => None,
            };
            if let Some(ac) = aspirated {
                syls[i].jong = match jong {
                    6 => 4,  // ㄶ -> ㄴ
                    15 => 8, // ㅀ -> ㄹ
                    _ => 0,
                };
                syls[i + 1].cho = ac;
                continue;
            }
        }
        //    b) ㄱ/ㄷ/ㅂ/ㅈ + ㅎ -> ㅋ/ㅌ/ㅍ/ㅊ
        if next_cho == 18 {
            let aspirated = match jong {
                1 | 2 | 24 => Some(15),          // k + h -> k
                22 | 23 => Some(14), // ㅈ/ㅊ + ㅎ -> ㅊ
                7 | 19 | 20 | 25 => Some(16), // t + h -> t
                17 | 26 => Some(17),             // p + h -> p
                _ => None,
            };
            if let Some(ac) = aspirated {
                syls[i].jong = 0;
                syls[i + 1].cho = ac;
                continue;
            }
        }

        // 4. Liquidization (유음화): ㄴ + ㄹ or ㄹ + ㄴ -> l + l
        if (jong == 4 && next_cho == 5) || (jong == 8 && next_cho == 2) {
            syls[i].jong = 8; // l
            syls[i + 1].cho = 5; // handled as 'l' after 'l' below
            continue;
        }

        // 5. Nasalization (비음화): stops before ㄴ(2) / ㅁ(6)
        if matches!(next_cho, 2 | 6) {
            match jong {
                1 | 2 | 3 | 9 | 24 => syls[i].jong = 21, // k -> ng
                7 | 19 | 20 | 22 | 23 | 25 | 27 => syls[i].jong = 4, // t -> n
                14 | 17 | 18 | 26 => syls[i].jong = 16,  // p -> m
                _ => {}
            }
        }
    }

    let mut out = String::with_capacity(n * 4);
    for i in 0..n {
        let s = syls[i];
        let prev_jong = if i > 0 { syls[i - 1].jong } else { 0 };
        // ㄹ after ㄹ coda renders as `l` (`ll`, e.g. 몰라요 -> mollayo, 떨려 -> tteollyeo)
        let cho_str = if s.cho == 5 && prev_jong == 8 {
            "l"
        } else {
            CHOSEONG_ROM[s.cho]
        };
        out.push_str(cho_str);
        out.push_str(JUNGSEONG_ROM[s.jung]);
        out.push_str(JONGSEONG_CODA_ROM[s.jong]);
    }
    out
}

/// Convert a Korean lyric line into clean, readable Revised Romanization.
/// Preserves English words, punctuation, and whitespace naturally.
pub fn hangul_to_romaji(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len() * 2);
    let mut i = 0usize;

    while i < chars.len() {
        if is_hangul_syllable(chars[i]) {
            let start = i;
            while i < chars.len() && is_hangul_syllable(chars[i]) {
                i += 1;
            }
            out.push_str(&romanize_hangul_word(&chars[start..i]));
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }

    // Collapse repeated spaces cleanly
    let mut cleaned = String::with_capacity(out.len());
    let mut prev_space = false;
    for ch in out.trim().chars() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_korean_revised_romanization_with_phonological_rules() {
        assert_eq!(
            hangul_to_romaji("너무 반짝반짝 눈이 부셔 No No No"),
            "neomu banjjakbanjjak nuni busyeo No No No"
        );
        assert_eq!(hangul_to_romaji("몸이 떨려"), "momi tteollyeo");
        assert_eq!(hangul_to_romaji("좋아요"), "joayo");
        assert_eq!(hangul_to_romaji("몰라요"), "mollayo");
        assert_eq!(hangul_to_romaji("사랑해"), "saranghae");
        assert_eq!(hangul_to_romaji("한국어"), "hangugeo");
    }
}

#[test]
fn aspirate_j_and_ch_before_h() {
    assert_eq!(hangul_to_romaji("잊혀"), "ichyeo");
}
