use regex::Regex;
use reqwest::Client;
use serde_json::Value;

use crate::model::lrc::{
    extract_lrc_offset_ms, merge_companion_lines, parse_companion_lrc_for_target, parse_lrc_checked,
};
use crate::model::{LyricLine, LyricType, RubyValidationStatus, SearchCandidate, WordSpan};

use super::{score_candidate_with_aliases, FetchedLyrics};

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

fn check_response_code(val: &Value) -> Result<(), String> {
    let code = val.get("code").and_then(Value::as_i64)
        .ok_or_else(|| "网易云 API returned no status code".to_string())?;
    if matches!(code, 406 | 429 | -460) { return Err(format!("网易云限流 ({code})")); }
    if code != 200 { return Err(format!("网易云 API error ({code})")); }
    Ok(())
}

fn thumbnail_url(raw: &str) -> Option<String> {
    let mut url = super::catalog_cover_url(raw)?;
    // This adapter only accepts its own CDN.
    if !url.host_str()?.ends_with(".music.126.net") {
        return None;
    }
    let keep: Vec<_> = url.query_pairs().filter(|(key, _)| !key.eq_ignore_ascii_case("param"))
        .map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    url.query_pairs_mut().clear().extend_pairs(keep).append_pair("param", "300y300");
    super::safe_cover_url(url.as_str())
}

#[test]
fn thumbnail_url_preserves_release_parameters() {
    assert_eq!(
        thumbnail_url("http://p2.music.126.net/song.jpg?key=a&param=162y162").as_deref(),
        Some("https://p2.music.126.net/song.jpg?key=a&param=300y300")
    );
    assert!(thumbnail_url("").is_none());
}

fn parse_netease_songs(
    songs: Vec<Value>,
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
) -> Vec<SearchCandidate> {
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
        let artist_arr = s
            .get("ar")
            .or_else(|| s.get("artists"))
            .and_then(|v| v.as_array());
        let artist = artist_arr
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                    .collect::<Vec<_>>()
                    .join(" / ")
            })
            .unwrap_or_default();
        let album = s
            .pointer("/al/name")
            .or_else(|| s.pointer("/album/name"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let duration_ms = s
            .get("dt")
            .or_else(|| s.get("duration"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0);

        let mut title_aliases: Vec<String> = Vec::new();
        for key in ["alia", "tns", "alias", "transNames"] {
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
        if let Some(arr) = artist_arr {
            for a in arr.iter().take(1) {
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
            .or_else(|| s.pointer("/album/picUrl"))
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
    out
}

// A successful empty endpoint is meaningful. A failed speculative fallback
// must not turn it into an apparent outage; a successful fallback can rescue
// an error or an empty result from the primary endpoint.
fn prefer_successful_endpoint<T>(primary: Result<T, String>, fallback: Result<T, String>) -> Result<T, String> {
    match fallback {
        Ok(value) => Ok(value),
        Err(fallback_error) => primary.or_else(|primary_error| {
            if super::classify_provider_error(&fallback_error) == super::FetchFailureKind::RateLimited {
                Err(fallback_error)
            } else {
                Err(primary_error)
            }
        }),
    }
}

async fn search_endpoint(client: &Client, endpoint: &str, query: &str) -> Result<Vec<Value>, String> {
    let resp = client.post(endpoint)
        .header("Referer", "https://music.163.com/")
        .header("Cookie", "os=pc")
        .header("User-Agent", UA)
        .form(&[("s", query), ("type", "1"), ("limit", "15"), ("offset", "0")])
        .send()
        .await
        .map_err(|e| format!("网易云搜索请求失败: {e}"))?;
    let val: Value = super::response_json(resp).await
        .map_err(|e| format!("网易云搜索 JSON 解析失败: {e}"))?;
    check_response_code(&val)?;
    Ok(val.pointer("/result/songs")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default())
}

pub async fn search(
    client: &Client,
    query: &str,
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
) -> Result<Vec<SearchCandidate>, String> {
    let first = search_endpoint(client, "https://music.163.com/api/cloudsearch/pc", query).await;
    let songs = if first.as_ref().is_ok_and(|songs| !songs.is_empty()) {
        first?
    } else {
        let fallback = search_endpoint(client, "https://music.163.com/api/search/get", query).await;
        prefer_successful_endpoint(first, fallback)?
    };

    let mut out = parse_netease_songs(
        songs,
        expected_title,
        expected_artist,
        expected_album,
        expected_duration_ms,
    );

    out.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(out)
}

fn companion<'a>(val: &'a Value, preferred: &str, fallback: &str) -> &'a str {
    [preferred, fallback].into_iter()
        .find_map(|path| val.pointer(path)?.as_str().filter(|s| !s.trim().is_empty()))
        .unwrap_or("")
}

async fn checked_lyric_response(response: Result<reqwest::Response, reqwest::Error>) -> Result<Value, String> {
    let response = response.map_err(|e| format!("网易云歌词请求失败: {e}"))?;
    let val: Value = super::response_json(response).await
        .map_err(|e| format!("网易云歌词 JSON 解析失败: {e}"))?;
    check_response_code(&val)?;
    Ok(val)
}

fn has_lyric_payload(val: &Value) -> bool {
    ["/yrc/lyric", "/lrc/lyric"].iter().any(|path| val.pointer(path)
        .and_then(Value::as_str)
        .is_some_and(|lyric| !lyric.trim().is_empty()))
}

pub async fn fetch_lyrics(
    client: &Client,
    song_id: &str,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
) -> Result<FetchedLyrics, String> {
    let response = client
        .post("https://music.163.com/api/song/lyric/v1")
        .header("Referer", "https://music.163.com/")
        .header("Cookie", "os=pc")
        .header("User-Agent", UA)
        .form(&[
            ("id", song_id),
            ("cp", "false"),
            ("os", "pc"),
            ("tv", "0"),
            ("lv", "0"),
            ("rv", "0"),
            ("kv", "0"),
            ("yv", "0"),
            ("ytv", "0"),
            ("yrv", "0"),
        ])
        .send()
        .await;

    let first = checked_lyric_response(response).await;
    let val = if first.as_ref().is_ok_and(has_lyric_payload) {
        first?
    } else {
        let response = client
            .get("https://music.163.com/api/song/lyric")
            .header("Referer", "https://music.163.com/")
            .header("Cookie", "os=pc")
            .header("User-Agent", UA)
            .query(&[
                ("id", song_id),
                ("lv", "-1"),
                ("kv", "-1"),
                ("tv", "-1"),
                ("rv", "-1"),
            ])
            .send()
            .await;
        let fallback = checked_lyric_response(response).await;
        prefer_successful_endpoint(first, fallback)?
    };

    let yrc = val
        .pointer("/yrc/lyric")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let lrc = val
        .pointer("/lrc/lyric")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let (mut lines, lyric_type, source_label, offset_ms) = if !yrc.trim().is_empty() {
        let parsed = match parse_yrc_content_checked(yrc) {
            Ok(lines) => lines,
            Err(err) if !lrc.trim().is_empty() => { eprintln!("YRC fallback: {err}"); Vec::new() }
            Err(err) => return Err(err),
        };
        let yrc_valid =
            !parsed.is_empty() && crate::model::lrc::has_valid_timeline(&parsed);
        if yrc_valid {
            (
                parsed,
                LyricType::Verbatim,
                "netease-yrc".to_string(),
                extract_lrc_offset_ms(yrc),
            )
        } else if !lrc.trim().is_empty() {
            let p = parse_lrc_checked(lrc)?;
            if !p.lines.is_empty() && crate::model::lrc::has_valid_timeline(&p.lines) {
                (
                    p.lines,
                    p.lyric_type.unwrap_or(LyricType::Line),
                    "netease-lrc".to_string(),
                    p.offset_ms,
                )
            } else if !parsed.is_empty() {
                (
                    parsed,
                    LyricType::Verbatim,
                    "netease-yrc".to_string(),
                    extract_lrc_offset_ms(yrc),
                )
            } else {
                (
                    p.lines,
                    p.lyric_type.unwrap_or(LyricType::Line),
                    "netease-lrc".to_string(),
                    p.offset_ms,
                )
            }
        } else {
            (
                parsed,
                LyricType::Verbatim,
                "netease-yrc".to_string(),
                extract_lrc_offset_ms(yrc),
            )
        }
    } else if !lrc.trim().is_empty() {
        let p = parse_lrc_checked(lrc)?;
        (
            p.lines,
            p.lyric_type.unwrap_or(LyricType::Line),
            "netease-lrc".to_string(),
            p.offset_ms,
        )
    } else {
        return Err("not_found: 网易云未返回歌词".to_string());
    };

    if lines.is_empty() {
        return Err("not_found: 网易云歌词解析结果为空".to_string());
    }

    let (tlyric, romalrc) = if source_label == "netease-yrc" {
        (
            companion(&val, "/ytlrc/lyric", "/tlyric/lyric"),
            companion(&val, "/yromalrc/lyric", "/romalrc/lyric"),
        )
    } else {
        (
            companion(&val, "/tlyric/lyric", "/ytlrc/lyric"),
            companion(&val, "/romalrc/lyric", "/yromalrc/lyric"),
        )
    };

    if !tlyric.trim().is_empty() {
        match parse_companion_lrc_for_target(tlyric, offset_ms) {
            Ok(pairs) => { merge_companion_lines(&mut lines, &pairs, true); }
            Err(err) => eprintln!("Ignoring invalid tlyric: {err}"),
        }
    }
    if !romalrc.trim().is_empty() {
        match parse_companion_lrc_for_target(romalrc, offset_ms) {
            Ok(pairs) => { merge_companion_lines(&mut lines, &pairs, false); }
            Err(err) => eprintln!("Ignoring invalid romalrc: {err}"),
        }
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
    parse_yrc_content_inner(content, false).unwrap_or_default()
}

fn parse_yrc_content_checked(content: &str) -> Result<Vec<LyricLine>, String> {
    crate::model::lrc::validate_native_lyric_input(content)?;
    let lines = parse_yrc_content_inner(content, true)?;
    crate::model::lrc::validate_native_lyric_lines(&lines)?;
    Ok(lines)
}

fn parse_yrc_content_inner(content: &str, strict: bool) -> Result<Vec<LyricLine>, String> {
    use crate::model::lrc::parse_native_timing;
    static LINE_RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"^\[(\d+),(\d+)\](.*)$").unwrap());
    static TOKEN_RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"\((\d+),(\d+),\d+\)").unwrap());

    let mut lines = Vec::new();
    for raw in content.lines() {
        let trimmed = raw.trim();
        if trimmed.starts_with('{') {
            // Skip JSON credit metadata lines in YRC
            continue;
        }
        let Some(caps) = LINE_RE.captures(trimmed) else {
            continue;
        };
        let (start_ms, duration_ms) = parse_native_timing(&caps[1], &caps[2], 0, strict)?;
        let body = &caps[3];

        let mut words = Vec::new();
        let mut plain = String::new();
        let mut char_cursor = 0usize;

        let mut markers = TOKEN_RE.captures_iter(body).peekable();
        while let Some(wcap) = markers.next() {
            let (w_start, w_dur) = parse_native_timing(&wcap[1], &wcap[2], start_ms, strict)?;
            let end = markers.peek().and_then(|c| c.get(0)).map_or(body.len(), |m| m.start());
            let seg = &body[wcap.get(0).unwrap().end()..end];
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
    Ok(lines)
}

#[test]
fn parenthesized_yrc_and_blank_enhanced_companions() {
    let lines = parse_yrc_content("[100,300](100,100,0)(Oh)(200,200,0)test(foo)");
    assert_eq!(lines[0].text, "(Oh)test(foo)");
    assert_eq!(lines[0].words.len(), 2);
    let val = serde_json::json!({"null":null,"empty":" ","ok":"fallback"});
    for path in ["/null","/empty","/missing"] {
        assert_eq!(companion(&val, path, "/ok"), "fallback");
    }
}


#[test]
fn native_yrc_rejects_numeric_overflow_without_zeroing() {
    assert!(parse_yrc_content_checked("[18446744073709551616,100](1,100,0)a").is_err());
    assert!(parse_yrc_content_checked("[1,100](1,18446744073709551616,0)a").is_err());
    assert_eq!(parse_yrc_content_checked("[1,100](1,100,0)a").unwrap()[0].start_ms, 1);
}

#[test]
fn fallback_errors_cannot_replace_a_successful_empty_netease_endpoint() {
    let empty_search: Vec<Value> = Vec::new();
    let limited = check_response_code(&serde_json::json!({"code":-460})).unwrap_err();
    assert_eq!(
        prefer_successful_endpoint(Ok(empty_search), Err(limited.clone())).unwrap(),
        Vec::<Value>::new(),
    );
    let empty_lyric = serde_json::json!({"code":200,"lrc":{"lyric":""}});
    assert!(!has_lyric_payload(&empty_lyric));
    assert_eq!(
        prefer_successful_endpoint(Ok(empty_lyric.clone()), Err(limited.clone())).unwrap(),
        empty_lyric,
    );
    let populated_lyric = serde_json::json!({"code":200,"lrc":{"lyric":"[00:00.00]Test"}});
    assert_eq!(
        prefer_successful_endpoint(Ok(empty_lyric), Ok(populated_lyric.clone())).unwrap(),
        populated_lyric,
    );
    assert_eq!(
        prefer_successful_endpoint(Err(limited), Ok(populated_lyric.clone())).unwrap(),
        populated_lyric,
    );
    assert!(prefer_successful_endpoint::<Value>(Err("timeout".into()), Err("bad json".into())).is_err());
}
