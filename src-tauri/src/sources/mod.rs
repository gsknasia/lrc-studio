pub mod apple_resolve;
mod auto_fetch;
pub mod lrclib;
pub mod netease;
pub mod qrc_decrypt;
pub mod qqmusic;
pub mod scoring;

pub use auto_fetch::*;
pub use scoring::*;

use std::collections::HashSet;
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
    if lower.contains("429")
        || lower.contains("406")
        || lower.contains("rate")
        || lower.contains("limit")
        || lower.contains("throttl")
        || err.contains("限流")
        || err.contains("频繁")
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
    let mut response = response.error_for_status().map_err(|e| e.to_string())?;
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
    let (qq_res, ncm_res) = tokio::join!(
        qqmusic::search(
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

    dedup_and_sort_candidates(&mut all);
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
    dedup_and_sort_candidates(&mut all);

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
            dedup_and_sort_candidates(&mut all);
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
                dedup_and_sort_candidates(&mut all);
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
                dedup_and_sort_candidates(&mut all);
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

fn dedup_and_sort_candidates(all: &mut Vec<SearchCandidate>) {
    all.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut seen = HashSet::new();
    all.retain(|c| seen.insert(format!("{}:{}", c.source, c.source_id)));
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
mod tests {
    use super::*;
    use crate::matching::gate::{passes_auto_match_gate, MIN_AUTO_TITLE_SIM};
    use crate::model::lrc::has_valid_timeline;

    #[test]
    fn translated_title_fallback_is_bounded_and_never_strips_a_version() {
        use crate::matching::normalize::search_translation_base;
        let title = "夜に駆ける (向夜晚奔去)";
        assert_eq!(search_translation_base(title).as_deref(), Some("夜に駆ける"));
        assert_eq!(search_translation_base("Horizon（地平线）").as_deref(), Some("Horizon"));
        assert_eq!(search_translation_base("Horizon (译名: Edge)").as_deref(), Some("Horizon"));
        assert_eq!(translated_query_fallback("夜に駆ける (向夜晚奔去) YOASOBI", title).as_deref(), Some("夜に駆ける YOASOBI"));
        assert_eq!(translated_query_fallback(title, title).as_deref(), Some("夜に駆ける"));
        assert!(translated_query_fallback("Different Song", title).is_none());
        let q = build_smart_queries(title, "YOASOBI", "THE BOOK");
        assert_eq!(q.first().map(String::as_str), Some("夜に駆ける (向夜晚奔去) YOASOBI"));
        assert!(q.iter().take(4).any(|s| s == "夜に駆ける YOASOBI"));
        for t in ["Song (Part 2)", "Song (Opening)", "Song (Ending)", "Song (Live)", "Song (feat. Bob)", "Song (Remix)", "Song (English Ver.)", "Song (现场版)", "Song (Deluxe)", "Song (第七章)", "Song (Another Name)"] {
            assert!(search_translation_base(t).is_none(), "unsafe fallback: {t}");
            // Credits are a separate, existing query cleanup rule; the
            // original version/credit remains in all matching comparisons.
            if !t.contains("feat.") {
                assert!(!build_smart_queries(t, "Alice", "").iter().any(|s| s == "Song Alice"));
            }
        }
    }

    #[test]
    fn qq_album_preference_requires_the_same_recording() {
        let base = SearchCandidate {
            source: "qqmusic".into(), source_id: "album1".into(),
            title: "Echo".into(), artist: "Alice".into(), album: "Studio".into(),
            duration_ms: 180_000, score: 100., cover_url: None,
            has_verbatim_hint: true, title_aliases: vec![], artist_aliases: vec![],
        };
        let same = |c: &SearchCandidate| qq_same_album(c, "Echo", "Alice", "Studio", 180_000);
        assert!(same(&base));
        assert!(!same(&SearchCandidate { album: "Compilation".into(), ..base.clone() }));
        assert!(!same(&SearchCandidate { artist: "Malice".into(), ..base.clone() }));
        assert!(!same(&SearchCandidate { title: "Echo (Live)".into(), ..base.clone() }));
        assert!(!same(&SearchCandidate { title: "Another Song".into(), ..base.clone() }));
        assert!(!same(&SearchCandidate { duration_ms: 215_000, ..base.clone() }));
        assert!(!same(&SearchCandidate { source: "netease".into(), ..base.clone() }));
        assert!(!qq_same_album(&base, "Echo", "Alice", "", 180_000));
    }

    #[test]
    fn test_clean_title_and_smart_queries_mday() {
        let title = "md (ay) ² (feat. 花隈千冬)";
        let artist = "NEXTLIGHT/purini";
        let album = "NX WIRED";

        assert_eq!(clean_title_for_search(title), "md (ay) ²");
        let qs = build_smart_queries(title, artist, album);
        assert!(qs.iter().any(|q| q == "md (ay) ² NEXTLIGHT"));
        assert!(qs.iter().any(|q| q == "md (ay) ² NX WIRED"));

        // Good candidate (matching title + artist token + album + duration) MUST beat garbage!
        let good = score_candidate(
            title,
            artist,
            album,
            155_343,
            "md (ay) ²",
            "purini / 花隈千冬",
            "NX WIRED",
            155_343,
            true,
        );
        let bad = score_candidate(
            title,
            artist,
            album,
            155_343,
            "Sweet Sensation",
            "Mose N / MD DJ",
            "Sweet Sensation",
            180_480,
            true,
        );
        assert!(good >= 100.0, "good match score too low: {good}");
        assert!(bad < 0.0, "garbage candidate should have negative score: {bad}");
        assert!(title_similarity(title, "Sweet Sensation") < MIN_AUTO_TITLE_SIM);
    }

    #[test]
    fn test_artist_priority_beats_album_only_cover() {
        // Right artist + right duration (different album) MUST beat wrong artist on same album!
        let right_singer_diff_album = score_candidate(
            "夜に駆ける",
            "YOASOBI",
            "THE BOOK",
            261_000,
            "夜に駆ける",
            "YOASOBI",
            "夜に駆ける - Single",
            261_000,
            true,
        );
        let wrong_singer_same_album = score_candidate(
            "夜に駆ける",
            "YOASOBI",
            "THE BOOK",
            261_000,
            "夜に駆ける",
            "Cover Artist",
            "THE BOOK",
            245_000,
            true,
        );
        assert!(
            right_singer_diff_album > wrong_singer_same_album + 40.0,
            "right singer ({right_singer_diff_album}) must strongly beat wrong singer ({wrong_singer_same_album})"
        );
    }

    #[test]
    fn test_unsynced_zero_timestamp_qq_lrc_rejected() {
        let pseudo_lrc = "[00:00.00]第一句没有时间轴\n[00:00.00]第二句也没有时间轴\n[00:00.00]第三句还是00:00\n[00:00.00]第四句\n";
        let parsed = crate::model::lrc::parse_lrc(pseudo_lrc);
        assert!(!has_valid_timeline(&parsed.lines));

        let instrumental = "[00:00.00]此歌曲为没有填词的纯音乐，请您欣赏\n";
        let parsed_inst = crate::model::lrc::parse_lrc(instrumental);
        assert!(!has_valid_timeline(&parsed_inst.lines));

        let real_lrc = "[00:01.20]第一句\n[00:05.50]第二句\n[00:10.00]第三句\n";
        let parsed_real = crate::model::lrc::parse_lrc(real_lrc);
        assert!(has_valid_timeline(&parsed_real.lines));
    }

    #[test]
    fn test_generic_various_artists_and_qunxing_filtered() {
        let qs1 = build_smart_queries("夜に駆ける", "Various Artists/YOASOBI", "J-Pop Hits");
        assert_eq!(qs1[0], "夜に駆ける YOASOBI");
        assert!(!qs1.iter().any(|q| q.contains("Various")));

        let qs2 = build_smart_queries("夜に駆ける", "群星", "THE BOOK");
        assert_eq!(qs2[0], "夜に駆ける THE BOOK");
        assert!(!qs2.iter().any(|q| q.contains("群星")));

        // Real singer must NOT receive -55 penalty when SMTC artist is "Various Artists" or "群星"
        let sc = score_candidate(
            "夜に駆ける",
            "Various Artists",
            "THE BOOK",
            261_000,
            "夜に駆ける",
            "YOASOBI",
            "THE BOOK",
            261_000,
            true,
        );
        assert!(sc >= 95.0, "Various Artists should not penalize real singer: {sc}");
    }

    #[test]
    fn test_strict_auto_match_rejects_wrong_artist_substring_and_duration() {
        let make_cand = |title: &str,
                         artist: &str,
                         artist_aliases: Vec<&str>,
                         album: &str,
                         dur: u64,
                         exp_t: &str,
                         exp_a: &str,
                         exp_al: &str,
                         exp_dur: u64| {
            let aliases: Vec<String> = artist_aliases.into_iter().map(str::to_string).collect();
            let score = score_candidate_with_aliases(
                exp_t,
                exp_a,
                exp_al,
                exp_dur,
                title,
                &[],
                artist,
                &aliases,
                album,
                dur,
                true,
            );
            SearchCandidate {
                source: "netease".to_string(),
                source_id: "1".to_string(),
                title: title.to_string(),
                artist: artist.to_string(),
                album: album.to_string(),
                duration_ms: dur,
                has_verbatim_hint: true,
                score,
                cover_url: None,
                title_aliases: Vec::new(),
                artist_aliases: aliases,
            }
        };

        let titles = vec!["Blush".to_string()];
        let pairs = vec![("AIKA".to_string(), "Blush".to_string())];

        // 1. Different artist on same-title track MUST be rejected even with identical duration & single album
        let wrong_artist = make_cand(
            "Blush",
            "woo!ah!",
            vec![],
            "Blush",
            277_000,
            "Blush",
            "AIKA",
            "",
            277_000,
        );
        assert!(!passes_auto_match_gate(&wrong_artist, &titles, &pairs, "", 277_000));

        // 2. Short ASCII substring trap ("AIKA" vs "Maika", "Eve" vs "Steve") MUST NOT match
        assert!(!artist_token_matches("AIKA", "Maika"));
        assert!(!artist_token_matches("Eve", "Steve"));
        assert!(!artist_token_matches("Ado", "Shadow"));
        assert!(artist_token_matches("Kenshi Yonezu", "Yonezu Kenshi"));
        let substr_trap = make_cand(
            "Blush",
            "Maika",
            vec![],
            "Blush",
            277_000,
            "Blush",
            "AIKA",
            "",
            277_000,
        );
        assert!(!passes_auto_match_gate(&substr_trap, &titles, &pairs, "", 277_000));

        // 3. Same artist & title, but wildly different duration (04:37 vs 02:10) MUST be rejected
        let wrong_dur = make_cand(
            "Blush",
            "AIKA",
            vec![],
            "Other EP",
            130_000,
            "Blush",
            "AIKA",
            "",
            277_000,
        );
        assert!(!passes_auto_match_gate(&wrong_dur, &titles, &pairs, "", 277_000));

        // 4. Right artist + right title + compatible duration (even different album) MUST pass
        let right = make_cand(
            "Blush",
            "AIKA",
            vec![],
            "Blush - Single",
            276_000,
            "Blush",
            "AIKA",
            "Some Album",
            277_000,
        );
        assert!(passes_auto_match_gate(
            &right,
            &titles,
            &pairs,
            "Some Album",
            277_000
        ));

        // 5. Cross-language NetEase artist alias ("Kenshi Yonezu" <-> "米津玄師") MUST pass
        let alias_titles = vec!["KICK BACK".to_string()];
        let alias_pairs = vec![("Kenshi Yonezu".to_string(), "KICK BACK".to_string())];
        let alias_cand = make_cand(
            "KICK BACK",
            "米津玄師",
            vec!["Kenshi Yonezu"],
            "KICK BACK",
            193_000,
            "KICK BACK",
            "Kenshi Yonezu",
            "KICK BACK",
            193_000,
        );
        assert!(passes_auto_match_gate(
            &alias_cand,
            &alias_titles,
            &alias_pairs,
            "KICK BACK",
            193_000
        ));

        // 6. Generic placeholder artist ("Various Artists") requires album or tight duration
        let va_titles = vec!["夜に駆ける".to_string()];
        let va_pairs = vec![("Various Artists".to_string(), "夜に駆ける".to_string())];
        let va_good = make_cand(
            "夜に駆ける",
            "YOASOBI",
            vec![],
            "THE BOOK",
            261_000,
            "夜に駆ける",
            "Various Artists",
            "THE BOOK",
            261_000,
        );
        assert!(passes_auto_match_gate(
            &va_good,
            &va_titles,
            &va_pairs,
            "THE BOOK",
            261_000
        ));
        let va_bad = make_cand(
            "夜に駆ける",
            "Random",
            vec![],
            "Other",
            248_000,
            "夜に駆ける",
            "Various Artists",
            "",
            261_000,
        );
        assert!(!passes_auto_match_gate(&va_bad, &va_titles, &va_pairs, "", 261_000));
    }

    #[test]
    fn manual_query_expected_meta_isolates_unrelated_manual_searches() {
        let unrelated = manual_query_expected_meta(
            "Lemon 米津玄師",
            true,
            "Blush",
            "AIKA",
            "Blush",
            277_000,
        );
        assert_eq!(unrelated, ("Lemon 米津玄師".to_string(), String::new(), String::new(), 0));

        for (playing, query) in [("Night", "Light"), ("Song (Part 1)", "Song (Part 2)"),
            ("Show", "Show Me Ado")] {
            let meta = manual_query_expected_meta(query, true, playing, "Ado", playing, 189_000);
            assert_eq!(meta, (query.into(), String::new(), String::new(), 0));
        }

        // Same artist, DIFFERENT song must NOT inherit the playing song's title/duration.
        let other_song_same_artist = manual_query_expected_meta(
            "Usseewa Ado",
            true,
            "Show",
            "Ado",
            "Show - Single",
            189_000,
        );
        assert_eq!(
            other_song_same_artist,
            ("Usseewa Ado".to_string(), String::new(), String::new(), 0)
        );

        // Short artist/title substring traps ("shadow" contains "ado", "seven" contains "eve").
        for q in ["Shadow", "Seven"] {
            let res = manual_query_expected_meta(q, true, "Blush", "Ado / Eve", "Blush", 200_000);
            assert_eq!(res, (q.to_string(), String::new(), String::new(), 0));
        }

        // Prefilled search query (`title + artist`) and album search DO inherit playing metadata.
        let same_track = manual_query_expected_meta(
            "md (ay) ² NEXTLIGHT",
            true,
            "md (ay) ² (feat. 花隈千冬)",
            "NEXTLIGHT/purini",
            "NX WIRED",
            155_343,
        );
        assert_eq!(same_track.0, "md (ay) ² (feat. 花隈千冬)");

        let same_album = manual_query_expected_meta(
            "NX WIRED",
            true,
            "md (ay) ² (feat. 花隈千冬)",
            "NEXTLIGHT/purini",
            "NX WIRED",
            155_343,
        );
        assert_eq!(same_album.0, "md (ay) ² (feat. 花隈千冬)");
        assert_eq!(same_album.2, "NX WIRED");
    }
}
