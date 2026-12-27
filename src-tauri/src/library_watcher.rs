use crate::{commands::AppState, storage, storage::load_song_from_folder};
use notify::{EventKind, RecursiveMode, Watcher};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use tauri::{Emitter, Manager};

fn same_dir(state: &AppState, target: &Path) -> bool {
    Path::new(
        &state
            .settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .lyrics_dir,
    ) == target
}
fn collect_changes(root: &Path, event: notify::Event, folders: &mut BTreeSet<PathBuf>) {
    if !matches!(
        event.kind,
        EventKind::Modify(_) | EventKind::Create(_) | EventKind::Remove(_)
    ) {
        return;
    }
    for path in event.paths {
        if !path.starts_with(root) {
            continue;
        }
        if let Some(parent) = path.parent() {
            if parent == root && path.extension().is_none() {
                folders.insert(path);
            } else if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    ["lrc", "json", "toml"]
                        .iter()
                        .any(|e| ext.eq_ignore_ascii_case(e))
                })
            {
                folders.insert(parent.to_owned());
            }
        }
    }
}
pub fn start(watch_handle: tauri::AppHandle) -> std::io::Result<()> {
    // Spawn local lyrics folder watcher for instant hot-reload when user/AI edits files

    std::thread::Builder::new()
        .name("lyrics-file-watcher".to_string())
        .spawn(move || {
            let (tx, rx) = std::sync::mpsc::channel();
            let Ok(mut watcher) = notify::recommended_watcher(move |res| {
                let _ = tx.send(res);
            }) else {
                return;
            };
            let mut watched: Option<PathBuf> = None;
            loop {
                let state = watch_handle.state::<AppState>();
                let target = PathBuf::from(
                    &state
                        .settings
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .lyrics_dir,
                );
                if watched.as_ref() != Some(&target) {
                    if let Some(old) = watched.take() {
                        let _ = watcher.unwatch(&old);
                    }
                    if let Err(err) = watcher.watch(&target, RecursiveMode::Recursive) {
                        eprintln!("Cannot watch {}: {err}", target.display());
                        std::thread::sleep(Duration::from_secs(2));
                        continue;
                    }
                    watched = Some(target.clone());
                }
                let ev = match rx.recv_timeout(Duration::from_millis(500)) {
                    Ok(Ok(ev)) => ev,
                    Ok(Err(_)) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                };
                let mut folders = BTreeSet::new();
                collect_changes(&target, ev, &mut folders);
                if folders.is_empty() {
                    continue;
                }
                let started = Instant::now();
                while started.elapsed() < Duration::from_millis(500) {
                    match rx.recv_timeout(Duration::from_millis(120)) {
                        Ok(Ok(event)) => collect_changes(&target, event, &mut folders),
                        _ => break,
                    }
                }
                // Delay until internal writes settle. Discarding this batch also lost external edits.
                if let Ok(last) = state.last_internal_write_at.lock() {
                    let delay = Duration::from_millis(450).saturating_sub(last.elapsed());
                    drop(last);
                    std::thread::sleep(delay);
                }
                if !same_dir(&state, &target) {
                    continue;
                }
                let current_folder = state
                    .current_song
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .map(|s| PathBuf::from(&s.folder_path));

                // Notify main window about any changed song folder so detached editing hot-reloads too
                for parent in &folders {
                    if parent.join("lyric.lrc").exists() {
                        let _ = watch_handle.emit_to(
                            "main",
                            "local-song-file-changed",
                            parent.to_string_lossy(),
                        );
                    }
                }
                if let Some(folder) = current_folder.filter(|p| folders.contains(p)) {
                    if let Ok(song) = load_song_from_folder(&folder) {
                        let mut current =
                            state.current_song.lock().unwrap_or_else(|e| e.into_inner());
                        if current
                            .as_ref()
                            .is_some_and(|s| Path::new(&s.folder_path) == folder)
                        {
                            *current = Some(song.clone());
                            drop(current);
                            let _ = watch_handle.emit("song-loaded", song);
                        }
                    }
                }
                let lib = storage::list_local_songs(&target);
                if same_dir(&state, &target) {
                    let _ = watch_handle.emit_to("main", "library-updated", &lib);
                }
            }
        })
        .map(|_| ())
}
#[test]
fn batch_tracks_all_changed_folders() {
    let mut folders = BTreeSet::new();
    for p in [
        "lib/a/lyric.lrc",
        "lib/b/lyric.LRC",
        "lib/a/meta.json",
        "other/c/x.lrc",
        "lib/c/tmp.bak",
    ] {
        collect_changes(
            Path::new("lib"),
            notify::Event::new(EventKind::Create(notify::event::CreateKind::File))
                .add_path(p.into()),
            &mut folders,
        );
    }
    assert_eq!(folders, BTreeSet::from(["lib/a".into(), "lib/b".into()]));
}
