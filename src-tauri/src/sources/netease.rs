use regex::Regex;
use reqwest::Client;
use serde_json::Value;

use crate::model::lrc::{
    extract_lrc_offset_ms, merge_companion_lines, parse_companion_lrc, parse_lrc,
};
use crate::model::{LyricLine, LyricType, RubyValidationStatus, SearchCandidate, WordSpan};

use super::{score_candidate_with_aliases, FetchedLyrics};

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

fn thumbnail_url(raw: &str) -> Option<String> {
    let mut url = reqwest::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https") { return None; }
    url.set_scheme("https").ok()?;
    let keep: Vec<_> = url.query_pairs().filter(|(key, _)| key != "param")
        .map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    url.query_pairs_mut().clear().extend_pairs(keep).append_pair("param", "300y300");
    Some(url.into())
}

#[test]
fn thumbnail_url_preserves_release_parameters() {
    assert_eq!(
        thumbnail_url("http://p2.music.126.net/song.jpg?key=a&param=162y162").as_deref(),
        Some("https://p2.music.126.net/song.jpg?key=a&param=300y300")
    );
    assert!(thumbnail_url("").is_none());
}

pub async fn search(
    client: &Client,
    query: &str,
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
) -> Result<Vec<SearchCandidate>, String> {
    let resp = client
        .post("https://music.163.com/api/cloudsearch/pc")
        .header("Referer", "https://music.163.com/")
        .header("User-Agent", UA)
        .form(&[("s", query), ("type", "1"), ("limit", "10"), ("offset", "0")])
        .send()
        .await
        .map_err(|e| format!("网易云搜索请求失败: {e}"))?;

    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("网易云搜索 JSON 解析失败: {e}"))?;

    let songs = val
        .pointer("/result/songs")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::new();
    for s in songs {
        let id = s.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
        if id == 0 {
            continue;
        }
        let title = s
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let artist = s
            .get("ar")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                    .collect::<Vec<_>>()
                    .join(" / ")
            })
            .unwrap_or_default();
        let album = s
            .pointer("/al/name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let duration_ms = s.get("dt").and_then(|v| v.as_u64()).unwrap_or(0);

        let mut title_aliases: Vec<String> = Vec::new();
        for key in ["alia", "tns"] {
            if let Some(arr) = s.get(key).and_then(|v| v.as_array()) {
                for item in arr {
                    if let Some(txt) = item.as_str() {
                        if !txt.trim().is_empty() {
                            title_aliases.push(txt.trim().to_string());
                        }
                    }
                }
            }
        }
        let mut artist_aliases: Vec<String> = Vec::new();
        if let Some(arr) = s.get("ar").and_then(|v| v.as_array()) {
            for a in arr {
                for key in ["alias", "tns"] {
                    if let Some(al) = a.get(key).and_then(|v| v.as_array()) {
                        for item in al {
                            if let Some(txt) = item.as_str() {
                                if !txt.trim().is_empty() {
                                    artist_aliases.push(txt.trim().to_string());
                                }
                            }
                        }
                    }
                }
            }
        }

        let score = score_candidate_with_aliases(
            expected_title,
            expected_artist,
            expected_album,
            expected_duration_ms,
            &title,
            &title_aliases,
            &artist,
            &artist_aliases,
            &album,
            duration_ms,
            true,
        );

        let cover_url = s
            .pointer("/al/picUrl")
            .and_then(|v| v.as_str())
            .and_then(thumbnail_url);

        out.push(SearchCandidate {
            source: "netease".to_string(),
            source_id: id.to_string(),
            title,
            artist,
            album,
            duration_ms,
            has_verbatim_hint: true,
            score,
            cover_url,
            title_aliases,
            artist_aliases,
        });
    }

    out.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(out)
}

pub async fn fetch_lyrics(
    client: &Client,
    song_id: &str,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
) -> Result<FetchedLyrics, String> {
    let resp = client
        .post("https://music.163.com/api/song/lyric/v1")
        .header("Referer", "https://music.163.com/")
        .header("User-Agent", UA)
        .form(&[
            ("id", song_id),
            ("cp", "false"),
            ("tv", "0"),
            ("lv", "0"),
            ("rv", "0"),
            ("kv", "0"),
            ("yv", "0"),
            ("ytv", "0"),
            ("yrv", "0"),
        ])
        .send()
        .await
        .map_err(|e| format!("网易云歌词请求失败: {e}"))?;

    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("网易云歌词 JSON 解析失败: {e}"))?;

    let yrc = val
        .pointer("/yrc/lyric")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let lrc = val
        .pointer("/lrc/lyric")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let tlyric = val
        .pointer("/ytlrc/lyric")
        .or_else(|| val.pointer("/tlyric/lyric"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let romalrc = val
        .pointer("/yromalrc/lyric")
        .or_else(|| val.pointer("/romalrc/lyric"))
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let (mut lines, lyric_type, source_label, offset_ms) = if !yrc.trim().is_empty() {
        let parsed = parse_yrc_content(yrc);
        if !parsed.is_empty() {
            (
                parsed,
                LyricType::Verbatim,
                "netease-yrc".to_string(),
                extract_lrc_offset_ms(yrc),
            )
        } else {
            let p = parse_lrc(lrc);
            (
                p.lines,
                p.lyric_type.unwrap_or(LyricType::Line),
                "netease-lrc".to_string(),
                p.offset_ms,
            )
        }
    } else if !lrc.trim().is_empty() {
        let p = parse_lrc(lrc);
        (
            p.lines,
            p.lyric_type.unwrap_or(LyricType::Line),
            "netease-lrc".to_string(),
            p.offset_ms,
        )
    } else {
        return Err("网易云未返回歌词".to_string());
    };

    if lines.is_empty() {
        return Err("网易云歌词解析结果为空".to_string());
    }

    if !tlyric.trim().is_empty() {
        let pairs = parse_companion_lrc(tlyric);
        merge_companion_lines(&mut lines, &pairs, true);
    }
    if !romalrc.trim().is_empty() {
        let pairs = parse_companion_lrc(romalrc);
        merge_companion_lines(&mut lines, &pairs, false);
    }

    Ok(FetchedLyrics {
        source: source_label,
        source_id: song_id.to_string(),
        title: title.to_string(),
        artist: artist.to_string(),
        album: album.to_string(),
        duration_ms,
        offset_ms,
        lyric_type,
        lines,
        cover_url: None,
    })
}

/// Parse NetEase YRC verbatim format:
/// `[line_start,line_dur](word_start,word_dur,0)word(word_start,word_dur,0)word...`
pub fn parse_yrc_content(content: &str) -> Vec<LyricLine> {
    let line_re = Regex::new(r"^\[(\d+),(\d+)\](.*)$").unwrap();
    let token_re = Regex::new(r"\((\d+),(\d+),\d+\)([^(]*)").unwrap();

    let mut lines = Vec::new();
    for raw in content.lines() {
        let trimmed = raw.trim();
        if trimmed.starts_with('{') {
            // Skip JSON credit metadata lines in YRC
            continue;
        }
        let Some(caps) = line_re.captures(trimmed) else {
            continue;
        };
        let start_ms: u64 = caps[1].parse().unwrap_or(0);
        let duration_ms: u64 = caps[2].parse().unwrap_or(0);
        let body = &caps[3];

        let mut words = Vec::new();
        let mut plain = String::new();
        let mut char_cursor = 0usize;

        for wcap in token_re.captures_iter(body) {
            let w_start: u64 = wcap[1].parse().unwrap_or(start_ms);
            let w_dur: u64 = wcap[2].parse().unwrap_or(0);
            let seg = &wcap[3];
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

        if plain.trim().is_empty() {
            continue;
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
    lines
}
