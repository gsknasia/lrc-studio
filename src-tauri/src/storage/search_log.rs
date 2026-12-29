use chrono::Utc;
use std::fs;
use std::path::{Path, PathBuf};

pub fn search_log_path(data_root: &Path) -> PathBuf {
    data_root.join("logs").join("search.log")
}

/// Append a timestamped diagnostic entry to `data/logs/search.log` (rotates if > 2MB).
pub fn append_search_log(data_root: &Path, entry: &str) {
    use std::sync::{mpsc, OnceLock};
    type Queue = mpsc::SyncSender<(PathBuf, String)>;
    static QUEUE: OnceLock<Queue> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<(PathBuf, String)>(64);
        let _ = std::thread::Builder::new().name("search-log".into()).spawn(move || {
            for (root, message) in rx { write_entry(&root, &message); }
        });
        tx
    });
    if queue.try_send((data_root.to_owned(), entry.to_owned())).is_err() {
        eprintln!("Search log unavailable or backlogged");
    }
}

// A single worker serializes rotation and append without blocking playback.
fn write_entry(data_root: &Path, entry: &str) {
    use std::io::Write;
    let path = search_log_path(data_root);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if super::ensure_regular(&path).is_err() { return; }
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > 2 * 1024 * 1024 {
            let backup = path.with_extension("log.old");
            let _ = fs::rename(&path, backup);
        }
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let ts = Utc::now().format("%Y-%m-%d %H:%M:%S UTC");
        let _ = writeln!(f, "[{}]\n{}\n", ts, entry.trim_end());
    }
}
