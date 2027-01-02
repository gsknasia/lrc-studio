use tauri::{AppHandle, Manager, State};
use std::sync::atomic::Ordering;

use crate::commands::{emit_main, AppState};
use crate::storage::{
    canonical_cover_player_scope, clear_cover_cache as clear_disk_cover_cache, cover_cache_id,
    get_cover_cache_stats as read_disk_cover_cache_stats, manual_cover_id, read_cached_covers,
    remove_cached_covers, CachedCoverData, CoverCacheClearResult, CoverCacheStats,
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
    tokio::task::spawn_blocking(move || {
        let mut ids = vec![manual_id.as_str()];
        if let Some(ref legacy) = legacy_manual_id { ids.push(legacy); }
        ids.push(&cache_id);
        read_cached_covers(&data_root, &ids)
    }).await.map_err(|e| e.to_string())?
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
    let app_bg = app.clone();
    let removed = tokio::task::spawn_blocking(move || -> Result<bool, String> {
        let st = app_bg.state::<AppState>();
        let _mutation = st.cover_cache_mutation.lock().unwrap_or_else(|e| e.into_inner());
        st.cover_cache_epoch.fetch_add(1, Ordering::SeqCst);
        let mut ids = vec![manual_id.as_str(), cache_id.as_str()];
        if let Some(ref legacy) = legacy_manual_id { ids.push(legacy); }
        if let Some(ref no_fp) = cache_id_no_fp { ids.push(no_fp); }
        remove_cached_covers(&data_root, &ids)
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
    let app_bg = app.clone();
    let res = tokio::task::spawn_blocking(move || {
        let st = app_bg.state::<AppState>();
        let _mutation = st.cover_cache_mutation.lock().unwrap_or_else(|e| e.into_inner());
        st.cover_cache_epoch.fetch_add(1, Ordering::SeqCst);
        clear_disk_cover_cache(&data_root)
    })
        .await
        .map_err(|e| e.to_string())??;
    emit_main(&app, "cover-cache-updated", ());
    Ok(res)
}
