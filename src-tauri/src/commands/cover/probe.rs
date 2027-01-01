use std::collections::HashSet;
use std::time::Duration;

use reqwest::Client;
use tauri::State;

use super::{
    urls::{allowed_cover_variants, cover_http_client},
    CoverResolutionInfo,
};
use crate::commands::AppState;
use crate::storage::{inspect_image_bytes, ImageInfo};

async fn probe_image_header(client: &Client, url: &reqwest::Url) -> Option<ImageInfo> {
    for (range_hdr, max_read) in [
        ("bytes=0-65535", 65536usize),
        ("bytes=0-262143", 262144usize),
    ] {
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
        let task = tokio::spawn(stream_until_cancelled(rx, probes, |_| {
            panic!("stale probe")
        }));
        ready.await.unwrap();
        tx.send(1).unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            task.await.unwrap();
            dropped.closed().await;
        })
        .await
        .unwrap();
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
        tokio::time::timeout(Duration::from_secs(2), delivery)
            .await
            .unwrap();
        assert!(gate.is_none());
    }
}
