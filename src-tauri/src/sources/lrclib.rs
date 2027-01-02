use reqwest::Client;
use serde_json::Value;

use crate::model::lrc::parse_lrc_checked;
use crate::model::{LyricType, SearchCandidate};

use super::{score_candidate, FetchedLyrics};

pub async fn search(
    client: &Client,
    query: &str,
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
) -> Result<Vec<SearchCandidate>, String> {
    let resp = client
        .get("https://lrclib.net/api/search")
        .header("User-Agent", "LrcStudio/0.1.0")
        .query(&[("q", query)])
        .send()
        .await
        .map_err(|e| format!("LRCLIB 搜索失败: {e}"))?;

    let items: Vec<Value> = super::response_json(resp)
        .await
        .map_err(|e| format!("LRCLIB JSON 解析失败: {e}"))?;

    let mut out = Vec::new();
    for item in items.into_iter().take(10) {
        let id = item.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
        if id == 0 {
            continue;
        }
        let title = item
            .get("trackName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let artist = item
            .get("artistName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let album = item
            .get("albumName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let duration_ms = item
            .get("duration")
            .and_then(|v| v.as_f64())
            .filter(|d| d.is_finite() && *d >= 0.0)
            .map(|d| (d * 1000.0).min(u64::MAX as f64) as u64)
            .unwrap_or(0);
        let has_synced = item
            .get("syncedLyrics")
            .and_then(|v| v.as_str())
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);

        let mut score = score_candidate(
            expected_title,
            expected_artist,
            expected_album,
            expected_duration_ms,
            &title,
            &artist,
            &album,
            duration_ms,
            false,
        );
        if !has_synced {
            score -= 15.0;
        }

        out.push(SearchCandidate {
            source: "lrclib".to_string(),
            source_id: id.to_string(),
            title,
            artist,
            album,
            duration_ms,
            has_verbatim_hint: false,
            score,
            cover_url: None,
            title_aliases: Vec::new(),
            artist_aliases: Vec::new(),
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
    id: &str,
    title: &str,
    artist: &str,
    album: &str,
    duration_ms: u64,
) -> Result<FetchedLyrics, String> {
    let id = id.parse::<u64>().map_err(|_| "Invalid LRCLIB track ID")?;
    let url = format!("https://lrclib.net/api/get/{id}");
    let resp = client
        .get(&url)
        .header("User-Agent", "LrcStudio/0.1.0")
        .send()
        .await
        .map_err(|e| format!("LRCLIB 获取歌词失败: {e}"))?;

    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        return Err("not_found: LRCLIB 未包含歌词内容".to_string());
    }
    let item: Value = super::response_json(resp)
        .await
        .map_err(|e| format!("LRCLIB JSON 解析失败: {e}"))?;

    let synced = item
        .get("syncedLyrics")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let plain = item
        .get("plainLyrics")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let content = if !synced.trim().is_empty() {
        synced
    } else if !plain.trim().is_empty() {
        plain
    } else {
        return Err("not_found: LRCLIB 未包含歌词内容".to_string());
    };

    let parsed = parse_lrc_checked(content)?;
    if parsed.lines.is_empty() {
        return Err("not_found: LRCLIB 歌词解析为空".to_string());
    }

    Ok(FetchedLyrics {
        source: "lrclib".to_string(),
        source_id: id.to_string(),
        title: title.to_string(),
        artist: artist.to_string(),
        album: album.to_string(),
        duration_ms,
        offset_ms: parsed.offset_ms,
        lyric_type: parsed.lyric_type.unwrap_or(LyricType::Line),
        lines: parsed.lines,
        cover_url: None,
    })
}
