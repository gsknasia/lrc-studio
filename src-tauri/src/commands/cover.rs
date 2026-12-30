use std::collections::HashSet;
use std::sync::OnceLock;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use reqwest::Client;
use serde::Serialize;
use tauri::{AppHandle, State};

use crate::commands::{emit_main, AppState};
use crate::matching::decision::canonical_cover_asset_key;
use crate::model::SearchCandidate;
use crate::sources;
use crate::storage::{
    canonical_cover_player_scope, clear_cover_cache as clear_disk_cover_cache, cover_cache_id,
    get_cover_cache_stats as read_disk_cover_cache_stats, inspect_image_bytes, manual_cover_id,
    read_cached_cover, remove_cached_cover, validate_complete_image_bytes,
    write_cached_cover_with_options, CachedCoverData, CoverCacheClearResult, CoverCacheStats,
    ImageInfo, MAX_COVER_BYTES,
};

#[derive(Debug, Clone, Serialize)]
pub struct CoverSearchCandidate {
    pub source: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover_url: String,
    pub kind: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CoverResolutionInfo {
    pub cover_url: String,
    pub hd_url: String,
    pub width: u32,
    pub height: u32,
}

fn cover_http_client() -> Option<&'static Client> {
    static HTTP: OnceLock<Option<Client>> = OnceLock::new();
    HTTP.get_or_init(|| {
        Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(7))
            .build()
            .ok()
    })
    .as_ref()
}

fn valid_qq_art_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn valid_netease_host(host: &str) -> bool {
    let Some(server) = host
        .strip_suffix(".music.126.net")
        .and_then(|s| s.strip_prefix('p'))
    else {
        return false;
    };
    !server.is_empty() && server.bytes().all(|b| b.is_ascii_digit())
}

fn valid_image_path_ext(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    !lower.contains("..")
        && (lower.ends_with(".jpg")
            || lower.ends_with(".jpeg")
            || lower.ends_with(".png")
            || lower.ends_with(".webp"))
}

// Some CDN responses are displayable in WebView2 but cannot be read by canvas.
// Only accept the two catalog thumbnail formats, never arbitrary image URLs.
fn sample_url(raw: &str) -> Option<reqwest::Url> {
    let url = reqwest::Url::parse(raw).ok()?;
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    if host == "y.gtimg.cn" {
        let id = url
            .path()
            .strip_prefix("/music/photo_new/T002R300x300M000")?
            .strip_suffix(".jpg")?;
        if !valid_qq_art_id(id) || url.query().is_some() {
            return None;
        }
    } else {
        if !valid_netease_host(host) || !valid_image_path_ext(url.path()) {
            return None;
        }
        let query = url.query()?;
        if query.len() > 256 {
            return None;
        }
        let mut saw_param = false;
        for (k, v) in url.query_pairs() {
            if k == "param" {
                if v != "64y64" {
                    return None;
                }
                saw_param = true;
            }
        }
        if !saw_param {
            return None;
        }
    }
    Some(url)
}

fn netease_variant(base: &reqwest::Url, size: Option<u32>) -> Option<reqwest::Url> {
    let mut url = base.clone();
    let _ = url.set_scheme("https");
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| k != "param")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    url.set_query(None);
    if !kept.is_empty() || size.is_some() {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in kept {
            pairs.append_pair(&k, &v);
        }
        if let Some(s) = size {
            pairs.append_pair("param", &format!("{s}y{s}"));
        }
    }
    Some(url)
}

/// Validates a catalog cover URL against strict NetEase / QQ CDN allowlists and expands it
/// into a descending-resolution variant ladder.
fn allowed_cover_variants(raw: &str) -> Option<(&'static str, Vec<reqwest::Url>)> {
    let url = reqwest::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "https" | "http")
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
        let stem = url
            .path()
            .strip_prefix("/music/photo_new/T002")?
            .strip_suffix(".jpg")?;
        let (_, id) = stem.split_once("M000")?;
        if !valid_qq_art_id(id) {
            return None;
        }
        let variants = [
            format!("https://y.gtimg.cn/music/photo_new/T002M000{id}.jpg"),
            format!("https://y.gtimg.cn/music/photo_new/T002R1200x1200M000{id}.jpg"),
            format!("https://y.gtimg.cn/music/photo_new/T002R800x800M000{id}.jpg"),
            format!("https://y.gtimg.cn/music/photo_new/T002R500x500M000{id}.jpg"),
            format!("https://y.gtimg.cn/music/photo_new/T002R300x300M000{id}.jpg"),
        ]
        .into_iter()
        .filter_map(|u| reqwest::Url::parse(&u).ok())
        .collect();
        return Some(("qq", variants));
    }
    if valid_netease_host(host) && valid_image_path_ext(url.path()) {
        let variants = [None, Some(1600), Some(1080), Some(800)]
            .into_iter()
            .filter_map(|sz| netease_variant(&url, sz))
            .collect();
        return Some(("ncm", variants));
    }
    None
}

async fn download_bounded(client: &Client, url: reqwest::Url, limit: usize) -> Option<Vec<u8>> {
    let mut response = client.get(url).send().await.ok()?;
    if !response.status().is_success() || response.content_length().unwrap_or(0) > limit as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > limit {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

#[tauri::command]
pub async fn cover_sample(url: String) -> Option<String> {
    const LIMIT: usize = 512 * 1024;
    let url = sample_url(&url)?;
    let http = cover_http_client()?;
    let bytes = download_bounded(http, url, LIMIT).await?;
    let mime = if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "image/jpeg"
    } else if bytes.starts_with(&[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]) {
        "image/png"
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        return None;
    };
    Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

async fn search_netease_for_cover(
    http: &Client,
    title: &str,
    artist: &str,
    clean_album: &str,
    duration_ms: u64,
    allow_fuzzy_fallback: bool,
) -> Vec<SearchCandidate> {
    let mut queries = sources::build_smart_queries(title, artist, clean_album);
    let clean_t = crate::matching::normalize::strip_trailing_paren(
        &crate::matching::normalize::clean_title_for_search(title),
    );
    if allow_fuzzy_fallback
        && !clean_t.is_empty()
        && !queries.iter().any(|q| q.eq_ignore_ascii_case(&clean_t))
    {
        queries.push(clean_t);
    }
    let literal = format!("{} {}", title.trim(), artist.trim());
    if !literal.trim().is_empty() && !queries.iter().any(|q| q.eq_ignore_ascii_case(&literal)) {
        queries.push(literal);
    }

    let mut acc: Vec<SearchCandidate> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for query in queries.into_iter().take(3) {
        if let Ok(list) =
            sources::netease::search(http, &query, title, artist, clean_album, duration_ms).await
        {
            for item in list {
                if seen.insert(item.source_id.clone()) {
                    acc.push(item);
                }
            }
            if !clean_album.is_empty()
                && crate::matching::decision::album_cover(
                    &acc,
                    "netease",
                    title,
                    artist,
                    clean_album,
                    duration_ms,
                )
                .is_some()
            {
                break;
            }
        }
    }
    acc.sort_by(|a, b| b.score.total_cmp(&a.score));
    acc
}

async fn search_qq_for_cover(
    http: &Client,
    title: &str,
    artist: &str,
    clean_album: &str,
    duration_ms: u64,
) -> (
    Vec<SearchCandidate>,
    Option<String>,
    Vec<sources::qqmusic::SmartboxAlbumHit>,
) {
    // QQ smartbox is title-centric (including `(feat. ...)` when present on QQ); pass raw title
    // first so `qqmusic::search` hits on the very first request instead of wasting an artist query.
    let qq_query = title.trim();
    let song_fut = sources::qqmusic::search(http, qq_query, title, artist, clean_album, duration_ms);
    let album_fut = async {
        if clean_album.is_empty() {
            (None, Vec::new())
        } else {
            sources::qqmusic::search_album_cover_and_hits_via_smartbox(http, clean_album, artist)
                .await
        }
    };
    let (song_res, (strict_album, fuzzy_albums)) = tokio::join!(song_fut, album_fut);
    (song_res.unwrap_or_default(), strict_album, fuzzy_albums)
}

fn cover_album_dedup_key(source: &str, album: &str, artist: &str) -> Option<String> {
    let al = crate::matching::normalize::normalize_album_key(album);
    if al.is_empty() {
        return None;
    }
    let primary_artist = crate::matching::artist::extract_artist_tokens(artist, "")
        .into_iter()
        .map(|tok| crate::matching::normalize::normalize_key(&tok))
        .find(|k| !k.is_empty())
        .unwrap_or_else(|| crate::matching::normalize::normalize_key(artist));
    Some(format!("{source}|{primary_artist}|{al}"))
}

fn push_unique_url(urls: &mut Vec<String>, url: String) {
    if url.is_empty() {
        return;
    }
    let key = canonical_cover_asset_key(&url);
    if !urls.iter().any(|u| canonical_cover_asset_key(u) == key) {
        urls.push(url);
    }
}

/// Permissive candidate collector used ONLY when a live SMTC thumbnail is available for
/// high-precision pixel + spatial-correlation verification on the frontend.
fn collect_fuzzy_urls(
    list: &[SearchCandidate],
    title: &str,
    artist: &str,
    clean_album: &str,
    limit: usize,
) -> Vec<String> {
    let mut ranked: Vec<&SearchCandidate> = list
        .iter()
        .filter(|c| {
            let Some(url) = c.cover_url.as_deref() else {
                return false;
            };
            if url.is_empty() {
                return false;
            }
            let t_sim = sources::title_similarity(title, &c.title).max(
                c.title_aliases
                    .iter()
                    .map(|a| sources::title_similarity(title, a))
                    .fold(0.0_f64, f64::max),
            );
            let al_sim = if !clean_album.is_empty() && !c.album.is_empty() {
                sources::title_similarity(clean_album, &c.album)
            } else {
                0.0
            };
            let a_sim = sources::artist_match_ratio(
                artist,
                title,
                &c.artist,
                &c.title,
                &c.artist_aliases,
            )
            .unwrap_or(0.0);
            t_sim >= 0.38 || al_sim >= 0.55 || (t_sim >= 0.25 && a_sim >= 0.5)
        })
        .collect();
    ranked.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut urls = Vec::new();
    for item in ranked {
        if let Some(url) = item.cover_url.as_deref() {
            push_unique_url(&mut urls, url.to_string());
            if urls.len() >= limit {
                break;
            }
        }
    }
    urls
}

async fn query_both_catalogs_for_covers(
    http: &Client,
    title: &str,
    artist: &str,
    clean_album: &str,
    duration_ms: u64,
    has_thumb: bool,
) -> (Vec<String>, bool) {
    let (ncm_list, (qq_list, qq_smartbox_cover, qq_fuzzy_albums)) = tokio::join!(
        search_netease_for_cover(http, title, artist, clean_album, duration_ms, has_thumb),
        search_qq_for_cover(http, title, artist, clean_album, duration_ms),
    );

    let mut urls: Vec<String> = Vec::new();

    if !has_thumb {
        // Without a live SMTC thumbnail for pixel verification, keep strict metadata gates only.
        if !clean_album.is_empty() {
            if let Some(u) = crate::matching::decision::album_cover(
                &ncm_list,
                "netease",
                title,
                artist,
                clean_album,
                duration_ms,
            ) {
                push_unique_url(&mut urls, u);
            }
            if let Some(u) = crate::matching::decision::album_cover(
                &qq_list,
                "qqmusic",
                title,
                artist,
                clean_album,
                duration_ms,
            )
            .or(qq_smartbox_cover)
            {
                push_unique_url(&mut urls, u);
            }
        } else {
            if let Some(u) = crate::matching::decision::track_cover_without_album(
                &ncm_list,
                "netease",
                title,
                artist,
                duration_ms,
            ) {
                push_unique_url(&mut urls, u);
            }
            if let Some(u) = crate::matching::decision::track_cover_without_album(
                &qq_list,
                "qqmusic",
                title,
                artist,
                duration_ms,
            ) {
                push_unique_url(&mut urls, u);
            }
        }
        let strong = !urls.is_empty();
        return (urls, strong);
    }

    // With a live SMTC thumbnail, frontend performs strict pixel + spatial-correlation matching.
    // Prioritize exact matches from BOTH sources first, then include fuzzy cross-source candidates
    // so differing album translations / `(feat.)` credits / live-vs-studio duplicates can still
    // be resolved reliably via visual similarity!
    let mut ncm_urls: Vec<String> = Vec::new();
    let mut qq_urls: Vec<String> = Vec::new();
    let mut has_strong_match = false;

    if !clean_album.is_empty() {
        if let Some(u) = crate::matching::decision::album_cover(
            &ncm_list,
            "netease",
            title,
            artist,
            clean_album,
            duration_ms,
        ) {
            has_strong_match = true;
            push_unique_url(&mut ncm_urls, u);
        }
        if let Some(u) = crate::matching::decision::album_cover(
            &qq_list,
            "qqmusic",
            title,
            artist,
            clean_album,
            duration_ms,
        )
        .or(qq_smartbox_cover)
        {
            has_strong_match = true;
            push_unique_url(&mut qq_urls, u);
        }
    }

    for u in crate::matching::decision::track_cover_candidates_without_album(
        &ncm_list,
        "netease",
        title,
        artist,
        duration_ms,
    )
    .into_iter()
    .take(3)
    {
        has_strong_match = true;
        push_unique_url(&mut ncm_urls, u);
    }
    for u in crate::matching::decision::track_cover_candidates_without_album(
        &qq_list,
        "qqmusic",
        title,
        artist,
        duration_ms,
    )
    .into_iter()
    .take(3)
    {
        has_strong_match = true;
        push_unique_url(&mut qq_urls, u);
    }

    // Always fill remaining budget with fuzzy cross-source candidates so visual matcher can
    // find high-res matches even when NetEase and QQ disagree on metadata formatting.
    for u in collect_fuzzy_urls(&ncm_list, title, artist, clean_album, 5) {
        if ncm_urls.len() >= 5 {
            break;
        }
        push_unique_url(&mut ncm_urls, u);
    }
    for u in collect_fuzzy_urls(&qq_list, title, artist, clean_album, 4) {
        if qq_urls.len() >= 5 {
            break;
        }
        push_unique_url(&mut qq_urls, u);
    }
    for hit in qq_fuzzy_albums {
        if qq_urls.len() >= 5 {
            break;
        }
        let al_sim = if !clean_album.is_empty() && !hit.name.is_empty() {
            sources::title_similarity(clean_album, &hit.name)
        } else {
            0.0
        };
        let artist_sim =
            sources::artist_match_ratio(artist, title, &hit.artist, &hit.name, &[]).unwrap_or(0.0);
        if al_sim >= 0.45 || artist_sim >= 0.5 {
            push_unique_url(&mut qq_urls, hit.cover_url);
        }
    }

    // Interleave NetEase and QQ candidates (up to 10 total) so both catalogs are fairly evaluated.
    let max_len = ncm_urls.len().max(qq_urls.len());
    for i in 0..max_len {
        if let Some(u) = ncm_urls.get(i) {
            push_unique_url(&mut urls, u.clone());
        }
        if let Some(u) = qq_urls.get(i) {
            push_unique_url(&mut urls, u.clone());
        }
        if urls.len() >= 10 {
            break;
        }
    }
    urls.truncate(10);
    (urls, has_strong_match)
}

#[tauri::command]
pub async fn resolve_album_cover(
    state: State<'_, AppState>,
    source: String,
    title: String,
    artist: String,
    album: String,
    app_id: String,
    has_thumbnail: Option<bool>,
) -> Result<Vec<String>, String> {
    if !matches!(source.as_str(), "qqmusic" | "netease") {
        return Ok(Vec::new());
    }
    let snap = state.player.snapshot_light();
    let clean_album = album.trim();
    if !snap.connected
        || snap.app_id != app_id
        || snap.title != title
        || snap.artist != artist
        || title.trim().is_empty()
        || artist.trim().is_empty()
    {
        return Ok(Vec::new());
    }
    // Lyric metadata can change when the user switches providers. Only the
    // player identifies the release. Never derive it from a manual lyric edit.
    if snap.album != album {
        return Ok(Vec::new());
    }

    let effective_dur = snap.duration_ms;
    let has_thumb = has_thumbnail.unwrap_or(false);

    let (mut urls, has_strong_match) = query_both_catalogs_for_covers(
        &state.http,
        &title,
        &artist,
        clean_album,
        effective_dur,
        has_thumb,
    )
    .await;
    if !state
        .player
        .still_playing_track(&app_id, &title, &artist, &snap.album)
    {
        return Ok(Vec::new());
    }

    // Apple Music / romanized fallback: resolve canonical JP/CN title & album whenever direct
    // lookup did not yield a strong metadata match (not only when fuzzy list is empty).
    if !has_strong_match
        && (sources::apple_resolve::is_apple_music_app(&app_id)
            || sources::apple_resolve::looks_latin_only(&title)
            || sources::apple_resolve::looks_latin_only(&artist))
    {
        if let Some(resolved) = sources::apple_resolve::resolve_original_metadata(
            &state.http,
            &title,
            &artist,
            clean_album,
            effective_dur,
        )
        .await
        {
            if !state
                .player
                .still_playing_track(&app_id, &title, &artist, &snap.album)
            {
                return Ok(Vec::new());
            }
            let r_album = if resolved.album.trim().is_empty() {
                clean_album
            } else {
                resolved.album.trim()
            };
            if resolved.title != title || resolved.artist != artist || r_album != clean_album {
                let (canon_urls, _) = query_both_catalogs_for_covers(
                    &state.http,
                    &resolved.title,
                    &resolved.artist,
                    r_album,
                    effective_dur,
                    has_thumb,
                )
                .await;
                if !state
                    .player
                    .still_playing_track(&app_id, &title, &artist, &snap.album)
                {
                    return Ok(Vec::new());
                }
                if !canon_urls.is_empty() {
                    let mut merged = Vec::new();
                    for u in canon_urls.into_iter().chain(urls.into_iter()) {
                        push_unique_url(&mut merged, u);
                        if merged.len() >= 10 {
                            break;
                        }
                    }
                    urls = merged;
                }
            }
        }
    }

    Ok(urls)
}

/// Permissive manual cover search across NetEase Cloud Music and QQ Music (songs + albums)
/// so the user can browse visual thumbnails and pick the exact artwork they want.
#[tauri::command]
pub async fn search_covers_online(
    state: State<'_, AppState>,
    query: String,
) -> Result<Vec<CoverSearchCandidate>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let snap = state.player.snapshot_light();
    let (exp_t, exp_a, exp_al, exp_dur) = sources::manual_query_expected_meta(
        q,
        snap.connected,
        &snap.title,
        &snap.artist,
        &snap.album,
        snap.duration_ms,
    );

    let clean_q = crate::matching::normalize::strip_trailing_paren(
        &crate::matching::normalize::clean_title_for_search(q),
    );
    let ncm_fut = async {
        let mut all = sources::netease::search(&state.http, q, &exp_t, &exp_a, &exp_al, exp_dur)
            .await
            .unwrap_or_default();
        if !clean_q.is_empty() && !clean_q.eq_ignore_ascii_case(q) && all.len() < 4 {
            if let Ok(extra) =
                sources::netease::search(&state.http, &clean_q, &exp_t, &exp_a, &exp_al, exp_dur)
                    .await
            {
                all.extend(extra);
            }
        }
        all
    };
    let qq_song_fut =
        sources::qqmusic::search_manual(&state.http, q, &exp_t, &exp_a, &exp_al, exp_dur);
    let qq_album_fut = sources::qqmusic::search_album_covers_via_smartbox(&state.http, q);

    let (ncm_songs, qq_songs_res, qq_albums) = tokio::join!(ncm_fut, qq_song_fut, qq_album_fut);
    let qq_songs = qq_songs_res.unwrap_or_default();

    let mut seen_assets: HashSet<String> = HashSet::new();
    let mut seen_albums: HashSet<String> = HashSet::new();
    let mut ncm_out: Vec<CoverSearchCandidate> = Vec::new();
    let mut qq_out: Vec<CoverSearchCandidate> = Vec::new();

    for c in ncm_songs {
        let Some(url) = c.cover_url.filter(|u| allowed_cover_variants(u).is_some()) else {
            continue;
        };
        let asset_key = canonical_cover_asset_key(&url);
        let album_key = cover_album_dedup_key("netease", &c.album, &c.artist);
        if !seen_assets.insert(asset_key) {
            continue;
        }
        if let Some(ak) = album_key {
            if !seen_albums.insert(ak) {
                continue;
            }
        }
        ncm_out.push(CoverSearchCandidate {
            source: "netease".into(),
            title: c.title,
            artist: c.artist,
            album: c.album,
            cover_url: url,
            kind: "track".into(),
        });
    }
    // Prefer QQ song hits first (they carry authoritative `album.pmid` such as `..._1`),
    // then fill any remaining distinct QQ albums from smartbox.
    for c in qq_songs {
        let Some(url) = c.cover_url.filter(|u| allowed_cover_variants(u).is_some()) else {
            continue;
        };
        let asset_key = canonical_cover_asset_key(&url);
        let album_key = cover_album_dedup_key("qqmusic", &c.album, &c.artist);
        if !seen_assets.insert(asset_key) {
            continue;
        }
        if let Some(ak) = album_key {
            if !seen_albums.insert(ak) {
                continue;
            }
        }
        qq_out.push(CoverSearchCandidate {
            source: "qqmusic".into(),
            title: c.title,
            artist: c.artist,
            album: c.album,
            cover_url: url,
            kind: "track".into(),
        });
    }
    for hit in qq_albums {
        if allowed_cover_variants(&hit.cover_url).is_none() {
            continue;
        }
        let asset_key = canonical_cover_asset_key(&hit.cover_url);
        let album_key = cover_album_dedup_key("qqmusic", &hit.name, &hit.artist);
        if !seen_assets.insert(asset_key) {
            continue;
        }
        if let Some(ak) = album_key {
            if !seen_albums.insert(ak) {
                continue;
            }
        }
        qq_out.push(CoverSearchCandidate {
            source: "qqmusic".into(),
            title: hit.name.clone(),
            artist: hit.artist,
            album: hit.name,
            cover_url: hit.cover_url,
            kind: "album".into(),
        });
    }

    // Interleave NetEase & QQ Music results so both sources are visible immediately in the grid.
    let mut out = Vec::new();
    let max_len = ncm_out.len().max(qq_out.len());
    for i in 0..max_len {
        if let Some(item) = ncm_out.get(i) {
            out.push(item.clone());
        }
        if let Some(item) = qq_out.get(i) {
            out.push(item.clone());
        }
        if out.len() >= 24 {
            break;
        }
    }
    Ok(out)
}

async fn probe_image_header(client: &Client, url: &reqwest::Url) -> Option<ImageInfo> {
    for (range_hdr, max_read) in [("bytes=0-65535", 65536usize), ("bytes=0-262143", 262144usize)] {
        let Ok(mut response) = client
            .get(url.clone())
            .header(reqwest::header::RANGE, range_hdr)
            .timeout(Duration::from_secs(4))
            .send()
            .await
        else {
            return None;
        };
        let status = response.status();
        if status != reqwest::StatusCode::OK && status != reqwest::StatusCode::PARTIAL_CONTENT {
            return None;
        }
        // If CDN ignores Range and sends 200 OK, stream up to 256 KiB directly on this connection
        // so JPEGs with large EXIF/ICC profiles before SOF still resolve cleanly.
        let cap = if status == reqwest::StatusCode::OK {
            262_144usize
        } else {
            max_read
        };
        let mut buf = Vec::with_capacity(16 * 1024);
        while let Ok(Some(chunk)) = response.chunk().await {
            let take = chunk.len().min(cap.saturating_sub(buf.len()));
            buf.extend_from_slice(&chunk[..take]);
            if let Some(info) = inspect_image_bytes(&buf) {
                return Some(info);
            }
            if buf.len() >= cap {
                break;
            }
        }
        if let Some(info) = inspect_image_bytes(&buf) {
            return Some(info);
        }
        // Only retry with a larger range if the server truncated at our 64 KiB boundary via 206.
        if status != reqwest::StatusCode::PARTIAL_CONTENT || buf.len() < 65536 {
            return None;
        }
    }
    None
}

/// Probes the highest available HD resolution for search-result cover URLs by reading only
/// image headers (typically <= 64 KiB per image, concurrency-capped at 6).
// Advance before the search starts, including searches that fail or return no results.
#[tauri::command]
pub fn cancel_cover_probes(state: State<'_, AppState>) -> u64 {
    let mut generation = 0;
    state.cover_probe_generation.send_modify(|current| {
        *current = current.wrapping_add(1);
        generation = *current;
    });
    generation
}

#[tauri::command]
pub async fn probe_cover_resolutions(
    state: State<'_, AppState>,
    urls: Vec<String>,
    generation: u64,
    on_result: tauri::ipc::Channel<CoverResolutionInfo>,
) -> Result<(), String> {
    let changes = state.cover_probe_generation.subscribe();
    if *changes.borrow() != generation {
        return Ok(());
    }
    let Some(http) = cover_http_client() else {
        return Ok(());
    };
    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(6));
    let mut probes = tokio::task::JoinSet::new();
    let mut seen = HashSet::new();

    for raw in urls.into_iter().take(24) {
        if !seen.insert(raw.clone()) {
            continue;
        }
        let Some((source_tag, variants)) = allowed_cover_variants(&raw) else {
            continue;
        };
        let permit_sem = sem.clone();
        let client = http.clone();
        probes.spawn(async move {
            let Ok(_permit) = permit_sem.acquire_owned().await else {
                return None;
            };
            tokio::time::timeout(Duration::from_secs(7), async move {
                let mut best: Option<(reqwest::Url, ImageInfo)> = None;
                for (idx, variant) in variants.into_iter().enumerate() {
                    let Some(info) = probe_image_header(&client, &variant).await else {
                        continue;
                    };
                    if best.as_ref().is_none_or(|(_, cur)| {
                        (info.min_edge(), info.area()) > (cur.min_edge(), cur.area())
                    }) {
                        best = Some((variant, info));
                    }
                    if (source_tag == "ncm" && idx == 0)
                        || (source_tag == "qq"
                            && ((idx == 0 && info.min_edge() >= 800) || info.min_edge() >= 1200))
                    {
                        break;
                    }
                }
                best.map(|(hd_url, info)| CoverResolutionInfo {
                    cover_url: raw,
                    hd_url: hd_url.to_string(),
                    width: info.width,
                    height: info.height,
                })
            })
            .await
            .ok()
            .flatten()
        });
    }

    stream_until_cancelled(changes, probes, |info| on_result.send(info).is_ok()).await;
    Ok(())
}

async fn stream_until_cancelled(
    mut changes: tokio::sync::watch::Receiver<u64>,
    probes: tokio::task::JoinSet<Option<CoverResolutionInfo>>,
    send: impl FnMut(CoverResolutionInfo) -> bool,
) {
    // Dropping the delivery future drops its JoinSet, including pending HTTP requests.
    tokio::select! {
        biased;
        _ = changes.changed() => {}
        _ = deliver_resolutions(probes, send) => {}
    }
}

async fn deliver_resolutions(
    mut probes: tokio::task::JoinSet<Option<CoverResolutionInfo>>,
    mut send: impl FnMut(CoverResolutionInfo) -> bool,
) {
    // Dropping the set cancels unfinished probes when the receiver disconnects or is superseded.
    while let Some(result) = probes.join_next().await {
        if let Ok(Some(info)) = result {
            if !send(info) {
                break;
            }
        }
    }
}

#[tauri::command]
pub async fn get_cached_cover(
    state: State<'_, AppState>,
    source: String,
    title: String,
    artist: String,
    album: String,
    thumb_fp: Option<String>,
    app_id: Option<String>,
) -> Result<Option<CachedCoverData>, String> {
    if !matches!(source.as_str(), "qqmusic" | "netease")
        || title.trim().is_empty()
        || artist.trim().is_empty()
    {
        return Ok(None);
    }
    let cache_id = cover_cache_id(&source, &title, &artist, &album, thumb_fp.as_deref());
    let data_root = state.data_root.clone();
    let player_scope = canonical_cover_player_scope(app_id.as_deref(), &source);
    let manual_id = manual_cover_id(&player_scope, &title, &artist, &album);
    let legacy_manual_id = (player_scope != source)
        .then(|| manual_cover_id(&source, &title, &artist, &album));
    Ok(tokio::task::spawn_blocking(move || {
        read_cached_cover(&data_root, &manual_id)
            .or_else(|| {
                legacy_manual_id
                    .as_deref()
                    .and_then(|mid| read_cached_cover(&data_root, mid))
            })
            .or_else(|| read_cached_cover(&data_root, &cache_id))
    })
    .await
    .ok()
    .flatten())
}

struct DownloadedCover {
    source_tag: &'static str,
    info: ImageInfo,
    bytes: Vec<u8>,
}

async fn download_best_variant_for_source(
    http: &Client,
    source_tag: &'static str,
    variants: Vec<reqwest::Url>,
) -> Option<DownloadedCover> {
    let mut best: Option<DownloadedCover> = None;
    for (idx, url) in variants.into_iter().enumerate() {
        let Some(bytes) = download_bounded(http, url, MAX_COVER_BYTES).await else {
            continue;
        };
        let Some(info) = validate_complete_image_bytes(&bytes) else {
            continue;
        };
        let is_better = best.as_ref().is_none_or(|cur| {
            (info.min_edge(), info.area(), bytes.len())
                > (cur.info.min_edge(), cur.info.area(), cur.bytes.len())
        });
        if is_better {
            best = Some(DownloadedCover {
                source_tag,
                info,
                bytes,
            });
        }
        // NetEase original (`idx == 0`) is already the full unresized master; resized `param=`
        // variants never upscale above it. QQ original (`T002M000`, `idx == 0`) at >=800px or
        // `T002R1200x1200` at >=1200px likewise avoids unnecessary fallback downloads.
        if (source_tag == "ncm" && idx == 0)
            || (source_tag == "qq"
                && ((idx == 0 && info.min_edge() >= 800) || info.min_edge() >= 1200))
        {
            break;
        }
    }
    best
}

fn cover_rank_key(item: &DownloadedCover) -> (u32, u64, usize, u8) {
    let source_tie = if item.source_tag == "ncm" { 1 } else { 0 };
    (
        item.info.min_edge(),
        item.info.area(),
        item.bytes.len(),
        source_tie,
    )
}

/// Downloads verified candidate URLs from NetEase and/or QQ Music concurrently, compares their
/// actual image resolutions (highest resolution wins), persists the winner atomically to
/// `data/cache/covers/`, and returns it if strictly larger than `min_edge`.
#[tauri::command]
pub async fn download_best_cover(
    app: AppHandle,
    state: State<'_, AppState>,
    source: String,
    title: String,
    artist: String,
    album: String,
    app_id: String,
    thumb_fp: Option<String>,
    urls: Vec<String>,
    min_edge: u32,
) -> Result<Option<CachedCoverData>, String> {
    if !matches!(source.as_str(), "qqmusic" | "netease")
        || title.trim().is_empty()
        || artist.trim().is_empty()
        || urls.is_empty()
    {
        return Ok(None);
    }
    if !state
        .player
        .still_playing_track(&app_id, &title, &artist, &album)
    {
        return Ok(None);
    }
    let Some(http) = cover_http_client() else {
        return Ok(None);
    };

    // Keep at most one verified URL per CDN source (up to 2 total: 1 NetEase + 1 QQ)
    // to compare both catalogs without redundant downloads.
    let mut selected: Vec<(&'static str, Vec<reqwest::Url>)> = Vec::new();
    let mut seen_tags: HashSet<&'static str> = HashSet::new();
    for raw in urls {
        let Some((tag, variants)) = allowed_cover_variants(&raw) else {
            continue;
        };
        if seen_tags.insert(tag) {
            selected.push((tag, variants));
        }
        if selected.len() >= 2 {
            break;
        }
    }
    if selected.is_empty() {
        return Ok(None);
    }

    let mut handles = Vec::with_capacity(selected.len());
    for (tag, variants) in selected {
        let client = http.clone();
        handles.push(tokio::spawn(async move {
            download_best_variant_for_source(&client, tag, variants).await
        }));
    }

    let mut winner: Option<DownloadedCover> = None;
    for handle in handles {
        if let Ok(Some(cand)) = handle.await {
            if winner
                .as_ref()
                .is_none_or(|cur| cover_rank_key(&cand) > cover_rank_key(cur))
            {
                winner = Some(cand);
            }
        }
    }

    let Some(best) = winner else {
        return Ok(None);
    };
    if best.info.min_edge() <= min_edge {
        return Ok(None);
    }
    if !state
        .player
        .still_playing_track(&app_id, &title, &artist, &album)
    {
        return Ok(None);
    }

    let cache_id = cover_cache_id(&source, &title, &artist, &album, thumb_fp.as_deref());
    let player_scope = canonical_cover_player_scope(Some(&app_id), &source);
    let manual_id = manual_cover_id(&player_scope, &title, &artist, &album);
    let legacy_manual_id = (player_scope != source)
        .then(|| manual_cover_id(&source, &title, &artist, &album));
    let data_root = state.data_root.clone();
    let source_tag = best.source_tag;
    let bytes = best.bytes;
    let player = state.player.clone();
    let app_id_chk = app_id.clone();
    let title_chk = title.clone();
    let artist_chk = artist.clone();
    let album_chk = album.clone();
    let Some(saved) = tokio::task::spawn_blocking(move || {
        if !player.still_playing_track(&app_id_chk, &title_chk, &artist_chk, &album_chk) {
            return Ok(None);
        }
        let mut protect = vec![manual_id.as_str()];
        if let Some(ref legacy) = legacy_manual_id {
            protect.push(legacy.as_str());
        }
        write_cached_cover_with_options(
            &data_root,
            &cache_id,
            source_tag,
            &bytes,
            false,
            None,
            &protect,
        )
        .map(Some)
    })
    .await
    .ok()
    .and_then(Result::ok)
    .flatten() else {
        return Ok(None);
    };

    if !saved.manual {
        emit_main(&app, "cover-cache-updated", ());
    }

    if !state
        .player
        .still_playing_track(&app_id, &title, &artist, &album)
    {
        return Ok(None);
    }
    Ok(Some(saved))
}

/// Downloads the user's manually selected cover from an allowlisted catalog URL and stores it
/// in `data/cache/covers/` with manual priority so automatic fetches never overwrite it.
#[tauri::command]
pub async fn apply_manual_cover(
    app: AppHandle,
    state: State<'_, AppState>,
    source: String,
    title: String,
    artist: String,
    album: String,
    app_id: String,
    url: String,
) -> Result<CachedCoverData, String> {
    if !matches!(source.as_str(), "qqmusic" | "netease")
        || title.trim().is_empty()
        || artist.trim().is_empty()
    {
        return Err("当前未连接受支持的播放器曲目".into());
    }
    if !state
        .player
        .still_playing_track(&app_id, &title, &artist, &album)
    {
        return Err("当前播放曲目已切换".into());
    }
    let Some((source_tag, variants)) = allowed_cover_variants(&url) else {
        return Err("不支持的封面图片地址".into());
    };
    let http = cover_http_client().ok_or("HTTP 客户端初始化失败")?;
    let downloaded = download_best_variant_for_source(http, source_tag, variants)
        .await
        .ok_or("封面图片下载或解析失败")?;

    let player_scope = canonical_cover_player_scope(Some(&app_id), &source);
    let cache_id = manual_cover_id(&player_scope, &title, &artist, &album);
    let data_root = state.data_root.clone();
    let bytes = downloaded.bytes;
    let player = state.player.clone();
    let source_url_saved = url;
    let saved = tokio::task::spawn_blocking(move || {
        if !player.still_playing_track(&app_id, &title, &artist, &album) {
            return Err("当前播放曲目已切换".into());
        }
        write_cached_cover_with_options(
            &data_root,
            &cache_id,
            source_tag,
            &bytes,
            true,
            Some(&source_url_saved),
            &[],
        )
    })
    .await
    .map_err(|e| e.to_string())??;

    emit_main(&app, "cover-cache-updated", ());
    Ok(saved)
}

#[tauri::command]
pub async fn clear_track_cover_cache(
    app: AppHandle,
    state: State<'_, AppState>,
    source: String,
    title: String,
    artist: String,
    album: String,
    thumb_fp: Option<String>,
    app_id: Option<String>,
) -> Result<bool, String> {
    if !matches!(source.as_str(), "qqmusic" | "netease")
        || title.trim().is_empty()
        || artist.trim().is_empty()
    {
        return Ok(false);
    }
    let cache_id = cover_cache_id(&source, &title, &artist, &album, thumb_fp.as_deref());
    let cache_id_no_fp = thumb_fp
        .as_deref()
        .filter(|fp| !fp.trim().is_empty())
        .map(|_| cover_cache_id(&source, &title, &artist, &album, None));
    let player_scope = canonical_cover_player_scope(app_id.as_deref(), &source);
    let manual_id = manual_cover_id(&player_scope, &title, &artist, &album);
    let legacy_manual_id = (player_scope != source)
        .then(|| manual_cover_id(&source, &title, &artist, &album));
    let data_root = state.data_root.clone();
    let removed = tokio::task::spawn_blocking(move || -> Result<bool, String> {
        let mut any = remove_cached_cover(&data_root, &manual_id)?;
        if let Some(ref legacy) = legacy_manual_id {
            any |= remove_cached_cover(&data_root, legacy)?;
        }
        any |= remove_cached_cover(&data_root, &cache_id)?;
        if let Some(ref no_fp) = cache_id_no_fp {
            if no_fp != &cache_id {
                any |= remove_cached_cover(&data_root, no_fp)?;
            }
        }
        Ok(any)
    })
    .await
    .map_err(|e| e.to_string())??;
    if removed {
        emit_main(&app, "cover-cache-updated", ());
    }
    Ok(removed)
}

#[tauri::command]
pub async fn get_cover_cache_stats(state: State<'_, AppState>) -> Result<CoverCacheStats, String> {
    let data_root = state.data_root.clone();
    tokio::task::spawn_blocking(move || read_disk_cover_cache_stats(&data_root))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn clear_cover_cache(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<CoverCacheClearResult, String> {
    let data_root = state.data_root.clone();
    let res = tokio::task::spawn_blocking(move || clear_disk_cover_cache(&data_root))
        .await
        .map_err(|e| e.to_string())??;
    emit_main(&app, "cover-cache-updated", ());
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cancellation_interrupts_a_pending_probe() {
        let (tx, rx) = tokio::sync::watch::channel(0);
        let (started, ready) = tokio::sync::oneshot::channel();
        let (mut dropped, hold) = tokio::sync::oneshot::channel::<()>();
        let mut probes = tokio::task::JoinSet::new();
        probes.spawn(async move {
            started.send(()).unwrap();
            let _ = hold.await;
            None
        });
        let task = tokio::spawn(stream_until_cancelled(rx, probes, |_| panic!("stale probe")));
        ready.await.unwrap();
        tx.send(1).unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            task.await.unwrap();
            dropped.closed().await;
        }).await.unwrap();
    }

    #[tokio::test]
    async fn slow_first_probe_does_not_block_later_badges() {
        let mut probes = tokio::task::JoinSet::new();
        let (release, wait) = tokio::sync::oneshot::channel();
        probes.spawn(async move {
            wait.await.unwrap();
            None
        });
        probes.spawn(async {
            Some(CoverResolutionInfo {
                cover_url: "fast".into(),
                hd_url: "hd".into(),
                width: 800,
                height: 800,
            })
        });
        let mut gate = Some(release);
        let delivery = deliver_resolutions(probes, |info| {
            assert_eq!(info.cover_url, "fast");
            gate.take().unwrap().send(()).unwrap();
            true
        });
        tokio::time::timeout(Duration::from_secs(2), delivery).await.unwrap();
        assert!(gate.is_none());
    }

    #[test]
    fn only_catalog_thumbnails_can_be_sampled() {
        assert!(sample_url("https://p2.music.126.net/abc/123.jpg?param=64y64").is_some());
        assert!(sample_url("https://p2.music.126.net/abc/123.png?param=64y64").is_some());
        assert!(sample_url("https://p2.music.126.net/abc/123.jpg?token=xyz&param=64y64").is_some());
        assert!(sample_url("https://y.gtimg.cn/music/photo_new/T002R300x300M000abc.jpg").is_some());
        assert!(sample_url(
            "https://y.gtimg.cn/music/photo_new/T002R300x300M000002k2G8Z0j3wcO_1.jpg"
        )
        .is_some());
        for bad in [
            "https://example.org/abc.jpg?param=64y64",
            "https://p2.music.126.net/abc.jpg?param=1600y1600",
            "https://p2.music.126.net/abc.jpg?token=xyz&param=1600y1600",
            "https://p2.music.126.net/abc.jpg?token=xyz",
            "https://p2.music.126.net.example.org/abc.jpg?param=64y64",
            "http://p2.music.126.net/abc.jpg?param=64y64",
            "https://y.gtimg.cn/other.jpg",
            "https://y.gtimg.cn/music/photo_new/T002R300x300M000../etc.jpg",
        ] {
            assert!(sample_url(bad).is_none(), "should reject {bad}");
        }
    }

    #[test]
    fn allowed_cover_variants_expands_hd_ladders_and_rejects_arbitrary_hosts() {
        let (tag, qq) = allowed_cover_variants(
            "https://y.gtimg.cn/music/photo_new/T002R300x300M000002k2G8Z0j3wcO_1.jpg",
        )
        .unwrap();
        assert_eq!(tag, "qq");
        assert_eq!(
            qq[0].as_str(),
            "https://y.gtimg.cn/music/photo_new/T002M000002k2G8Z0j3wcO_1.jpg"
        );
        assert_eq!(
            qq[1].as_str(),
            "https://y.gtimg.cn/music/photo_new/T002R1200x1200M000002k2G8Z0j3wcO_1.jpg"
        );
        assert_eq!(
            qq[2].as_str(),
            "https://y.gtimg.cn/music/photo_new/T002R800x800M000002k2G8Z0j3wcO_1.jpg"
        );

        let (tag, ncm) = allowed_cover_variants(
            "http://p1.music.126.net/abc/123.jpg?param=300y300&token=xyz",
        )
        .unwrap();
        assert_eq!(tag, "ncm");
        assert_eq!(
            ncm[0].as_str(),
            "https://p1.music.126.net/abc/123.jpg?token=xyz"
        );
        assert_eq!(
            ncm[1].as_str(),
            "https://p1.music.126.net/abc/123.jpg?token=xyz&param=1600y1600"
        );

        assert!(allowed_cover_variants("https://evil.example/art.jpg").is_none());
        assert!(allowed_cover_variants("file:///C:/Windows/win.ini").is_none());
    }

    #[test]
    fn canonical_cover_asset_key_deduplicates_cdn_shards_and_qq_pmid_suffixes() {
        assert_eq!(
            canonical_cover_asset_key("http://p1.music.126.net/abc/123.jpg?param=300y300"),
            canonical_cover_asset_key("https://p2.music.126.net/abc/123.jpg?param=64y64")
        );
        assert_eq!(
            canonical_cover_asset_key(
                "https://y.gtimg.cn/music/photo_new/T002R300x300M000002k2G8Z0j3wcO.jpg"
            ),
            canonical_cover_asset_key(
                "https://y.gtimg.cn/music/photo_new/T002R800x800M000002k2G8Z0j3wcO_1.jpg"
            )
        );
        assert_eq!(
            cover_album_dedup_key("netease", "Show - Single", "Ado"),
            cover_album_dedup_key("netease", "Show", "Ado / feat. Guest")
        );
    }
}
