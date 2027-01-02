mod qrc;
mod search;

pub use qrc::{
    extract_qrc_lyric_content, extract_qrc_meta_tags, looks_like_qrc, parse_qrc_content, parse_qrc_content_checked,
    sanitize_qq_qrc_text,
};
pub use search::{search, search_manual};
pub(crate) use search::search_fallback;
pub(crate) use search::{
    search_album_cover_and_hits_via_smartbox, search_album_covers_via_smartbox, SmartboxAlbumHit,
};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use reqwest::Client;
use serde_json::{json, Value};

use crate::model::lrc::{
    extract_lrc_offset_ms, has_valid_timeline, merge_companion_lines, parse_companion_lrc_checked, map_companion_pairs_offset,
    parse_lrc_checked,
};
use crate::model::LyricType;

use super::qrc_decrypt::decrypt_qrc_hex;
use super::FetchedLyrics;

pub(super) const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

fn check_response_codes(val: &Value) -> Result<(), String> {
    for path in ["/code", "/req/code", "/retcode"] {
        if let Some(code) = val.pointer(path).and_then(Value::as_i64) {
            if matches!(code, 406 | 429 | -460) {
                return Err(format!("rate_limited: QQ音乐 API ({code})"));
            }
            if code != 0 {
                return Err(format!("QQ音乐 API error ({code})"));
            }
        }
    }
    Ok(())
}

pub async fn fetch_lyrics(
    client: &Client,
    source_id: &str,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
) -> Result<FetchedLyrics, String> {
    let (song_id, song_mid) = if let Some((id_str, mid)) = source_id.split_once(':') {
        (id_str.parse::<u64>().unwrap_or(0), mid.to_string())
    } else if let Ok(id_num) = source_id.parse::<u64>() {
        (id_num, String::new())
    } else {
        (0, source_id.to_string())
    };

    let mut plain_fallback: Option<FetchedLyrics> = None;
    let mut failures = Vec::<String>::new();
    let mut capture = |result: Result<FetchedLyrics, String>| {
        result.map_err(|err| { failures.push(err.clone()); err })
    };

    // 1. Primary: musicu.fcg GetPlayLyricInfo (returns encrypted QRC verbatim + trans + roma)
    if let Ok(fetched) =
        capture(fetch_via_musicu(client, song_id, &song_mid, title, artist, album, duration_ms).await)
    {
        if !fetched.lines.is_empty() {
            if has_valid_timeline(&fetched.lines) && fetched.lyric_type != LyricType::Plain {
                return Ok(fetched);
            }
            plain_fallback = Some(fetched);
        }
    }

    // 2. Fallback: classic lyric_download.fcg (encrypted QRC XML)
    if song_id > 0 {
        if let Ok(mut fetched) =
            capture(fetch_via_lyric_download(client, song_id, title, artist, album, duration_ms).await)
        {
            if !fetched.lines.is_empty() {
                fetched.source_id = source_id.to_string();
                if has_valid_timeline(&fetched.lines) && fetched.lyric_type != LyricType::Plain {
                    return Ok(fetched);
                }
                if plain_fallback.is_none() {
                    plain_fallback = Some(fetched);
                }
            }
        }
    }

    // 3. Final QQ fallback: fcg_query_lyric_new.fcg (base64 standard LRC + trans)
    if !song_mid.is_empty() {
        if let Ok(mut fetched) =
            capture(fetch_via_fcg_lrc(client, &song_mid, title, artist, album, duration_ms).await)
        {
            if !fetched.lines.is_empty() {
                fetched.source_id = source_id.to_string();
                if has_valid_timeline(&fetched.lines) && fetched.lyric_type != LyricType::Plain {
                    return Ok(fetched);
                }
                if plain_fallback.is_none() {
                    plain_fallback = Some(fetched);
                }
            }
        }
    }

    if let Some(fetched) = plain_fallback {
        return Ok(fetched);
    }

    Err(choose_fetch_error(&failures))
}

fn choose_fetch_error(failures: &[String]) -> String {
    use super::FetchFailureKind::{NetworkError, NotFound, RateLimited};
    // Prefer a verified empty result from any supported lyric endpoint over a
    // later speculative fallback failure. Invalid payloads must not be tagged
    // NotFound by endpoint parsers.
    for kind in [NotFound, RateLimited, NetworkError] {
        if let Some(error) = failures.iter().find(|e| super::classify_provider_error(e) == kind) {
            return error.clone();
        }
    }
    "not_found: QQ音乐未返回有效歌词".to_string()
}

async fn fetch_via_musicu(
    client: &Client,
    song_id: u64,
    song_mid: &str,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
) -> Result<FetchedLyrics, String> {
    let payload = json!({
        "comm": {
            "ct": 11,
            "cv": 13020508,
            "v": 13020508,
            "tmeAppID": "qqmusic",
            "format": "json",
            "uid": "3931641530"
        },
        "req": {
            "module": "music.musichallSong.PlayLyricInfo",
            "method": "GetPlayLyricInfo",
            "param": {
                "crypt": 1,
                "ct": 11,
                "cv": 13020508,
                "lrc_t": 0,
                "qrc": 1,
                "qrc_t": 0,
                "roma": 1,
                "roma_t": 0,
                "songID": song_id,
                "songMID": song_mid,
                "songName": STANDARD.encode(title.as_bytes()),
                "singerName": STANDARD.encode(artist.as_bytes()),
                "albumName": STANDARD.encode(album.as_bytes()),
                "trans": 1,
                "trans_t": 0,
                "type": 0
            }
        }
    });

    let resp = client
        .post("https://u.y.qq.com/cgi-bin/musicu.fcg")
        .header("Referer", "https://y.qq.com/")
        .header("Origin", "https://y.qq.com")
        .header("User-Agent", UA)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("GetPlayLyricInfo 请求失败: {e}"))?;

    let val: Value = super::response_json(resp)
        .await
        .map_err(|e| format!("GetPlayLyricInfo JSON 解析失败: {e}"))?;

    check_response_codes(&val)?;
    let data = val
        .pointer("/req/data")
        .filter(|value| value.is_object())
        .ok_or_else(|| "GetPlayLyricInfo 缺少 data 字段".to_string())?;

    let raw_lyric = data.get("lyric").and_then(|v| v.as_str()).unwrap_or("");
    let raw_trans = data.get("trans").and_then(|v| v.as_str()).unwrap_or("");
    let raw_roma = data.get("roma").and_then(|v| v.as_str()).unwrap_or("");

    let decoded_lyric = decode_qq_field(raw_lyric)?;
    let decoded_trans = decode_qq_field(raw_trans).unwrap_or_default();
    let decoded_roma = decode_qq_field(raw_roma).unwrap_or_default();

    build_qq_lyrics(
        &format!("{}:{}", song_id, song_mid),
        title,
        artist,
        album,
        duration_ms,
        &decoded_lyric,
        &decoded_trans,
        &decoded_roma,
    )
}

async fn fetch_via_lyric_download(
    client: &Client,
    song_id: u64,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
) -> Result<FetchedLyrics, String> {
    let url = format!(
        "https://c.y.qq.com/qqmusic/fcgi-bin/lyric_download.fcg?version=15&miniversion=82&lrctype=4&musicid={}",
        song_id
    );
    let resp = client
        .get(&url)
        .header("Referer", "https://y.qq.com/")
        .header("User-Agent", UA)
        .send()
        .await
        .map_err(|e| format!("lyric_download 请求失败: {e}"))?;
    let body = String::from_utf8_lossy(&super::response_bytes(resp).await?).into_owned();

    let raw_lyric = extract_xml_cdata(&body, "content")
        .ok_or_else(|| "lyric_download 缺少 content 字段".to_string())?;
    let raw_trans = extract_xml_cdata(&body, "contentts").unwrap_or_default();
    let raw_roma = extract_xml_cdata(&body, "contentroma").unwrap_or_default();

    let decoded_lyric = decode_qq_field(&raw_lyric)?;
    let decoded_trans = decode_qq_field(&raw_trans).unwrap_or_default();
    let decoded_roma = decode_qq_field(&raw_roma).unwrap_or_default();

    build_qq_lyrics(
        &song_id.to_string(),
        title,
        artist,
        album,
        duration_ms,
        &decoded_lyric,
        &decoded_trans,
        &decoded_roma,
    )
}

async fn fetch_via_fcg_lrc(
    client: &Client,
    song_mid: &str,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
) -> Result<FetchedLyrics, String> {
    let resp = client
        .get("https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg")
        .query(&[("songmid", song_mid), ("format", "json"), ("nobase64", "0")])
        .header("Referer", "https://y.qq.com/")
        .header("User-Agent", UA)
        .send()
        .await
        .map_err(|e| format!("fcg_query_lyric_new 请求失败: {e}"))?;
    let val: Value = super::response_json(resp).await.map_err(|e| e.to_string())?;

    check_response_codes(&val)?;
    if !val.is_object() || (val.get("lyric").is_none()
        && val.get("code").and_then(Value::as_i64) != Some(0)
        && val.get("retcode").and_then(Value::as_i64) != Some(0)) {
        return Err("fcg_query_lyric_new returned an invalid response".into());
    }
    let lrc_b64 = val.get("lyric").and_then(|v| v.as_str()).unwrap_or("");
    let trans_b64 = val.get("trans").and_then(|v| v.as_str()).unwrap_or("");

    let lrc = qrc::unescape_xml(&decode_base64_utf8(lrc_b64)
        .ok_or_else(|| "fcg_query_lyric_new returned invalid base64 lyrics".to_string())?);
    let trans = qrc::unescape_xml(&decode_base64_utf8(trans_b64).unwrap_or_default());

    build_qq_lyrics(
        song_mid,
        title,
        artist,
        album,
        duration_ms,
        &lrc,
        &trans,
        "",
    )
}

fn decode_qq_field(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if trimmed.starts_with('[') || trimmed.starts_with("<?xml") || trimmed.starts_with("<QrcInfos") {
        return Ok(trimmed.to_string());
    }
    // Check if hex-encoded encrypted QRC
    if trimmed.len() >= 16
        && trimmed.len() % 2 == 0
        && trimmed.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return decrypt_qrc_hex(trimmed);
    }
    // Otherwise try base64
    if let Some(decoded) = decode_base64_utf8(trimmed) {
        return Ok(decoded);
    }
    Ok(trimmed.to_string())
}

fn decode_base64_utf8(s: &str) -> Option<String> {
    let bytes = STANDARD.decode(s.trim()).ok()?;
    String::from_utf8(bytes).ok()
}

fn extract_xml_cdata(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{}>", tag);
    let close = format!("</{}>", tag);
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    let inner = xml[start..end].trim();
    let cleaned = inner
        .strip_prefix("<![CDATA[")
        .and_then(|s| s.strip_suffix("]]>"))
        .unwrap_or(inner);
    Some(cleaned.trim().to_string())
}

pub(super) fn build_qq_lyrics(
    source_id: &str,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
    lyric_text: &str,
    trans_text: &str,
    roma_text: &str,
) -> Result<FetchedLyrics, String> {
    let content = extract_qrc_lyric_content(lyric_text);
    let (mut lines, lyric_type, source_label, offset_ms) = if looks_like_qrc(&content) {
        let parsed = parse_qrc_content_checked(&content)?;
        if !parsed.is_empty() {
            let off = extract_lrc_offset_ms(&content);
            let off = off.or_else(|| extract_lrc_offset_ms(lyric_text));
            (parsed, LyricType::Verbatim, "qqmusic-qrc".to_string(), off)
        } else {
            let lrc = parse_lrc_checked(&content)?;
            (
                lrc.lines,
                lrc.lyric_type.unwrap_or(LyricType::Line),
                "qqmusic-lrc".to_string(),
                lrc.offset_ms,
            )
        }
    } else {
        let lrc = parse_lrc_checked(&content)?;
        (
            lrc.lines,
            lrc.lyric_type.unwrap_or(LyricType::Line),
            "qqmusic-lrc".to_string(),
            lrc.offset_ms,
        )
    };

    if lines.is_empty() {
        return Err("not_found: QQ音乐歌词内容为空".to_string());
    }

    // Downgrade pseudo-LRC (e.g. every line stamped `[00:00.00]`) to `Plain` so the
    // waterfall knows this source has no valid timeline and can try NetEase instead!
    let final_type = if has_valid_timeline(&lines) {
        lyric_type
    } else {
        LyricType::Plain
    };

    // Merge translation
    if !trans_text.trim().is_empty() {
        let trans_content = extract_qrc_lyric_content(trans_text);
        let trans_pairs = (|| -> Result<Vec<(u64, String)>, String> { Ok(if looks_like_qrc(&trans_content) {
            parse_qrc_content_checked(&trans_content)?
                .into_iter()
                .map(|l| (l.start_ms, l.text))
                .collect::<Vec<_>>()
        } else {
            parse_companion_lrc_checked(&trans_content)?
        }) })().unwrap_or_else(|err| { eprintln!("Ignoring invalid QQ companion: {err}"); Vec::new() });
        let trans_pairs = map_companion_pairs_offset(trans_pairs, extract_lrc_offset_ms(&trans_content), offset_ms);
        let filtered: Vec<(u64, String)> = trans_pairs
            .into_iter()
            .map(|(ts, t)| (ts, sanitize_qq_qrc_text(&t)))
            .filter(|(_, t)| !t.is_empty() && t != "//")
            .collect();
        merge_companion_lines(&mut lines, &filtered, true);
    }

    // Merge official romaji/transliteration
    if !roma_text.trim().is_empty() {
        let roma_content = extract_qrc_lyric_content(roma_text);
        let roma_pairs = (|| -> Result<Vec<(u64, String)>, String> { Ok(if looks_like_qrc(&roma_content) {
            parse_qrc_content_checked(&roma_content)?
                .into_iter()
                .map(|l| (l.start_ms, l.text.trim().to_string()))
                .collect::<Vec<_>>()
        } else {
            parse_companion_lrc_checked(&roma_content)?
        }) })().unwrap_or_else(|err| { eprintln!("Ignoring invalid QQ companion: {err}"); Vec::new() });
        let roma_pairs = map_companion_pairs_offset(roma_pairs, extract_lrc_offset_ms(&roma_content), offset_ms);
        let filtered: Vec<(u64, String)> = roma_pairs
            .into_iter()
            .map(|(ts, t)| (ts, sanitize_qq_qrc_text(&t)))
            .filter(|(_, t)| !t.is_empty() && t != "//")
            .collect();
        merge_companion_lines(&mut lines, &filtered, false);
    }

    Ok(FetchedLyrics {
        source: source_label,
        source_id: source_id.to_string(),
        title: title.to_string(),
        artist: artist.to_string(),
        album: album.to_string(),
        duration_ms,
        offset_ms,
        lyric_type: final_type,
        lines,
        cover_url: None,
    })
}

#[test]
fn oversized_online_lrc_is_rejected_instead_of_truncated() {
    let text = format!("[00:01]A\n[00:02]{}\n[00:03]B\n[00:07]C", "x".repeat(33_000));
    assert!(build_qq_lyrics("1", "Song", "Artist", "", 0, &text, "", "").is_err());
}

#[test]
fn valid_empty_qq_lyric_is_not_a_network_failure() {
    let error = build_qq_lyrics("123:mid", "Fixture", "Artist", "", 180_000, "", "", "")
        .unwrap_err();
    assert_eq!(super::classify_provider_error(&error), super::FetchFailureKind::NotFound);
    assert_eq!(choose_fetch_error(&["rate_limited: QQ音乐 API (429)".into(), error.clone()]), error);
    let error = check_response_codes(&json!({"code":0,"req":{"code":429}})).unwrap_err();
    assert_eq!(super::classify_provider_error(&error), super::FetchFailureKind::RateLimited);
    assert!(check_response_codes(&json!({"code":0,"req":{"code":0}})).is_ok());
}
