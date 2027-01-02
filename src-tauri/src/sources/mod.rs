pub mod apple_resolve;
mod auto_fetch;
pub mod lrclib;
pub mod netease;
pub mod qrc_decrypt;
pub mod qqmusic;
pub mod scoring;

pub use auto_fetch::*;
pub use scoring::*;

use std::collections::HashMap;
use std::time::Duration;

use reqwest::Client;

use crate::model::{LyricLine, LyricType, SearchCandidate};

#[derive(Debug, Clone)]
pub struct FetchedLyrics {
    pub source: String,
    pub source_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub offset_ms: Option<i64>,
    pub lyric_type: LyricType,
    pub lines: Vec<LyricLine>,
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchFailureKind {
    NotFound,
    Ambiguous,
    RateLimited,
    NetworkError,
}

impl FetchFailureKind {
    pub fn as_status(self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::Ambiguous => "ambiguous",
            Self::RateLimited => "rate_limited",
            Self::NetworkError => "network_error",
        }
    }
}

pub fn classify_provider_error(err: &str) -> FetchFailureKind {
    let lower = err.to_ascii_lowercase();
    // reqwest attaches the request URL to its diagnostics. Numeric song IDs or
    // query text are not status codes, and parser resource limits are not throttling.
    let reason = lower.split(" for url").next().unwrap_or(&lower);
    if reason.starts_with("not_found:")
        || reason.contains("no lyrics")
        || reason.contains("未返回有效歌词")
        || reason.contains("未返回歌词")
        || reason.contains("歌词解析结果为空")
        || reason.contains("歌词内容为空")
        || reason.contains("未包含歌词内容")
        || reason.contains("歌词解析为空")
    {
        FetchFailureKind::NotFound
    } else if reason.starts_with("rate_limited:")
        || matches!(reason.trim(), "429" | "406" | "-460")
        || reason.match_indices("status ").any(|(idx, marker)| {
            let code = reason[idx + marker.len()..].split(|ch: char| !ch.is_ascii_digit()).next();
            matches!(code, Some("429" | "406"))
        })
        || ["(429)", "(406)", "(-460)",
            "(429 too many requests)", "(406 not acceptable)", "rate limit",
            "too many requests", "throttled", "throttling"]
            .iter().any(|marker| reason.contains(*marker))
        || reason.contains("限流")
        || reason.contains("请求频繁")
        || reason.contains("操作频繁")
    {
        FetchFailureKind::RateLimited
    } else {
        FetchFailureKind::NetworkError
    }
}

#[derive(Debug, Default, Clone)]
pub struct ProviderSearchStats {
    pub succeeded: usize,
    pub rate_limited: usize,
    pub network_errors: usize,
    pub last_error: Option<String>,
}

impl ProviderSearchStats {
    pub fn merge(&mut self, other: Self) {
        self.succeeded += other.succeeded;
        self.rate_limited += other.rate_limited;
        self.network_errors += other.network_errors;
        if other.last_error.is_some() {
            self.last_error = other.last_error;
        }
    }

    pub fn record_result<T>(&mut self, res: &Result<T, String>) {
        match res {
            Ok(_) => self.succeeded += 1,
            Err(err) => {
                match classify_provider_error(err) {
                    FetchFailureKind::RateLimited => self.rate_limited += 1,
                    FetchFailureKind::NotFound => self.succeeded += 1,
                    _ => self.network_errors += 1,
                }
                self.last_error = Some(err.clone());
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct AutoFetchOutcome {
    pub result: Result<FetchedLyrics, String>,
    pub failure_kind: Option<FetchFailureKind>,
    pub diagnostic_log: String,
}

// Bound the decoded body (Content-Length alone doesn't cover chunking or gzip).
async fn response_bytes(response: reqwest::Response) -> Result<Vec<u8>, String> {
    const MAX_RESPONSE: usize = 8 * 1024 * 1024;
    let status = response.status();
    let mut response = response.error_for_status().map_err(|e| {
        format!("HTTP status {}: {e}", status.as_u16())
    })?;
    if response.content_length().is_some_and(|size| size > MAX_RESPONSE as u64) {
        return Err("Response too large".into());
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if chunk.len() > MAX_RESPONSE - data.len() {
            return Err("Response too large".into());
        }
        data.extend_from_slice(&chunk);
    }
    Ok(data)
}

async fn response_json<T: serde::de::DeserializeOwned>(response: reqwest::Response) -> Result<T, String> {
    let bytes = response_bytes(response).await?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

// displayed_position = wall_clock + embedded_offset
fn companion_time(time: u64, donor: Option<i64>, target: Option<i64>) -> Option<u64> {
    crate::model::lrc::adjust_companion_timestamp(time, donor, target)
}

#[test]
fn compensate_embedded_offsets_for_translation() {
    assert_eq!(companion_time(1200, Some(200), Some(-100)), Some(900));
    assert_eq!(companion_time(100, Some(200), None), None);
}

/// Common catalog URL allowlist for persistence, thumbnails and HD download.
/// Always upgrade permitted legacy HTTP URLs to HTTPS before returning them.
pub(crate) fn catalog_cover_url(raw: &str) -> Option<reqwest::Url> {
    if raw.len() > 2048 {
        return None;
    }
    let mut url = reqwest::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    if host == "y.gtimg.cn" {
        if url.query().is_some() {
            return None;
        }
        let stem = url.path().strip_prefix("/music/photo_new/T002")?.strip_suffix(".jpg")?;
        let (size, id) = stem.split_once("M000")?;
        let valid_size = size.is_empty() || size.strip_prefix('R')
            .and_then(|s| s.split_once('x'))
            .is_some_and(|(w, h)| [w, h].iter().all(|d|
                !d.is_empty() && d.len() <= 5 && d.bytes().all(|b| b.is_ascii_digit()) &&
                d.parse::<u32>().is_ok_and(|n| n > 0)));
        if !valid_size || id.is_empty() || id.len() > 64
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return None;
        }
    } else {
        let valid_host = host.strip_suffix(".music.126.net").and_then(|h| h.strip_prefix('p'))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        let path = url.path().to_ascii_lowercase();
        if !valid_host || path.contains("..")
            || ![".jpg", ".jpeg", ".png", ".webp"].iter().any(|ext| path.ends_with(*ext))
        {
            return None;
        }
    }
    url.set_scheme("https").ok()?;
    (url.as_str().len() <= 2048).then_some(url)
}

pub(crate) fn safe_cover_url(raw: &str) -> Option<String> {
    catalog_cover_url(raw).map(|url| url.into())
}

pub fn build_http_client() -> Client {
    Client::builder()
        .timeout(Duration::from_secs(5))
        .connect_timeout(Duration::from_secs(3))
        .pool_max_idle_per_host(2)
        .pool_idle_timeout(Duration::from_secs(30))
        .build()
        .expect("failed to build reqwest client")
}

/// Fast domestic-first concurrent search against QQ Music and NetEase Cloud Music only.
/// Avoids slow overseas LRCLIB latency during automatic track switching!
pub async fn search_qq_and_netease_with_stats(
    client: &Client,
    query: &str,
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
) -> (Vec<SearchCandidate>, ProviderSearchStats) {
    search_qq_and_netease_inner(client, query, expected_title, expected_artist, expected_album, expected_duration_ms, true).await
}
pub(crate) async fn search_qq_and_netease_fallback(
    client: &Client, query: &str, title: &str, artist: &str, album: &str, duration: u64,
) -> (Vec<SearchCandidate>, ProviderSearchStats) {
    search_qq_and_netease_inner(client, query, title, artist, album, duration, false).await
}
async fn search_qq_and_netease_inner(
    client: &Client, query: &str, expected_title: &str, expected_artist: &str, expected_album: &str,
    expected_duration_ms: u64, title_fallback: bool,
) -> (Vec<SearchCandidate>, ProviderSearchStats) {
    let (qq_res, ncm_res) = tokio::join!(
        async {
            if title_fallback {
                qqmusic::search(client, query, expected_title, expected_artist, expected_album, expected_duration_ms).await
            } else {
                qqmusic::search_fallback(client, query, expected_title, expected_artist, expected_album, expected_duration_ms).await
            }
        },
        netease::search(
            client,
            query,
            expected_title,
            expected_artist,
            expected_album,
            expected_duration_ms,
        ),
    );

    let mut stats = ProviderSearchStats::default();
    stats.record_result(&qq_res);
    stats.record_result(&ncm_res);

    let mut all = Vec::new();
    if let Ok(mut list) = qq_res {
        all.append(&mut list);
    }
    if let Ok(mut list) = ncm_res {
        all.append(&mut list);
    }

    dedup_and_sort_candidates(&mut all, expected_title, expected_artist, expected_album, expected_duration_ms);
    (all, stats)
}

pub async fn search_qq_and_netease(
    client: &Client,
    query: &str,
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
) -> Vec<SearchCandidate> {
    search_qq_and_netease_with_stats(
        client,
        query,
        expected_title,
        expected_artist,
        expected_album,
        expected_duration_ms,
    )
    .await
    .0
}

// Fallback expands only the user's own query; playing metadata is never
// substituted for a genuinely different manually entered song.
fn translated_query_fallback(query: &str, expected_title: &str) -> Option<String> {
    use crate::matching::normalize::search_translation_base;
    let q = query.trim();
    if let Some(base) = search_translation_base(q) {
        return Some(base);
    }
    let title = expected_title.trim();
    let rest = q.strip_prefix(title)?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let base = search_translation_base(title)?;
    Some(format!("{} {}", base, rest.trim()))
}

fn credible_query_hit(c: &SearchCandidate, title: &str, artist: &str, duration: u64) -> bool {
    title_similarity(title, &c.title) >= 0.8
        && crate::matching::versions_agree(title, &c.title, duration, c.duration_ms)
        && !crate::matching::decision::primary_title_conflict(title, &c.title)
        && crate::matching::artist::lead_agreement(artist, &c.artist, &c.artist_aliases) != Some(false)
        && crate::matching::gate::duration_ok(duration, c.duration_ms, None)
}

/// Prefer a concrete album only when the QQ hit independently identifies the
/// song and its lead artist. Album equality must never rescue a wrong track.
pub(crate) fn qq_same_album(c: &SearchCandidate, title: &str, artist: &str, album: &str, duration: u64) -> bool {
    c.source == "qqmusic"
        && !album.trim().is_empty()
        && crate::matching::scoring::album_match_status(album, &c.album, title) == Some(true)
        && title_similarity(title, &c.title) >= 0.99
        && crate::matching::artist::lead_agreement(artist, &c.artist, &c.artist_aliases) == Some(true)
        && crate::matching::versions_agree(title, &c.title, duration, c.duration_ms)
        && !crate::matching::decision::primary_title_conflict(title, &c.title)
        && crate::matching::gate::duration_ok(duration, c.duration_ms, Some(true))
}

/// Manual search: prioritizes QQ Music & NetEase (fast), never injects playing-track fallback
/// queries into QQ smartbox, and only includes LRCLIB if needed within a short timeout.
/// Returns `Err` when ALL queried providers fail (network/timeout/rate-limit) so callers can
/// distinguish network/rate-limit errors from a genuine empty result.
pub async fn search_all(
    client: &Client,
    query: &str,
    expected_title: &str,
    expected_artist: &str,
    expected_album: &str,
    expected_duration_ms: u64,
) -> Result<Vec<SearchCandidate>, String> {
    let (qq_res, ncm_res) = tokio::join!(
        qqmusic::search_manual(
            client,
            query,
            expected_title,
            expected_artist,
            expected_album,
            expected_duration_ms,
        ),
        netease::search(
            client,
            query,
            expected_title,
            expected_artist,
            expected_album,
            expected_duration_ms,
        ),
    );
    let mut stats = ProviderSearchStats::default();
    stats.record_result(&qq_res);
    stats.record_result(&ncm_res);

    let mut all = Vec::new();
    if let Ok(mut list) = qq_res {
        all.append(&mut list);
    }
    if let Ok(mut list) = ncm_res {
        all.append(&mut list);
    }
    dedup_and_sort_candidates(&mut all, expected_title, expected_artist, expected_album, expected_duration_ms);

    // Query the literal user input first. Only if there is no credible domestic
    // match, retry a plausible translated-name fallback with unchanged identity
    // metadata and keep all unique results for the manual selection UI.
    if !all.iter().any(|c| credible_query_hit(c, expected_title, expected_artist, expected_duration_ms)) {
        if let Some(fallback) = translated_query_fallback(query, expected_title) {
            let (qq_res, ncm_res) = tokio::join!(
                qqmusic::search_manual(client, &fallback, expected_title, expected_artist, expected_album, expected_duration_ms),
                netease::search(client, &fallback, expected_title, expected_artist, expected_album, expected_duration_ms),
            );
            stats.record_result(&qq_res);
            stats.record_result(&ncm_res);
            if let Ok(mut list) = qq_res { all.append(&mut list); }
            if let Ok(mut list) = ncm_res { all.append(&mut list); }
            dedup_and_sort_candidates(&mut all, expected_title, expected_artist, expected_album, expected_duration_ms);
        }
    }

    // SMTC-backed manual lyric search: a successful smartbox hit can lack
    // the exact release. Try one album-specific QQ query when the title/artist
    // are known, rather than accepting the first alternative release.
    if !expected_artist.trim().is_empty() && !expected_album.trim().is_empty()
        && normalize_album_key(expected_album) != normalize_key(expected_title)
        && !all.iter().any(|c| qq_same_album(c, expected_title, expected_artist, expected_album, expected_duration_ms))
    {
        let album_query = format!("{} {}", expected_title.trim(), expected_album.trim());
        if !album_query.eq_ignore_ascii_case(query.trim()) {
            let result = qqmusic::search_manual(client, &album_query, expected_title, expected_artist, expected_album, expected_duration_ms).await;
            stats.record_result(&result);
            if let Ok(mut list) = result {
                all.append(&mut list);
                dedup_and_sort_candidates(&mut all, expected_title, expected_artist, expected_album, expected_duration_ms);
            }
        }
    }

    // Only query overseas LRCLIB as a fallback if QQ + NetEase returned very few results
    if all.len() < 3 {
        match tokio::time::timeout(
            Duration::from_millis(2500),
            lrclib::search(
                client,
                query,
                expected_title,
                expected_artist,
                expected_album,
                expected_duration_ms,
            ),
        )
        .await
        {
            Ok(Ok(mut lrc_list)) => {
                stats.succeeded += 1;
                all.append(&mut lrc_list);
                dedup_and_sort_candidates(&mut all, expected_title, expected_artist, expected_album, expected_duration_ms);
            }
            Ok(Err(err)) => {
                stats.record_result::<()>(&Err(err));
            }
            Err(_) => {
                stats.network_errors += 1;
                if stats.last_error.is_none() {
                    stats.last_error = Some("LRCLIB 请求超时".to_string());
                }
            }
        }
    }

    if all.is_empty() && stats.succeeded == 0 {
        if stats.rate_limited > 0 {
            return Err(format!(
                "歌词搜索服务触发限流，请稍后重试（{}）",
                stats.last_error.unwrap_or_else(|| "429/406".into())
            ));
        }
        return Err(format!(
            "歌词搜索网络请求失败或超时，请检查网络连接（{}）",
            stats.last_error.unwrap_or_else(|| "所有源均不可达".into())
        ));
    }

    all.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(||
        qq_same_album(b, expected_title, expected_artist, expected_album, expected_duration_ms)
            .cmp(&qq_same_album(a, expected_title, expected_artist, expected_album, expected_duration_ms))));
    Ok(all)
}

/// Decide whether a user's manual query targets the currently playing SMTC track (so scoring
/// can use the playing track's artist/album/duration as helpful tie-breakers), versus searching
/// a different song (including another song by the same artist) where playing-track metadata
/// would penalize the real hits.
pub fn manual_query_expected_meta(
    query: &str,
    connected: bool,
    playing_title: &str,
    playing_artist: &str,
    playing_album: &str,
    playing_duration_ms: u64,
) -> (String, String, String, u64) {
    let q = query.trim();
    if !connected || playing_title.trim().is_empty() {
        return (q.to_string(), String::new(), String::new(), 0);
    }
    let q_norm = normalize_key(q);
    // Only inherit metadata for an exact title/album or the same text paired with
    // the current artist. Fuzzy matches and stripped chapter suffixes are unsafe here.
    let artists = std::iter::once(playing_artist.to_owned())
        .chain(crate::matching::artist::extract_artist_tokens(playing_artist, playing_title))
        .map(|name| normalize_key(&name))
        .filter(|key| !key.is_empty())
        .collect::<Vec<_>>();
    let matches_query = |key: String| {
        !key.is_empty() && (q_norm == key || artists.iter().any(|artist| {
            q_norm.strip_prefix(&key) == Some(artist.as_str())
                || q_norm.strip_suffix(&key) == Some(artist.as_str())
        }))
    };
    if matches_query(normalize_key(playing_title))
        || matches_query(normalize_key(&clean_title_for_search(playing_title)))
        || matches_query(normalize_key(playing_album))
        || matches_query(normalize_album_key(playing_album))
    {
        (
            playing_title.to_string(),
            playing_artist.to_string(),
            playing_album.to_string(),
            playing_duration_ms,
        )
    } else {
        (q.to_string(), String::new(), String::new(), 0)
    }
}

/// QQ's prefix search omits recording metadata, while desktop search and
/// details provide it for the same source_id. Never let a higher *incomplete*
/// score discard a verified duration. Prefer one authoritative record, then
/// fill missing fields only from that exact source identity.
fn qq_metadata_quality(c: &SearchCandidate) -> (bool, bool, bool, bool, bool) {
    (c.duration_ms > 0, !c.album.trim().is_empty(), !c.artist.trim().is_empty(),
     !c.title.trim().is_empty(), c.cover_url.is_some())
}

fn merge_qq_record(existing: &mut SearchCandidate, incoming: SearchCandidate) {
    let mut other = incoming;
    if qq_metadata_quality(&other) > qq_metadata_quality(existing) {
        std::mem::swap(existing, &mut other);
    }
    if existing.title.trim().is_empty() { existing.title = other.title; }
    if existing.artist.trim().is_empty() { existing.artist = other.artist; }
    if existing.album.trim().is_empty() { existing.album = other.album; }
    if existing.duration_ms == 0 { existing.duration_ms = other.duration_ms; }
    if existing.cover_url.is_none() { existing.cover_url = other.cover_url; }
    // Keep aliases from the authoritative record only: a conflicting duplicate
    // must not promote incompatible metadata to a trusted alias.
    existing.has_verbatim_hint |= other.has_verbatim_hint;
}

fn rescore_qq(c: &mut SearchCandidate, title: &str, artist: &str, album: &str, duration: u64) {
    c.score = score_candidate_with_aliases(
        title, artist, album, duration, &c.title, &c.title_aliases, &c.artist,
        &c.artist_aliases, &c.album, c.duration_ms, c.has_verbatim_hint,
    );
}

/// Merge duplicates preserving original hit order. Callers can rank for
/// detail enrichment before sorting by the recomputed scores.
fn merge_search_candidates(
    all: &mut Vec<SearchCandidate>, title: &str, artist: &str, album: &str, duration: u64,
) {
    let mut unique: Vec<SearchCandidate> = Vec::with_capacity(all.len());
    let mut positions = HashMap::<(String, String), usize>::new();
    for cand in all.drain(..) {
        let key = (cand.source.clone(), cand.source_id.clone());
        if let Some(&idx) = positions.get(&key) {
            let existing = &mut unique[idx];
            if cand.source == "qqmusic" {
                merge_qq_record(existing, cand);
            } else if cand.score.total_cmp(&existing.score).is_gt() {
                // Non-QQ adapters have provider-specific score adjustments.
                *existing = cand;
            }
        } else {
            positions.insert(key, unique.len());
            unique.push(cand);
        }
    }
    for c in &mut unique {
        if c.source == "qqmusic" { rescore_qq(c, title, artist, album, duration); }
    }
    *all = unique;
}

fn dedup_and_sort_candidates(
    all: &mut Vec<SearchCandidate>, title: &str, artist: &str, album: &str, duration: u64,
) {
    merge_search_candidates(all, title, artist, album, duration);
    all.sort_by(|a, b| b.score.total_cmp(&a.score));
}

pub async fn fetch_candidate(
    client: &Client,
    cand: &SearchCandidate,
) -> Result<FetchedLyrics, String> {
    let mut res = match cand.source.as_str() {
        "qqmusic" => {
            qqmusic::fetch_lyrics(
                client,
                &cand.source_id,
                &cand.title,
                &cand.artist,
                &cand.album,
                cand.duration_ms,
            )
            .await
        }
        "netease" => {
            netease::fetch_lyrics(
                client,
                &cand.source_id,
                &cand.title,
                &cand.artist,
                &cand.album,
                cand.duration_ms,
            )
            .await
        }
        "lrclib" => {
            lrclib::fetch_lyrics(
                client,
                &cand.source_id,
                &cand.title,
                &cand.artist,
                &cand.album,
                cand.duration_ms,
            )
            .await
        }
        other => Err(format!("未知歌词源: {other}")),
    }?;
    if res.cover_url.is_none() {
        res.cover_url = cand.cover_url.clone();
    }
    Ok(res)
}

/// Build ordered, deduplicated smart search queries for the automatic waterfall.
/// Keep the literal title first, including meaningful qualifiers and credits;
/// later queries loosen only search terms, never the recording identity gate.
pub fn build_smart_queries(title: &str, artist: &str, album: &str) -> Vec<String> {
    use crate::matching::normalize::search_translation_base;
    let raw_t = title.trim();
    if raw_t.is_empty() { return Vec::new(); }
    let clean_t = clean_title_for_search(raw_t);
    let translation = search_translation_base(&clean_t);
    let core = translation.as_deref().unwrap_or(&clean_t);
    let simple_t = simplify_symbols(core);
    let artists = extract_artist_tokens(artist, title);
    let primary_artist = artists.first().map(String::as_str).unwrap_or("");
    let second_artist = artists.get(1).map(String::as_str).unwrap_or("");
    let clean_al = clean_title_for_search(album);
    let mut queries = Vec::new();
    let mut push = |t: &str, suffix: &str| {
        if t.trim().is_empty() { return; }
        let q = format!("{} {}", t, suffix).trim().to_owned();
        if !queries.iter().any(|existing: &String| existing.eq_ignore_ascii_case(&q)) {
            queries.push(q);
        }
    };
    // Preserve the user-facing title, then try a likely translated-title base.
    if !primary_artist.is_empty() { push(raw_t, primary_artist); }
    if !clean_al.is_empty() && normalize_key(&clean_al) != normalize_key(raw_t) {
        push(raw_t, &clean_al);
    }
    if !primary_artist.is_empty() { push(core, primary_artist); }
    if !clean_al.is_empty() && normalize_key(&clean_al) != normalize_key(core) {
        push(core, &clean_al);
    }
    if !primary_artist.is_empty() {
        push(&clean_t, primary_artist);
        push(&simple_t, primary_artist);
    }
    if !second_artist.is_empty() { push(core, second_artist); }
    push(raw_t, "");
    push(core, "");
    queries
}

#[cfg(test)]
mod tests;

#[test]
fn audit_cover_urls_are_catalog_only() {
    assert!(safe_cover_url("http://127.0.0.1:445/a.png").is_none());
    assert!(safe_cover_url("https://p1.music.126.net.evil.invalid/a.jpg").is_none());
    assert_eq!(safe_cover_url("http://p1.music.126.net/a.jpg").as_deref(), Some("https://p1.music.126.net/a.jpg"));
    assert!(safe_cover_url("https://y.gtimg.cn@evil.invalid/a.jpg").is_none());
}

#[cfg(test)]
mod provider_regressions {
    use super::*;

    #[test]
    fn provider_failure_requires_real_rate_limit_evidence() {
        for message in [
            "QQ音乐歌词内容为空",
            "LRCLIB 未包含歌词内容",
            "LRCLIB 歌词解析为空",
            "not_found: 网易云未返回歌词",
        ] {
            assert_eq!(classify_provider_error(message), FetchFailureKind::NotFound, "{message}");
        }
        for message in [
            "HTTP status 429: HTTP status client error (429 Too Many Requests)",
            "HTTP status 406: HTTP status client error (406 Not Acceptable)",
            "网易云限流 (-460)",
            "rate_limited: QQ音乐 API (429)",
            "429",
        ] {
            assert_eq!(classify_provider_error(message), FetchFailureKind::RateLimited, "{message}");
        }
        for message in [
            "LRC exceeds safe parser limits",
            "error sending request for url (https://example.test/lyric?musicid=142900)",
            "error sending request for url (https://example.test/lyric?musicid=406)",
            "error sending request for url (https://example.test/rate-limit?musicid=-460)",
            "HTTP status 4290: unexpected response",
            "provider temporarily unavailable",
        ] {
            assert_eq!(classify_provider_error(message), FetchFailureKind::NetworkError, "{message}");
        }

        let mut stats = ProviderSearchStats::default();
        stats.record_result::<()>(&Err("not_found: QQ音乐歌词内容为空".into()));
        stats.record_result::<()>(&Err("LRC exceeds safe parser limits".into()));
        stats.record_result::<()>(&Err("rate_limited: 网易云 (-460)".into()));
        assert_eq!((stats.succeeded, stats.network_errors, stats.rate_limited), (1, 1, 1));
    }

    fn candidate() -> SearchCandidate {
        SearchCandidate {
            source: "qqmusic".into(),
            source_id: "123:mid".into(),
            title: "Echo".into(),
            artist: "Alice".into(),
            album: String::new(),
            duration_ms: 0,
            has_verbatim_hint: true,
            score: 999.,
            cover_url: None,
            title_aliases: vec![],
            artist_aliases: vec![],
        }
    }

    #[test]
    fn complete_qq_record_wins_in_both_endpoint_orders_and_is_rescored() {
        let incomplete = candidate();
        let mut complete = candidate();
        complete.album = "Compilation".into();
        complete.duration_ms = 185_000;
        complete.score = 5.;
        complete.cover_url = Some("https://y.gtimg.cn/music/photo_new/T002R300x300M000album.jpg".into());
        let expected_score = score_candidate(
            "Echo", "Alice", "Original", 180_000, "Echo", "Alice", "Compilation", 185_000, true,
        );
        for mut hits in [
            vec![incomplete.clone(), complete.clone()],
            vec![complete.clone(), incomplete.clone()],
        ] {
            dedup_and_sort_candidates(&mut hits, "Echo", "Alice", "Original", 180_000);
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].duration_ms, 185_000);
            assert_eq!(hits[0].album, "Compilation");
            assert_eq!(hits[0].cover_url, complete.cover_url);
            assert_eq!(hits[0].score, expected_score);
        }

        // Detail lookups and later search passes can each provide different
        // missing fields; exact same source identity permits filling blanks.
        let mut details = incomplete.clone();
        details.duration_ms = 180_000;
        let mut art = incomplete.clone();
        art.album = "Original".into();
        art.cover_url = complete.cover_url;
        let mut unrelated = incomplete;
        unrelated.source_id = "124:other".into();
        unrelated.album = "Wrong Album".into();
        let mut another_source = candidate();
        another_source.source = "netease".into();
        let mut hits = vec![details, art, unrelated, another_source];
        dedup_and_sort_candidates(&mut hits, "Echo", "Alice", "Original", 180_000);
        assert_eq!(hits.len(), 3);
        let chosen = hits.iter().find(|c| c.source == "qqmusic" && c.source_id == "123:mid").unwrap();
        assert_eq!(chosen.duration_ms, 180_000);
        assert_eq!(chosen.album, "Original");
        assert!(chosen.cover_url.is_some());
    }

    #[test]
    fn catalog_url_uses_the_same_qq_asset_path_rules_as_downloads() {
        for bad in [
            "https://y.gtimg.cn/other.jpg",
            "https://y.gtimg.cn/music/photo_new/T002garbageM000album.jpg",
            "https://y.gtimg.cn/music/photo_new/T002R300x300M000album.jpg?url=evil",
            "https://y.gtimg.cn/music/photo_new/T002R300x300M000../etc.jpg",
            "https://p2.music.126.net/path..oops.jpg",
            "https://p2.music.126.net/cover.svg",
        ] {
            assert!(safe_cover_url(bad).is_none(), "{bad}");
        }
        assert_eq!(
            safe_cover_url("http://y.gtimg.cn/music/photo_new/T002R300x300M000album_1.jpg").as_deref(),
            Some("https://y.gtimg.cn/music/photo_new/T002R300x300M000album_1.jpg"),
        );
        assert!(safe_cover_url("https://y.gtimg.cn/music/photo_new/T002M000album.jpg").is_some());
    }
}
