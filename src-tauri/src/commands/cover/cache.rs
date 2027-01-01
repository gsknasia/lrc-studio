use tauri::{AppHandle, State};

use crate::commands::{emit_main, AppState};
use crate::storage::{
    canonical_cover_player_scope, clear_cover_cache as clear_disk_cover_cache, cover_cache_id,
    get_cover_cache_stats as read_disk_cover_cache_stats, manual_cover_id, read_cached_cover,
    remove_cached_cover, CachedCoverData, CoverCacheClearResult, CoverCacheStats,
};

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
    let legacy_manual_id =
        (player_scope != source).then(|| manual_cover_id(&source, &title, &artist, &album));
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
    let legacy_manual_id =
        (player_scope != source).then(|| manual_cover_id(&source, &title, &artist, &album));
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
