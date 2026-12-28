use base64::{engine::general_purpose::STANDARD, Engine as _};
use regex::Regex;
use reqwest::Client;
use serde_json::{json, Value};

use crate::model::lrc::{
    extract_lrc_offset_ms, has_valid_timeline, merge_companion_lines, parse_companion_lrc,
    parse_lrc,
};
use crate::model::{LyricLine, LyricType, RubyValidationStatus, SearchCandidate, WordSpan};

use super::qrc_decrypt::decrypt_qrc_hex;
use super::{score_candidate, FetchedLyrics};

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

pub async fn search(
    client: &Client,
    query: &str,
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
) -> Result<Vec<SearchCandidate>, String> {
    let mut results = search_via_smartbox(
        client,
        query,
        expected_title,
        expected_artist,
        expected_album,
        expected_duration_ms,
    )
    .await
    .unwrap_or_default();

    // If combined query returned empty, try cleaned core title
    let clean_t = super::clean_title_for_search(expected_title);
    if results.is_empty() && !clean_t.is_empty() && clean_t != query.trim() {
        if let Ok(extra) = search_via_smartbox(
            client,
            &clean_t,
            expected_title,
            expected_artist,
            expected_album,
            expected_duration_ms,
        )
        .await
        {
            results.extend(extra);
        }
    }

    if results.is_empty() {
        if let Ok(extra) = search_via_musicu(
            client,
            query,
            expected_title,
            expected_artist,
            expected_album,
            expected_duration_ms,
        )
        .await
        {
            results.extend(extra);
        }
    }

    // Deduplicate before enriching
    let mut seen = std::collections::HashSet::new();
    results.retain(|c| seen.insert(c.source_id.clone()));

    // Only enrich candidates that have genuine title similarity (skip unrelated pinyin hits)
    // so search stays super fast (~150ms) while still verifying album & duration!
    let mut enrich_indices: Vec<usize> = Vec::new();
    for (idx, cand) in results.iter().enumerate() {
        if enrich_indices.len() >= 3 {
            break;
        }
        if (cand.album.is_empty() || cand.duration_ms == 0)
            && super::title_similarity(expected_title, &cand.title) >= 0.45
        {
            enrich_indices.push(idx);
        }
    }

    let mut handles = Vec::with_capacity(enrich_indices.len());
    for &idx in &enrich_indices {
        let c = client.clone();
        let sid = results[idx].source_id.clone();
        handles.push((
            idx,
            tokio::spawn(async move { fetch_song_detail(&c, &sid).await }),
        ));
    }

    for (idx, h) in handles {
        if let Ok(Ok((al, dur, singers, cover_url))) = h.await {
            if let Some(cand) = results.get_mut(idx) {
                if !al.is_empty() {
                    cand.album = al;
                }
                if dur > 0 {
                    cand.duration_ms = dur;
                }
                if !singers.is_empty() {
                    cand.artist = singers;
                }
                if cover_url.is_some() {
                    cand.cover_url = cover_url;
                }
                cand.score = score_candidate(
                    expected_title,
                    expected_artist,
                    expected_album,
                    expected_duration_ms,
                    &cand.title,
                    &cand.artist,
                    &cand.album,
                    cand.duration_ms,
                    true,
                );
            }
        }
    }

    results.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(results)
}

async fn fetch_song_detail(
    client: &Client,
    source_id: &str,
) -> Result<(String, u64, String, Option<String>), String> {
    let (song_id, song_mid) = source_id.split_once(':').unwrap_or((source_id, ""));
    let song_id_num = song_id.parse::<u64>().unwrap_or(0);
    let payload = json!({
        "comm": { "ct": 11, "cv": 13020508, "format": "json" },
        "req": {
            "module": "music.pf_song_detail_svr",
            "method": "get_song_detail_yqq",
            "param": {
                "song_id": song_id_num,
                "song_mid": song_mid
            }
        }
    });

    let resp = client
        .post("https://u.y.qq.com/cgi-bin/musicu.fcg")
        .timeout(std::time::Duration::from_millis(1800))
        .header("Referer", "https://y.qq.com/")
        .header("User-Agent", UA)
        .json(&payload)
        .send()
        .await
        .map_err(|e| e.to_string())?;

    let val: Value = resp.json().await.map_err(|e| e.to_string())?;
    let ti = val
        .pointer("/req/data/track_info")
        .ok_or_else(|| "no track_info".to_string())?;

    let album = ti
        .pointer("/album/name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let album_mid = ti
        .pointer("/album/mid")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let cover_url = if !album_mid.is_empty() {
        Some(format!(
            "https://y.gtimg.cn/music/photo_new/T002R300x300M000{}.jpg",
            album_mid
        ))
    } else {
        None
    };
    let duration_ms = ti.get("interval").and_then(|v| v.as_u64()).unwrap_or(0) * 1000;
    let singers = ti
        .get("singer")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|s| s.get("name").and_then(|n| n.as_str()))
                .collect::<Vec<_>>()
                .join(" / ")
        })
        .unwrap_or_default();

    Ok((album, duration_ms, singers, cover_url))
}

async fn search_via_smartbox(
    client: &Client,
    query: &str,
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
) -> Result<Vec<SearchCandidate>, String> {
    let resp = client
        .get("https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg")
        .header("Referer", "https://y.qq.com/")
        .header("User-Agent", UA)
        .query(&[("key", query), ("format", "json")])
        .send()
        .await
        .map_err(|e| format!("QQ音乐 smartbox 搜索失败: {e}"))?;

    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("QQ音乐 smartbox JSON 解析失败: {e}"))?;

    let list = val
        .pointer("/data/song/itemlist")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut results = Vec::new();
    for item in list {
        let id = item
            .get("id")
            .and_then(|v| v.as_str().and_then(|s| s.parse::<u64>().ok()).or_else(|| v.as_u64()))
            .unwrap_or(0);
        let mid = item
            .get("mid")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if id == 0 && mid.is_empty() {
            continue;
        }
        let title = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let artist = item
            .get("singer")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let score = score_candidate(
            expected_title,
            expected_artist,
            expected_album,
            expected_duration_ms,
            &title,
            &artist,
            "",
            0,
            true,
        );

        results.push(SearchCandidate {
            source: "qqmusic".to_string(),
            source_id: format!("{}:{}", id, mid),
            title,
            artist,
            album: String::new(),
            duration_ms: 0,
            has_verbatim_hint: true,
            score,
            cover_url: None,
            title_aliases: Vec::new(),
            artist_aliases: Vec::new(),
        });
    }
    Ok(results)
}

async fn search_via_musicu(
    client: &Client,
    query: &str,
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
) -> Result<Vec<SearchCandidate>, String> {
    let payload = json!({
        "comm": {
            "ct": 11,
            "cv": 13020508,
            "v": 13020508,
            "tmeAppID": "qqmusic",
            "format": "json",
            "inCharset": "utf-8",
            "outCharset": "utf-8",
            "uid": "3931641530"
        },
        "req": {
            "module": "music.search.SearchCgiService",
            "method": "DoSearchForQQMusicDesktop",
            "param": {
                "query": query,
                "search_type": 0,
                "num_per_page": 12,
                "page_num": 1,
                "remoteplace": "txt.qqmusic.top"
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
        .map_err(|e| format!("QQ音乐搜索请求失败: {e}"))?;

    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("QQ音乐搜索 JSON 解析失败: {e}"))?;

    let list = val
        .pointer("/req/data/body/song/list")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut results = Vec::new();
    for item in list {
        let id = item.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
        let mid = item
            .get("mid")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if id == 0 && mid.is_empty() {
            continue;
        }
        let title = item
            .get("name")
            .or_else(|| item.get("title"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let artist = item
            .get("singer")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s.get("name").and_then(|n| n.as_str()))
                    .collect::<Vec<_>>()
                    .join(" / ")
            })
            .unwrap_or_default();
        let album = item
            .pointer("/album/name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let duration_ms = item.get("interval").and_then(|v| v.as_u64()).unwrap_or(0) * 1000;

        let score = score_candidate(
            expected_title,
            expected_artist,
            expected_album,
            expected_duration_ms,
            &title,
            &artist,
            &album,
            duration_ms,
            true,
        );

        let album_mid = item
            .pointer("/album/mid")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let cover_url = if !album_mid.is_empty() {
            Some(format!(
                "https://y.gtimg.cn/music/photo_new/T002R300x300M000{}.jpg",
                album_mid
            ))
        } else {
            None
        };

        results.push(SearchCandidate {
            source: "qqmusic".to_string(),
            source_id: format!("{}:{}", id, mid),
            title,
            artist,
            album,
            duration_ms,
            has_verbatim_hint: true,
            score,
            cover_url,
            title_aliases: Vec::new(),
            artist_aliases: Vec::new(),
        });
    }
    Ok(results)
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

    // 1. Primary: musicu.fcg GetPlayLyricInfo (returns encrypted QRC verbatim + trans + roma)
    if let Ok(fetched) =
        fetch_via_musicu(client, song_id, &song_mid, title, artist, album, duration_ms).await
    {
        if !fetched.lines.is_empty() {
            return Ok(fetched);
        }
    }

    // 2. Fallback: classic lyric_download.fcg (encrypted QRC XML)
    if song_id > 0 {
        if let Ok(fetched) =
            fetch_via_lyric_download(client, song_id, title, artist, album, duration_ms).await
        {
            if !fetched.lines.is_empty() {
                return Ok(fetched);
            }
        }
    }

    // 3. Final QQ fallback: fcg_query_lyric_new.fcg (base64 standard LRC + trans)
    if !song_mid.is_empty() {
        if let Ok(fetched) =
            fetch_via_fcg_lrc(client, &song_mid, title, artist, album, duration_ms).await
        {
            if !fetched.lines.is_empty() {
                return Ok(fetched);
            }
        }
    }

    Err("QQ音乐未返回有效歌词".to_string())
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

    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("GetPlayLyricInfo JSON 解析失败: {e}"))?;

    let data = val
        .pointer("/req/data")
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
    let body = resp.text().await.map_err(|e| e.to_string())?;

    let raw_lyric = extract_xml_cdata(&body, "content").unwrap_or_default();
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
    let url = format!(
        "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg?songmid={}&format=json&nobase64=0",
        song_mid
    );
    let resp = client
        .get(&url)
        .header("Referer", "https://y.qq.com/")
        .header("User-Agent", UA)
        .send()
        .await
        .map_err(|e| format!("fcg_query_lyric_new 请求失败: {e}"))?;
    let val: Value = resp.json().await.map_err(|e| e.to_string())?;

    let lrc_b64 = val.get("lyric").and_then(|v| v.as_str()).unwrap_or("");
    let trans_b64 = val.get("trans").and_then(|v| v.as_str()).unwrap_or("");

    let lrc = decode_base64_utf8(lrc_b64).unwrap_or_default();
    let trans = decode_base64_utf8(trans_b64).unwrap_or_default();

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
    if trimmed.len() >= 16 && trimmed.len() % 2 == 0 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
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

pub fn extract_qrc_lyric_content(text: &str) -> String {
    if !text.contains("LyricContent=") {
        return text.to_string();
    }
    // Some QRC writers leave literal quotes in the lyrics. Only a quote at
    // the end of the attribute can close it, never a quote inside a word.
    if let Some(pos) = text.find("LyricContent=\"") {
        let rest = &text[pos + "LyricContent=\"".len()..];
        static END: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
            Regex::new(r#""(?:\s*/?>|\s+[A-Za-z_:][\w:.-]*\s*=\s*["']|\s*\z)"#).unwrap()
        });
        if let Some(end) = END.find(rest) {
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
    for raw in content.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("[ti:").and_then(|s| s.strip_suffix(']')) {
            let v = rest.trim();
            if !v.is_empty() {
                ti = Some(v.to_string());
            }
        } else if let Some(rest) = line.strip_prefix("[ar:").and_then(|s| s.strip_suffix(']')) {
            let v = rest.trim();
            if !v.is_empty() {
                ar = Some(v.to_string());
            }
        } else if let Some(rest) = line.strip_prefix("[al:").and_then(|s| s.strip_suffix(']')) {
            let v = rest.trim();
            if !v.is_empty() {
                al = Some(v.to_string());
            }
        }
    }
    (ti, ar, al)
}

fn unescape_xml(s: &str) -> String {
    s.replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&#34;", "\"")
        .replace("&#x22;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .replace("&#10;", "\n")
        .replace("&#13;", "")
}

fn build_qq_lyrics(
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
        let parsed = parse_qrc_content(&content);
        if !parsed.is_empty() {
            let off = extract_lrc_offset_ms(&content);
            let off = off.or_else(|| extract_lrc_offset_ms(lyric_text));
            (parsed, LyricType::Verbatim, "qqmusic-qrc".to_string(), off)
        } else {
            let lrc = parse_lrc(&content);
            (
                lrc.lines,
                lrc.lyric_type.unwrap_or(LyricType::Line),
                "qqmusic-lrc".to_string(),
                lrc.offset_ms,
            )
        }
    } else {
        let lrc = parse_lrc(&content);
        (
            lrc.lines,
            lrc.lyric_type.unwrap_or(LyricType::Line),
            "qqmusic-lrc".to_string(),
            lrc.offset_ms,
        )
    };

    if lines.is_empty() {
        return Err("QQ音乐歌词内容为空".to_string());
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
        let trans_pairs = if looks_like_qrc(&trans_content) {
            parse_qrc_content(&trans_content)
                .into_iter()
                .map(|l| (l.start_ms, l.text))
                .collect::<Vec<_>>()
        } else {
            parse_companion_lrc(&trans_content)
        };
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
        let roma_pairs = if looks_like_qrc(&roma_content) {
            parse_qrc_content(&roma_content)
                .into_iter()
                .map(|l| (l.start_ms, l.text.trim().to_string()))
                .collect::<Vec<_>>()
        } else {
            parse_companion_lrc(&roma_content)
        };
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

/// Strip orphan QQ Music QRC timing artifacts such as `(14974,283)` or `<14974,283>`
/// that frequently leak into QQ's `roma` / `trans` / `lyric` payloads (e.g. English lines
/// inside K-pop songs like `Gee`), while preserving legitimate parenthesized lyrics like `(Yeah)`.
pub fn sanitize_qq_qrc_text(text: &str) -> String {
    let timing_paren_re = Regex::new(r"\(\s*\d+\s*,\s*\d+(?:\s*,\s*\d+)?\s*\)").unwrap();
    let timing_angle_re = Regex::new(r"<\s*\d+\s*,\s*\d+(?:\s*,\s*\d+)?\s*>").unwrap();
    let step1 = timing_paren_re.replace_all(text, "");
    let step2 = timing_angle_re.replace_all(&step1, "");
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
    let re = Regex::new(r"(?m)^\[\d+,\d+\]").unwrap();
    re.is_match(content)
}

/// Parse QQ Music QRC content format:
/// `[line_start_ms,line_dur_ms]字(word_start_ms,word_dur_ms)词(word_start_ms,word_dur_ms)...`
pub fn parse_qrc_content(content: &str) -> Vec<LyricLine> {
    let line_re = Regex::new(r"^\[(\d+),(\d+)\](.*)$").unwrap();
    let word_re = Regex::new(r"(.*?)\((\d+),(\d+)\)").unwrap();

    let mut lines = Vec::new();
    for raw in content.lines() {
        let trimmed = raw.trim();
        let Some(caps) = line_re.captures(trimmed) else {
            continue;
        };
        let start_ms: u64 = caps[1].parse().unwrap_or(0);
        let duration_ms: u64 = caps[2].parse().unwrap_or(0);
        let body = &caps[3];

        let mut words = Vec::new();
        let mut plain = String::new();
        let mut char_cursor = 0usize;

        let mut consumed = 0;
        for wcap in word_re.captures_iter(body) {
            consumed = wcap.get(0).unwrap().end();
            let seg = &wcap[1];
            let w_start: u64 = wcap[2].parse().unwrap_or(start_ms);
            let w_dur: u64 = wcap[3].parse().unwrap_or(0);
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
                    let gap = if suffix.starts_with(char::is_whitespace) { " " } else { "" };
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
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paired_external_qrc_roundtrip() {
        let (Ok(main), Ok(trans)) = (std::env::var("LRCSTUDIO_TEST_QRC"), std::env::var("LRCSTUDIO_TEST_QRC_TRANS")) else {
            return;
        };
        let read = |p| crate::commands::decrypt_local_qrc(std::fs::read(p).unwrap()).unwrap().content;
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
        for lines in [&song.lines, &loaded.lines] {
            println!("lines={} translated={} last_ms={} last_trans_ms={:?}", lines.len(),
                lines.iter().filter(|l| l.translation.is_some()).count(), lines.last().unwrap().start_ms,
                lines.iter().rev().find(|l| l.translation.is_some()).map(|l| l.start_ms));
        }
        assert_eq!(song.lines.last().unwrap().start_ms, loaded.lines.last().unwrap().start_ms);
        for line in song.lines.iter().filter(|l| l.text.contains('"')) {
            assert!(loaded.lines.iter().any(|l| l.start_ms == line.start_ms && l.text.trim() == line.text.trim()));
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
}
