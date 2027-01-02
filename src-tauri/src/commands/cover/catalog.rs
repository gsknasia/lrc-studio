use std::collections::HashSet;

use reqwest::Client;
use tauri::State;

use super::{urls::allowed_cover_variants, CoverSearchCandidate};
use crate::commands::{wait_while_current, AppState};
use crate::matching::decision::canonical_cover_asset_key;
use crate::model::SearchCandidate;
use crate::sources;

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
    let song_fut =
        sources::qqmusic::search(http, qq_query, title, artist, clean_album, duration_ms);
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
    if allowed_cover_variants(&url).is_none() { return; }
    let url = if let Some(tail) = url.strip_prefix("http://") { format!("https://{}", tail) } else { url };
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
            let a_sim =
                sources::artist_match_ratio(artist, title, &c.artist, &c.title, &c.artist_aliases)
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
        if clean_album.is_empty() { has_strong_match = true; }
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
        if clean_album.is_empty() { has_strong_match = true; }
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

    let current = || {
        state
            .player
            .still_playing_track(&app_id, &title, &artist, &snap.album)
    };
    let Some((mut urls, has_strong_match)) = wait_while_current(
        query_both_catalogs_for_covers(
            &state.http,
            &title,
            &artist,
            clean_album,
            effective_dur,
            has_thumb,
        ),
        &current,
    )
    .await
    else {
        return Ok(Vec::new());
    };

    // Apple Music / romanized fallback: resolve canonical JP/CN title & album whenever direct
    // lookup did not yield a strong metadata match (not only when fuzzy list is empty).
    if !has_strong_match
        && (sources::apple_resolve::is_apple_music_app(&app_id)
            || sources::apple_resolve::looks_latin_only(&title)
            || sources::apple_resolve::looks_latin_only(&artist))
    {
        let Some(resolved_result) = wait_while_current(
            sources::apple_resolve::resolve_original_metadata(
                &state.http,
                &title,
                &artist,
                clean_album,
                effective_dur,
            ),
            &current,
        )
        .await
        else {
            return Ok(Vec::new());
        };
        if let Some(resolved) = resolved_result {
            let r_album = if resolved.album.trim().is_empty() {
                clean_album
            } else {
                resolved.album.trim()
            };
            if resolved.title != title || resolved.artist != artist || r_album != clean_album {
                let Some((canon_urls, _)) = wait_while_current(
                    query_both_catalogs_for_covers(
                        &state.http,
                        &resolved.title,
                        &resolved.artist,
                        r_album,
                        effective_dur,
                        has_thumb,
                    ),
                    &current,
                )
                .await
                else {
                    return Ok(Vec::new());
                };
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

#[cfg(test)]
mod tests {
    use super::*;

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
