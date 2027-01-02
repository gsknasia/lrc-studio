use std::collections::HashSet;
use std::time::Duration;

use reqwest::Client;
use tauri::{AppHandle, Manager, State};
use std::sync::atomic::Ordering;

use super::urls::{allowed_cover_variants, cover_http_client, download_bounded};
use crate::commands::{emit_main, wait_while_current, AppState};
use crate::storage::{
    canonical_cover_player_scope, cover_cache_id, manual_cover_id, validate_complete_image_bytes,
    write_cached_cover_with_options, CachedCoverData, ImageInfo, MAX_COVER_BYTES,
};

#[derive(Clone, Copy)]
struct CoverRequest {
    epoch: u64,
    generation: u64,
    revision: u64,
}
impl CoverRequest {
    fn capture(st: &AppState) -> Self {
        Self {
            epoch: st.cover_cache_epoch.load(Ordering::SeqCst),
            generation: st.track_generation.load(Ordering::SeqCst),
            revision: st.player.snapshot_light().cover_revision,
        }
    }
    fn current(self, st: &AppState, app: &str, title: &str, artist: &str, album: &str) -> bool {
        self.epoch == st.cover_cache_epoch.load(Ordering::SeqCst)
            && self.generation == st.track_generation.load(Ordering::SeqCst)
            && self.revision == st.player.snapshot_light().cover_revision
            && st.player.still_playing_track(app, title, artist, album)
    }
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

async fn collect_best_download(
    mut downloads: tokio::task::JoinSet<Option<DownloadedCover>>,
    current: impl Fn() -> bool,
) -> Option<DownloadedCover> {
    let mut winner: Option<DownloadedCover> = None;
    let mut poll_track = tokio::time::interval(Duration::from_millis(200));
    loop {
        tokio::select! {
            biased;
            _ = poll_track.tick() => {
                if !current() {
                    // Dropping the JoinSet aborts per-CDN downloads and their HTTP bodies.
                    return None;
                }
            }
            result = downloads.join_next() => {
                match result {
                    Some(Ok(Some(cand))) if winner.as_ref().is_none_or(|cur| cover_rank_key(&cand) > cover_rank_key(cur)) => winner = Some(cand),
                    Some(_) => {},
                    None => break,
                }
            }
        }
    }
    current().then_some(winner).flatten()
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
    let request = CoverRequest::capture(&state);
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

    let mut downloads = tokio::task::JoinSet::new();
    for (tag, variants) in selected {
        let client = http.clone();
        downloads
            .spawn(async move { download_best_variant_for_source(&client, tag, variants).await });
    }
    let Some(best) = collect_best_download(downloads, || {
        request.current(&state, &app_id, &title, &artist, &album)
    })
    .await
    else {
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
    let legacy_manual_id =
        (player_scope != source).then(|| manual_cover_id(&source, &title, &artist, &album));
    let data_root = state.data_root.clone();
    let source_tag = best.source_tag;
    let bytes = best.bytes;
    let app_bg = app.clone();
    let app_id_chk = app_id.clone();
    let title_chk = title.clone();
    let artist_chk = artist.clone();
    let album_chk = album.clone();
    let Some(saved) = tokio::task::spawn_blocking(move || {
        let st = app_bg.state::<AppState>();
        let _mutation = st.cover_cache_mutation.lock().unwrap_or_else(|e| e.into_inner());
        if !request.current(&st, &app_id_chk, &title_chk, &artist_chk, &album_chk) {
            return Ok(None);
        }
        let mut protect = vec![manual_id.as_str()];
        if let Some(ref legacy) = legacy_manual_id {
            protect.push(legacy.as_str());
        }
        write_cached_cover_with_options(
            &data_root, &cache_id, source_tag, &bytes, false, None, &protect,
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

    if !request.current(&state, &app_id, &title, &artist, &album) {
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
    let request = CoverRequest::capture(&state);
    let downloaded = wait_while_current(
        download_best_variant_for_source(http, source_tag, variants),
        || request.current(&state, &app_id, &title, &artist, &album)
    ).await.ok_or("当前播放曲目或封面已切换")?.ok_or("封面图片下载或解析失败")?;

    let player_scope = canonical_cover_player_scope(Some(&app_id), &source);
    let cache_id = manual_cover_id(&player_scope, &title, &artist, &album);
    let legacy_id = (player_scope != source).then(|| manual_cover_id(&source, &title, &artist, &album));
    let data_root = state.data_root.clone();
    let bytes = downloaded.bytes;
    let app_bg = app.clone();
    let source_url_saved = url;
    let saved = tokio::task::spawn_blocking(move || -> Result<CachedCoverData, String> {
        let st = app_bg.state::<AppState>();
        let _mutation = st.cover_cache_mutation.lock().unwrap_or_else(|e| e.into_inner());
        if !request.current(&st, &app_id, &title, &artist, &album) {
            return Err("当前播放曲目已切换".into());
        }
        let saved = write_cached_cover_with_options(
            &data_root, &cache_id, source_tag, &bytes, true, Some(&source_url_saved), &[],
        )?;
        if let Some(legacy) = legacy_id {
            if let Err(err) = crate::storage::remove_cached_cover(&data_root, &legacy) {
                eprintln!("Legacy cover binding cleanup: {err}");
            }
        }
        Ok(saved)
    })
    .await
    .map_err(|e| e.to_string())??;

    emit_main(&app, "cover-cache-updated", ());
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    #[tokio::test]
    async fn abandoned_track_cancels_inflight_downloads() {
        let current = Arc::new(AtomicBool::new(true));
        let (started, ready) = tokio::sync::oneshot::channel();
        let (mut dropped, hold) = tokio::sync::oneshot::channel::<()>();
        let mut downloads = tokio::task::JoinSet::new();
        downloads.spawn(async move {
            started.send(()).unwrap();
            let _ = hold.await;
            None
        });
        let flag = current.clone();
        let task = tokio::spawn(async move {
            collect_best_download(downloads, || flag.load(Ordering::SeqCst)).await
        });
        ready.await.unwrap();
        current.store(false, Ordering::SeqCst);
        tokio::time::timeout(Duration::from_secs(2), async {
            assert!(task.await.unwrap().is_none());
            dropped.closed().await;
        })
        .await
        .unwrap();
    }
}
