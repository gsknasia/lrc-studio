use crate::{commands::{emit_main, refresh_library, AppState}, storage, storage::load_song_from_folder};
use notify::{EventKind, RecursiveMode, Watcher};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use tauri::Manager;

fn target_dir(state: &AppState) -> PathBuf {
    let root = PathBuf::from(&state.settings.lock().unwrap_or_else(|e| e.into_inner()).lyrics_dir);
    std::path::absolute(&root).unwrap_or(root)
}

fn same_dir(state: &AppState, target: &Path) -> bool {
    target_dir(state) == target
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
            let Some(name) = path.file_name().and_then(|s| s.to_str()) else { continue };
            if parent == root {
                if matches!(event.kind, EventKind::Modify(kind) if !matches!(kind, notify::event::ModifyKind::Name(_))) {
                    continue;
                }
                if name.starts_with('.') || name.ends_with(".tmp")
                    || name.starts_with(storage::INDEX_FILE)
                    || name.starts_with(storage::CUSTOM_READINGS_FILE)
                    || path.is_file() { continue; }
                folders.insert(path);
            } else if parent.parent() == Some(root)
                && [storage::LYRIC_FILE, storage::META_FILE, storage::RUBY_FILE, storage::TRANS_FILE, storage::ROMA_FILE]
                    .iter().any(|file| name.eq_ignore_ascii_case(file))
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
            let mut watched: Option<(PathBuf, Option<std::time::SystemTime>)> = None;
            loop {
                let state = watch_handle.state::<AppState>();
                let target = target_dir(&state);
                let identity = std::fs::metadata(&target).ok().map(|m| m.created().ok());
                if watched.as_ref().map(|(path, created)| (path, *created)) != identity.map(|id| (&target, id)) {
                    if let Some((old, _)) = watched.take() {
                        let _ = watcher.unwatch(&old);
                    }
                    let Some(created) = identity else {
                        std::thread::sleep(Duration::from_millis(500));
                        continue;
                    };
                    if let Err(err) = watcher.watch(&target, RecursiveMode::Recursive) {
                        eprintln!("Cannot watch {}: {err}", target.display());
                        std::thread::sleep(Duration::from_secs(2));
                        continue;
                    }
                    watched = Some((target.clone(), created));
                    refresh_library(&watch_handle);
                }
                let ev = match rx.recv_timeout(Duration::from_millis(500)) {
                    Ok(Ok(ev)) => ev,
                    Ok(Err(_)) => {
                        if let Some((old, _)) = watched.take() { let _ = watcher.unwatch(&old); }
                        continue;
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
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
                        Ok(Err(_)) => {
                            if let Some((old, _)) = watched.take() { let _ = watcher.unwatch(&old); }
                            break;
                        }
                        _ => break,
                    }
                }
                // Delay until internal writes settle. Discarding this batch also lost external edits.
                if let Ok(last) = state.last_internal_write_at.lock() {
                    let delay = Duration::from_millis(450).saturating_sub(last.elapsed());
                    drop(last);
                    std::thread::sleep(delay);
                    for ev in rx.try_iter().take(4096).flatten() { collect_changes(&target, ev, &mut folders); }
                }
                if !same_dir(&state, &target) {
                    continue;
                }
                let (current_folder, before_seq, before_gen) = {
                    let current = state
                        .current_song
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    let seq = state.song_broadcast.seq.load(Ordering::SeqCst);
                    let gen = state.track_generation.load(Ordering::SeqCst);
                    (
                        current.as_ref().map(|s| PathBuf::from(&s.folder_path)),
                        seq,
                        gen,
                    )
                };

                // Notify main window about any changed song folder so detached editing hot-reloads too
                for parent in &folders {
                    emit_main(&watch_handle, "local-song-file-changed", parent.to_string_lossy());
                }
                if let Some(folder) = current_folder {
                    let absolute = std::path::absolute(&folder).unwrap_or_else(|_| folder.clone());
                    if folders.contains(&absolute) && absolute.parent() == Some(target.as_path()) {
                        let next = match load_song_from_folder(&folder) {
                            Ok(song) => Some(Some(song)),
                            Err(_) if matches!(folder.join(storage::LYRIC_FILE).try_exists(), Ok(false)) => Some(None),
                            Err(_) => None, // Preserve current state on transient sharing errors.
                        };
                        if let Some(next) = next.filter(|_| same_dir(&state, &target)) {
                            let should_notify = {
                                let mut current = state.current_song.lock().unwrap_or_else(|e| e.into_inner());
                                let still_same = state.song_broadcast.seq.load(Ordering::SeqCst) == before_seq
                                    && state.track_generation.load(Ordering::SeqCst) == before_gen
                                    && current.as_ref().is_some_and(|s| Path::new(&s.folder_path) == folder);
                                if still_same {
                                    if next.is_none() {
                                        *state.fetch_status.lock().unwrap_or_else(|e| e.into_inner()) = "not_found".into();
                                    }
                                    *current = next;
                                    state.song_broadcast.seq.fetch_add(1, Ordering::SeqCst);
                                    true
                                } else {
                                    false
                                }
                            };
                            if should_notify {
                                state.song_broadcast.notify.notify_one();
                            }
                        }
                    }
                }
                if same_dir(&state, &target) {
                    storage::write_library_index(&target);
                    refresh_library(&watch_handle);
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

#[test]
fn dotted_folders_are_tracked_but_root_housekeeping_is_ignored() {
    let mut folders = BTreeSet::new();
    for p in ["lib/Mrs. GREEN APPLE", "lib/index.json", "lib/index.json.bak", "lib/custom_readings.toml", "lib/.lrcstudio-pending.json", "lib/a/unused.lrc"] {
        collect_changes(Path::new("lib"), notify::Event::new(EventKind::Remove(notify::event::RemoveKind::Any)).add_path(p.into()), &mut folders);
    }
    assert_eq!(folders, BTreeSet::from(["lib/Mrs. GREEN APPLE".into()]));
}
