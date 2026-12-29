/// Convert Katakana characters to Hiragana; leave all other characters unchanged.
pub fn katakana_to_hiragana(input: &str) -> String {
    input
        .chars()
        .map(|c| {
            let code = c as u32;
            // Standard Katakana block U+30A1..=U+30F6 -> Hiragana U+3041..=U+3096
            if (0x30A1..=0x30F6).contains(&code) {
                char::from_u32(code - 0x60).unwrap_or(c)
            } else {
                c
            }
        })
        .collect()
}

pub fn is_hiragana(c: char) -> bool {
    let code = c as u32;
    (0x3041..=0x3096).contains(&code) || code == 0x309D || code == 0x309E
}

pub fn is_katakana(c: char) -> bool {
    let code = c as u32;
    (0x30A1..=0x30FA).contains(&code) || code == 0x30FC || code == 0x30FD || code == 0x30FE
}

pub fn is_kana(c: char) -> bool {
    is_hiragana(c) || is_katakana(c)
}

pub fn is_kanji(c: char) -> bool {
    let code = c as u32;
    (0x4E00..=0x9FFF).contains(&code)
        || (0x3400..=0x4DBF).contains(&code)
        || (0xF900..=0xFAFF).contains(&code)
        || code == 0x3005 // 々 iteration mark
}

pub fn contains_kanji(s: &str) -> bool {
    s.chars().any(is_kanji)
}

/// Convert a Hiragana/Katakana string into Modified Hepburn Romaji.
/// Non-kana characters (Latin, punctuation, spaces) are preserved cleanly.
pub fn kana_to_romaji(input: &str) -> String {
    let hira = katakana_to_hiragana(input);
    let chars: Vec<char> = hira.chars().collect();
    let mut out = String::with_capacity(chars.len() * 2);
    let mut i = 0usize;

    while i < chars.len() {
        let c = chars[i];

        // Sokuon (small tsu: っ) doubles the following consonant
        if c == 'っ' {
            if let Some((next_roma, _)) = lookup_kana(&chars, i + 1) {
                if next_roma.starts_with("ch") {
                    out.push('t');
                } else if let Some(first) = next_roma.chars().next() {
                    if first.is_ascii_alphabetic() && !is_vowel(first) {
                        out.push(first);
                    }
                }
            }
            i += 1;
            continue;
        }

        // Prolonged sound mark (ー): repeat previous vowel if available
        if c == 'ー' {
            if let Some(last) = out.chars().last() {
                if is_vowel(last) {
                    out.push(last);
                }
            }
            i += 1;
            continue;
        }

        // Syllabic 'ん': add apostrophe before vowel or 'y' to avoid ambiguity (e.g. shin'ai)
        if c == 'ん' {
            out.push('n');
            if let Some((next_roma, _)) = lookup_kana(&chars, i + 1) {
                if let Some(first) = next_roma.chars().next() {
                    if is_vowel(first) || first == 'y' {
                        out.push('\'');
                    }
                }
            }
            i += 1;
            continue;
        }

        if let Some((roma, consumed)) = lookup_kana(&chars, i) {
            out.push_str(roma);
            i += consumed;
        } else {
            // Normalize full-width spaces/punctuation lightly
            match c {
                '　' => out.push(' '),
                '、' => out.push_str(", "),
                '。' => out.push('.'),
                '！' => out.push('!'),
                '？' => out.push('?'),
                '「' | '」' | '『' | '』' => out.push('"'),
                _ => out.push(c),
            }
            i += 1;
        }
    }

    // Collapse multiple spaces cleanly
    let mut cleaned = String::with_capacity(out.len());
    let mut prev_space = false;
    for ch in out.trim().chars() {
        if ch == ' ' {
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

fn is_vowel(c: char) -> bool {
    matches!(c, 'a' | 'i' | 'u' | 'e' | 'o')
}

fn lookup_kana(chars: &[char], idx: usize) -> Option<(&'static str, usize)> {
    if idx >= chars.len() {
        return None;
    }
    // Check 2-char digraphs first
    if idx + 1 < chars.len() {
        let pair = (chars[idx], chars[idx + 1]);
        let di: Option<&'static str> = match pair {
            ('き', 'ゃ') => Some("kya"),
            ('き', 'ゅ') => Some("kyu"),
            ('き', 'ょ') => Some("kyo"),
            ('し', 'ゃ') => Some("sha"),
            ('し', 'ゅ') => Some("shu"),
            ('し', 'ぇ') => Some("she"),
            ('し', 'ょ') => Some("sho"),
            ('ち', 'ゃ') => Some("cha"),
            ('ち', 'ゅ') => Some("chu"),
            ('ち', 'ぇ') => Some("che"),
            ('ち', 'ょ') => Some("cho"),
            ('に', 'ゃ') => Some("nya"),
            ('に', 'ゅ') => Some("nyu"),
            ('に', 'ょ') => Some("nyo"),
            ('ひ', 'ゃ') => Some("hya"),
            ('ひ', 'ゅ') => Some("hyu"),
            ('ひ', 'ょ') => Some("hyo"),
            ('み', 'ゃ') => Some("mya"),
            ('み', 'ゅ') => Some("myu"),
            ('み', 'ょ') => Some("myo"),
            ('り', 'ゃ') => Some("rya"),
            ('り', 'ゅ') => Some("ryu"),
            ('り', 'ょ') => Some("ryo"),
            ('ぎ', 'ゃ') => Some("gya"),
            ('ぎ', 'ゅ') => Some("gyu"),
            ('ぎ', 'ょ') => Some("gyo"),
            ('じ', 'ゃ') => Some("ja"),
            ('じ', 'ゅ') => Some("ju"),
            ('じ', 'ぇ') => Some("je"),
            ('じ', 'ょ') => Some("jo"),
            ('ぢ', 'ゃ') => Some("ja"),
            ('ぢ', 'ゅ') => Some("ju"),
            ('ぢ', 'ょ') => Some("jo"),
            ('び', 'ゃ') => Some("bya"),
            ('び', 'ゅ') => Some("byu"),
            ('び', 'ょ') => Some("byo"),
            ('ぴ', 'ゃ') => Some("pya"),
            ('ぴ', 'ゅ') => Some("pyu"),
            ('ぴ', 'ょ') => Some("pyo"),
            // Extended loanword digraphs
            ('ふ', 'ぁ') => Some("fa"),
            ('ふ', 'ぃ') => Some("fi"),
            ('ふ', 'ぇ') => Some("fe"),
            ('ふ', 'ぉ') => Some("fo"),
            ('ふ', 'ゅ') => Some("fyu"),
            ('て', 'ぃ') => Some("ti"),
            ('て', 'ゅ') => Some("tyu"),
            ('で', 'ぃ') => Some("di"),
            ('で', 'ゅ') => Some("dyu"),
            ('と', 'ぅ') => Some("tu"),
            ('ど', 'ぅ') => Some("du"),
            ('う', 'ぃ') => Some("wi"),
            ('う', 'ぇ') => Some("we"),
            ('う', 'ぉ') => Some("wo"),
            ('い', 'ぇ') => Some("ye"),
            ('ゔ', 'ぁ') => Some("va"),
            ('ゔ', 'ぃ') => Some("vi"),
            ('ゔ', 'ぇ') => Some("ve"),
            ('ゔ', 'ぉ') => Some("vo"),
            ('ゔ', 'ゅ') => Some("vyu"),
            ('く', 'ぁ') => Some("kwa"),
            ('く', 'ぃ') => Some("kwi"),
            ('く', 'ぇ') => Some("kwe"),
            ('く', 'ぉ') => Some("kwo"),
            ('す', 'ぃ') => Some("si"),
            ('ず', 'ぃ') => Some("zi"),
            ('つ', 'ぁ') => Some("tsa"),
            ('つ', 'ぃ') => Some("tsi"),
            ('つ', 'ぇ') => Some("tse"),
            ('つ', 'ぉ') => Some("tso"),
            _ => None,
        };
        if let Some(s) = di {
            return Some((s, 2));
        }
    }

    let mono: Option<&'static str> = match chars[idx] {
        'あ' | 'ぁ' => Some("a"),
        'い' | 'ぃ' => Some("i"),
        'う' | 'ぅ' => Some("u"),
        'え' | 'ぇ' => Some("e"),
        'お' | 'ぉ' => Some("o"),
        'か' | 'ゕ' => Some("ka"),
        'き' => Some("ki"),
        'く' => Some("ku"),
        'け' | 'ゖ' => Some("ke"),
        'こ' => Some("ko"),
        'さ' => Some("sa"),
        'し' => Some("shi"),
        'す' => Some("su"),
        'せ' => Some("se"),
        'そ' => Some("so"),
        'た' => Some("ta"),
        'ち' => Some("chi"),
        'つ' => Some("tsu"),
        'て' => Some("te"),
        'と' => Some("to"),
        'な' => Some("na"),
        'に' => Some("ni"),
        'ぬ' => Some("nu"),
        'ね' => Some("ne"),
        'の' => Some("no"),
        'は' => Some("ha"),
        'ひ' => Some("hi"),
        'ふ' => Some("fu"),
        'へ' => Some("he"),
        'ほ' => Some("ho"),
        'ま' => Some("ma"),
        'み' => Some("mi"),
        'む' => Some("mu"),
        'め' => Some("me"),
        'も' => Some("mo"),
        'や' | 'ゃ' => Some("ya"),
        'ゆ' | 'ゅ' => Some("yu"),
        'よ' | 'ょ' => Some("yo"),
        'ら' => Some("ra"),
        'り' => Some("ri"),
        'る' => Some("ru"),
        'れ' => Some("re"),
        'ろ' => Some("ro"),
        'わ' | 'ゎ' => Some("wa"),
        'ゐ' => Some("wi"),
        'ゑ' => Some("we"),
        'を' => Some("wo"),
        'が' => Some("ga"),
        'ぎ' => Some("gi"),
        'ぐ' => Some("gu"),
        'げ' => Some("ge"),
        'ご' => Some("go"),
        'ざ' => Some("za"),
        'じ' => Some("ji"),
        'ず' => Some("zu"),
        'ぜ' => Some("ze"),
        'ぞ' => Some("zo"),
        'だ' => Some("da"),
        'ぢ' => Some("ji"),
        'づ' => Some("zu"),
        'で' => Some("de"),
        'ど' => Some("do"),
        'ば' => Some("ba"),
        'び' => Some("bi"),
        'ぶ' => Some("bu"),
        'べ' => Some("be"),
        'ぼ' => Some("bo"),
        'ぱ' => Some("pa"),
        'ぴ' => Some("pi"),
        'ぷ' => Some("pu"),
        'ぺ' => Some("pe"),
        'ぽ' => Some("po"),
        'ゔ' => Some("vu"),
        _ => None,
    };
    mono.map(|s| (s, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hepburn_romaji() {
        assert_eq!(kana_to_romaji("しずむように"), "shizumuyouni");
        assert_eq!(kana_to_romaji("ちょっとまって"), "chottomatte");
        assert_eq!(kana_to_romaji("しんあい"), "shin'ai");
        assert_eq!(kana_to_romaji("パーティー"), "paatii");
        assert_eq!(kana_to_romaji("デュエット"), "dyuetto");
        assert_eq!(kana_to_romaji("イェーイ"), "yeei");
        assert_eq!(kana_to_romaji("一ヶ月"), "一ke月");
    }
}
