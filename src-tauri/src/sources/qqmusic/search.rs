use reqwest::Client;
use serde_json::{json, Value};

use crate::model::SearchCandidate;

use super::UA;
use crate::sources::{response_json, score_candidate, title_similarity};

#[derive(Debug, Clone)]
pub(crate) struct SmartboxAlbumHit {
    pub name: String,
    pub artist: String,
    pub cover_url: String,
}

fn valid_qq_art_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn album_art(item: &Value) -> Option<String> {
    let id = ["/album/pmid", "/album/mid"]
        .into_iter()
        .filter_map(|path| item.pointer(path)?.as_str())
        .find(|id| valid_qq_art_id(id))?;
    Some(format!(
        "https://y.gtimg.cn/music/photo_new/T002R300x300M000{id}.jpg"
    ))
}

fn art_id_from_smartbox_pic(pic: &str) -> Option<String> {
    let filename = pic.rsplit('/').next()?.strip_suffix(".jpg")?;
    let (_, id) = filename.split_once("M000")?;
    valid_qq_art_id(id).then(|| id.to_string())
}

fn rank_for_details(results: &mut [SearchCandidate], artist: &str) {
    let matches = |item: &SearchCandidate| {
        crate::matching::artist::lead_agreement(artist, &item.artist, &item.artist_aliases)
            == Some(true)
    };
    results.sort_by(|a, b| matches(b).cmp(&matches(a)).then_with(|| b.score.total_cmp(&a.score)));
}

/// Fetches raw album entries from QQ Music's `smartbox_new.fcg` endpoint.
/// Used for both strict album cover lookup and permissive manual/visual cover search.
pub(crate) async fn search_album_covers_via_smartbox(
    client: &Client,
    query: &str,
) -> Vec<SmartboxAlbumHit> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let Ok(resp) = client
        .get("https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg")
        .header("Referer", "https://y.qq.com/")
        .header("User-Agent", UA)
        .query(&[("key", q), ("format", "json")])
        .send()
        .await
    else {
        return Vec::new();
    };
    let Ok(val) = response_json::<Value>(resp).await else {
        return Vec::new();
    };
    let list = val
        .pointer("/data/album/itemlist")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut hits = Vec::new();
    for item in list {
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let artist = item
            .get("singer")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let art_id = item
            .get("pic")
            .and_then(|v| v.as_str())
            .and_then(art_id_from_smartbox_pic)
            .or_else(|| {
                item.get("mid")
                    .and_then(|v| v.as_str())
                    .filter(|id| valid_qq_art_id(id))
                    .map(str::to_string)
            });
        if let Some(id) = art_id {
            let cover_url = format!("https://y.gtimg.cn/music/photo_new/T002R300x300M000{id}.jpg");
            if !hits.iter().any(|h: &SmartboxAlbumHit| h.cover_url == cover_url) {
                hits.push(SmartboxAlbumHit {
                    name,
                    artist,
                    cover_url,
                });
            }
        }
    }
    hits
}

fn pick_unique_strict_album_cover(
    hits: &[SmartboxAlbumHit],
    expected_key: &str,
    artist: &str,
) -> Option<String> {
    let mut urls: Vec<String> = Vec::new();
    for hit in hits {
        if crate::matching::normalize::normalize_album_key(&hit.name) != expected_key {
            continue;
        }
        if crate::matching::artist::lead_agreement(artist, &hit.artist, &[]) != Some(true) {
            continue;
        }
        if !urls.contains(&hit.cover_url) {
            urls.push(hit.cover_url.clone());
        }
    }
    if urls.len() == 1 {
        urls.into_iter().next()
    } else {
        None
    }
}

/// Fetches smartbox album hits ONCE for `album` and simultaneously resolves a strict unique
/// album cover match (only issuing a second request for the paren-stripped album name if needed).
pub(crate) async fn search_album_cover_and_hits_via_smartbox(
    client: &Client,
    album: &str,
    artist: &str,
) -> (Option<String>, Vec<SmartboxAlbumHit>) {
    let clean_al = album.trim();
    if clean_al.is_empty() {
        return (None, Vec::new());
    }
    let primary_hits = search_album_covers_via_smartbox(client, clean_al).await;
    if artist.trim().is_empty() {
        return (None, primary_hits);
    }
    let expected_key = crate::matching::normalize::normalize_album_key(clean_al);
    if expected_key.is_empty() {
        return (None, primary_hits);
    }
    if let Some(url) = pick_unique_strict_album_cover(&primary_hits, &expected_key, artist) {
        return (Some(url), primary_hits);
    }
    let stripped = crate::matching::normalize::strip_trailing_paren(
        &crate::matching::normalize::clean_title_for_search(clean_al),
    );
    if !stripped.is_empty() && !stripped.eq_ignore_ascii_case(clean_al) {
        let extra_hits = search_album_covers_via_smartbox(client, &stripped).await;
        let strict = pick_unique_strict_album_cover(&extra_hits, &expected_key, artist);
        let mut combined = primary_hits;
        for hit in extra_hits {
            if !combined.iter().any(|h| h.cover_url == hit.cover_url) {
                combined.push(hit);
            }
        }
        return (strict, combined);
    }
    (None, primary_hits)
}

fn has_promising_qq_hit(
    results: &[SearchCandidate],
    expected_title: &str,
    expected_artist: &str,
) -> bool {
    results.iter().any(|c| {
        title_similarity(expected_title, &c.title) >= 0.72
            && crate::matching::versions_agree(expected_title, &c.title, 0, 0)
            && !crate::matching::decision::primary_title_conflict(expected_title, &c.title)
            && crate::matching::artist::lead_agreement(
                expected_artist,
                &c.artist,
                &c.artist_aliases,
            ) != Some(false)
    })
}

pub async fn search(
    client: &Client,
    query: &str,
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
) -> Result<Vec<SearchCandidate>, String> {
    search_inner(
        client,
        query,
        expected_title,
        expected_artist,
        expected_album,
        expected_duration_ms,
        false, true,
    )
    .await
}

pub(crate) async fn search_fallback(client: &Client, query: &str, title: &str, artist: &str, album: &str, duration: u64) -> Result<Vec<SearchCandidate>, String> {
    search_inner(client, query, title, artist, album, duration, false, false).await
}

/// Permissive manual search for user-entered queries (Lyric Search & Cover Search):
/// never injects the currently playing SMTC track as fallback smartbox queries, falls back to
/// `musicu` when smartbox returns few results, and enriches up to 6 results regardless of
/// whether the query matches the currently playing track.
pub async fn search_manual(
    client: &Client,
    query: &str,
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
) -> Result<Vec<SearchCandidate>, String> {
    search_inner(
        client,
        query,
        expected_title,
        expected_artist,
        expected_album,
        expected_duration_ms,
        true, false,
    )
    .await
}

#[derive(Default)]
struct SearchAttempts {
    succeeded: bool,
    errors: Vec<String>,
}

impl SearchAttempts {
    fn record(&mut self, outcome: Result<Vec<SearchCandidate>, String>, results: &mut Vec<SearchCandidate>) {
        match outcome {
            Ok(extra) => {
                self.succeeded = true;
                results.extend(extra);
            }
            Err(err) => self.errors.push(err),
        }
    }

    fn check(&self) -> Result<(), String> {
        if self.succeeded {
            Ok(())
        } else {
            let prefix = if self.errors.iter().any(|e|
                crate::sources::classify_provider_error(e) == crate::sources::FetchFailureKind::RateLimited) {
                "rate_limited: "
            } else { "" };
            Err(format!("{prefix}QQ音乐搜索失败: {}", self.errors.join("; ")))
        }
    }
}

async fn search_inner(
    client: &Client,
    query: &str,
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
    manual: bool,
    allow_title_fallback: bool,
) -> Result<Vec<SearchCandidate>, String> {
    let mut results = Vec::new();
    let mut attempts = SearchAttempts::default();
    attempts.record(search_via_smartbox(
        client, query, expected_title, expected_artist, expected_album, expected_duration_ms,
    ).await, &mut results);

    // Full desktop search is needed for title+album queries; smartbox
    // prioritizes title prefixes and usually omits album metadata.
    let album_query = !expected_album.trim().is_empty()
        && query.trim().eq_ignore_ascii_case(
            &format!("{} {}", expected_title.trim(), expected_album.trim()));
    if manual {
        // Derive any smartbox cleanup strictly from the user's own query, never from a different playing track.
        if results.len() < 3 {
            let clean_q = crate::sources::clean_title_for_search(query.trim());
            let mut extra_queries: Vec<String> = Vec::new();
            // Translation fallback is coordinated across sources in search_all.
            // Only simplify explicit credits here; never strip a version qualifier.
            for cand_q in [clean_q.as_str()] {
                let trimmed = cand_q.trim();
                if !trimmed.is_empty()
                    && !trimmed.eq_ignore_ascii_case(query.trim())
                    && !extra_queries.iter().any(|q| q.eq_ignore_ascii_case(trimmed))
                {
                    extra_queries.push(trimmed.to_string());
                }
            }
            for fq in extra_queries.into_iter().take(2) {
                attempts.record(search_via_smartbox(
                    client,
                    &fq,
                    expected_title,
                    expected_artist,
                    expected_album,
                    expected_duration_ms,
                )
                .await, &mut results);
            }
        }
        if results.len() < 4 || album_query {
            attempts.record(tokio::time::timeout(
                std::time::Duration::from_millis(2500),
                search_via_musicu(
                    client,
                    query,
                    expected_title,
                    expected_artist,
                    expected_album,
                    expected_duration_ms,
                ),
            )
            .await.unwrap_or_else(|_| Err("QQ音乐 musicu search timed out".into())), &mut results);
        }
    } else {
        // QQ Music `smartbox_new.fcg` is a title-centric prefix/substring lookup:
        // - Adding an artist or album name after the title frequently returns 0 hits (e.g. `地球儀 米津玄師`).
        // - Tracks whose QQ title embeds `(feat. ...)` often need the literal title WITH `(feat. ...)`,
        //   while bilingual tracks need the core title WITHOUT trailing parenthesized translations.
        if allow_title_fallback && !has_promising_qq_hit(&results, expected_title, expected_artist) {
            let raw_t = expected_title.trim();
            let clean_t = crate::sources::clean_title_for_search(raw_t);
            let translated_base = crate::matching::normalize::search_translation_base(&clean_t);
            let noparen_t = translated_base.as_deref().unwrap_or(&clean_t);
            let mut fallback_queries: Vec<String> = Vec::new();
            for candidate_q in [raw_t, noparen_t, clean_t.as_str()] {
                let trimmed = candidate_q.trim();
                if !trimmed.is_empty()
                    && !trimmed.eq_ignore_ascii_case(query.trim())
                    && !fallback_queries
                        .iter()
                        .any(|q| q.eq_ignore_ascii_case(trimmed))
                {
                    fallback_queries.push(trimmed.to_string());
                }
            }
            // Keep tasks owned by this search so cancellation never detaches HTTP work.
            // Collect by original query order to preserve first-hit deduplication.
            let mut tasks = tokio::task::JoinSet::new();
            for (index, fq) in fallback_queries.into_iter().take(3).enumerate() {
                let c = client.clone();
                let et = expected_title.to_string();
                let ea = expected_artist.to_string();
                let eal = expected_album.to_string();
                tasks.spawn(async move {
                    (index, search_via_smartbox(&c, &fq, &et, &ea, &eal, expected_duration_ms).await)
                });
            }
            let mut completed = Vec::new();
            while let Some(result) = tasks.join_next().await {
                match result {
                    Ok(item) => completed.push(item),
                    Err(err) => attempts.record(Err(err.to_string()), &mut results),
                }
            }
            completed.sort_by_key(|(index, _)| *index);
            for (_, result) in completed {
                attempts.record(result, &mut results);
            }
        }

        // Fall back to full desktop search whenever smartbox returned no promising hit
        // (e.g. common single-word titles like "Show"/"Stay"/"Home" where smartbox's 4 slots
        // are occupied by unrelated artists).
        if !has_promising_qq_hit(&results, expected_title, expected_artist) || album_query {
            attempts.record(tokio::time::timeout(
                std::time::Duration::from_millis(2500),
                search_via_musicu(
                    client,
                    query,
                    expected_title,
                    expected_artist,
                    expected_album,
                    expected_duration_ms,
                ),
            )
            .await.unwrap_or_else(|_| Err("QQ音乐 musicu search timed out".into())), &mut results);
        }
    }

    // An empty result from a successful endpoint is not a network error; an
    // entirely failed search must not be reported as a successful empty list.
    attempts.check()?;

    // Preserve the desktop/details record instead of letting an earlier
    // smartbox prefix hit with duration=0 hide it.
    crate::sources::merge_search_candidates(
        &mut results, expected_title, expected_artist, expected_album, expected_duration_ms,
    );

    if !manual || !expected_artist.trim().is_empty() {
        rank_for_details(&mut results, expected_artist);
    }
    // Enrich missing metadata (cover_url, album, duration).
    // In automatic mode, skip unrelated pinyin hits; in manual mode, enrich up to 6 top hits
    // so searching a different song or album still populates cover art & album/duration.
    let enrich_limit = if manual { 6 } else { 4 };
    let mut enrich_indices: Vec<usize> = Vec::new();
    for (idx, cand) in results.iter().enumerate() {
        if enrich_indices.len() >= enrich_limit {
            break;
        }
        let needs_detail =
            cand.cover_url.is_none() || cand.album.is_empty() || cand.duration_ms == 0;
        if needs_detail && (manual || title_similarity(expected_title, &cand.title) >= 0.45) {
            enrich_indices.push(idx);
        }
    }

    let mut details = tokio::task::JoinSet::new();
    for &idx in &enrich_indices {
        let c = client.clone();
        let sid = results[idx].source_id.clone();
        details.spawn(async move { (idx, fetch_song_detail(&c, &sid).await) });
    }

    while let Some(result) = details.join_next().await {
        if let Ok((idx, Ok((al, dur, singers, cover_url)))) = result {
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

    let val: Value = response_json(resp).await.map_err(|e| e.to_string())?;
    let ti = val
        .pointer("/req/data/track_info")
        .ok_or_else(|| "no track_info".to_string())?;

    let album = ti
        .pointer("/album/name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let cover_url = album_art(ti);
    let duration_ms = ti
        .get("interval")
        .and_then(|v| v.as_u64())
        .unwrap_or(0)
        .saturating_mul(1000);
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

    let val: Value = response_json(resp)
        .await
        .map_err(|e| format!("QQ音乐 smartbox JSON 解析失败: {e}"))?;

    super::check_response_codes(&val)?;
    if !val.get("data").is_some_and(Value::is_object) {
        return Err("QQ音乐 smartbox returned an invalid response".into());
    }
    let list = val
        .pointer("/data/song/itemlist")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut results = Vec::new();
    for item in list {
        let id = item
            .get("id")
            .and_then(|v| {
                v.as_str()
                    .and_then(|s| s.parse::<u64>().ok())
                    .or_else(|| v.as_u64())
            })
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

pub(crate) async fn search_via_musicu(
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

    let val: Value = response_json(resp)
        .await
        .map_err(|e| format!("QQ音乐搜索 JSON 解析失败: {e}"))?;

    super::check_response_codes(&val)?;
    if !val.pointer("/req/data/body/song/list").is_some_and(Value::is_array) {
        return Err("QQ音乐 musicu returned an invalid response".into());
    }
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
        let duration_ms = item
            .get("interval")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            .saturating_mul(1000);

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

        let cover_url = album_art(&item);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artwork_prefers_picture_id_and_falls_back_to_album_id() {
        let song = json!({"album": {"mid": "album1", "pmid": "picture2"}});
        assert!(album_art(&song).unwrap().ends_with("M000picture2.jpg"));
        let suffixed = json!({"album": {"mid": "002k2G8Z0j3wcO", "pmid": "002k2G8Z0j3wcO_1"}});
        assert!(album_art(&suffixed)
            .unwrap()
            .ends_with("M000002k2G8Z0j3wcO_1.jpg"));
        let old = json!({"album": {"mid": "album1", "pmid": ""}});
        assert!(album_art(&old).unwrap().ends_with("M000album1.jpg"));
        assert!(album_art(&json!({"mid": "track1"})).is_none());
        assert_eq!(
            art_id_from_smartbox_pic(
                "http://y.gtimg.cn/music/photo_new/T002R180x180M000000ogWqe3MoI5y_1.jpg"
            )
            .as_deref(),
            Some("000ogWqe3MoI5y_1")
        );
    }

    #[test]
    fn correct_artist_beyond_the_first_three_gets_details() {
        let mut hits: Vec<_> = ["Bob", "Carl", "Dana", "Alice"]
            .into_iter()
            .map(|artist| SearchCandidate {
                source: "qqmusic".into(),
                source_id: artist.into(),
                title: "Echo".into(),
                artist: artist.into(),
                album: String::new(),
                duration_ms: 0,
                has_verbatim_hint: true,
                score: 90.,
                cover_url: None,
                title_aliases: vec![],
                artist_aliases: vec![],
            })
            .collect();
        rank_for_details(&mut hits, "Alice");
        assert_eq!(hits[0].artist, "Alice");
    }
}

#[test]
fn qq_search_attempts_distinguish_empty_success_from_total_failure() {
    let mut attempts = SearchAttempts::default();
    let mut results = Vec::new();
    attempts.record(Err("429".into()), &mut results);
    attempts.record(Err("timeout".into()), &mut results);
    let err = attempts.check().unwrap_err();
    assert!(err.contains("429") && err.contains("timeout"));
    attempts.record(Ok(vec![]), &mut results);
    assert!(attempts.check().is_ok());
    assert!(results.is_empty());
}
