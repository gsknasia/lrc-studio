use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

pub(super) static WRITER: Mutex<()> = Mutex::new(());

pub fn atomic_write(path: impl AsRef<Path>, data: impl AsRef<[u8]>) -> io::Result<()> {
    let _guard = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    commit(&[(path.as_ref().to_owned(), data.as_ref())])
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_file(&self.0) {
            if e.kind() != io::ErrorKind::NotFound {
                eprintln!("Cleanup {:?}: {e}", self.0);
            }
        }
    }
}

fn stage(path: &Path, data: &[u8]) -> io::Result<Temp> {
    static ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = sibling(path, &format!(".{}.{id}.tmp", std::process::id()));
    let mut f = fs::File::create_new(&tmp)?;
    let guard = Temp(tmp);
    let result = f.write_all(data).and_then(|_| f.sync_all());
    drop(f);
    result?;
    Ok(guard)
}

const JOURNAL: &str = ".lrcstudio-pending.json";

pub(super) fn has_pending(dir: &Path) -> bool {
    dir.join(JOURNAL).try_exists().unwrap_or(true)
}

fn optional(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn replace(path: &Path, data: &[u8]) -> io::Result<()> {
    let tmp = stage(path, data)?;
    fs::rename(&tmp.0, path)
}

fn backup(path: &Path, old: &[u8]) -> io::Result<()> {
    let latest = sibling(path, ".bak");
    let second = sibling(path, ".bak.1");
    if let Some(previous) = optional(&latest)? {
        if previous == old {
            return Ok(());
        }
        if let Some(older) = optional(&second)? {
            replace(&sibling(path, ".bak.2"), &older)?;
        }
        replace(&second, &previous)?;
    }
    replace(&latest, old)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Change {
    name: String,
    existed: bool,
    replacement: String,
}

fn song_file(name: &str) -> bool {
    matches!(
        name,
        super::LYRIC_FILE
            | super::TRANS_FILE
            | super::RUBY_FILE
            | super::ROMA_FILE
            | super::META_FILE
    )
}

// A journal left behind means the bundle never committed. Recovery is idempotent.
// Never undo an unrelated edit made by another program after a crash.
pub(super) fn recover(dir: &Path) -> io::Result<()> {
    let marker = dir.join(JOURNAL);
    let Some(raw) = optional(&marker)? else {
        return Ok(());
    };
    let changes: Vec<Change> = serde_json::from_slice(&raw)?;
    let mut seen = std::collections::HashSet::new();
    let mut rollback = Vec::new();
    // Validate the entire bundle before touching any sibling. A conflict must
    // leave even the otherwise recoverable files available for inspection.
    for change in changes.iter().rev() {
        if !song_file(&change.name) || !seen.insert(&change.name) {
            return Err(io::Error::other("Invalid recovery filename"));
        }
        let path = dir.join(&change.name);
        let current = optional(&path)?;
        let old = if change.existed {
            Some(fs::read(sibling(&path, ".bak"))?)
        } else {
            None
        };
        if current == old {
            continue;
        }
        if current.as_deref() != Some(change.replacement.as_bytes()) {
            return Err(io::Error::other(format!(
                "Recovery conflict: {}",
                path.display()
            )));
        }
        rollback.push((path, old, change));
    }
    for (path, old, change) in rollback {
        // An external editor can write while we validate the remaining files.
        if optional(&path)?.as_deref() != Some(change.replacement.as_bytes()) {
            return Err(io::Error::other(format!("Recovery conflict: {}", path.display())));
        }
        match old {
            Some(bytes) => replace(&path, &bytes)?,
            None => fs::remove_file(&path)?,
        }
    }
    fs::remove_file(marker)
}

// Caller holds WRITER. A single file needs only an atomic rename.
pub(super) fn commit(files: &[(PathBuf, &[u8])]) -> io::Result<()> {
    let Some((first, _)) = files.first() else {
        return Ok(());
    };
    let dir = first
        .parent()
        .ok_or_else(|| io::Error::other("Missing parent"))?;
    if files.len() > 1 {
        let mut seen = std::collections::HashSet::new();
        for (path, _) in files {
            let name = path.file_name().and_then(|v| v.to_str()).unwrap_or_default();
            if path.parent() != Some(dir) || !song_file(name) || !seen.insert(name) {
                return Err(io::Error::other("Invalid or duplicate song bundle path"));
            }
        }
    }
    recover(dir)?;
    let mut pending = Vec::new();
    let mut changes = Vec::new();
    for (path, data) in files {
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .unwrap_or_default();
        let old = optional(path)?;
        if old.as_deref() == Some(*data) {
            continue;
        }
        let tmp = stage(path, data)?;
        if let Some(bytes) = &old {
            backup(path, bytes)?;
        }
        if files.len() > 1 {
            changes.push(Change {
                name: name.into(),
                existed: old.is_some(),
                replacement: std::str::from_utf8(data).map_err(io::Error::other)?.into(),
            });
        }
        pending.push((path, tmp));
    }
    let marker = dir.join(JOURNAL);
    let journaled = pending.len() > 1;
    if journaled {
        replace(&marker, &serde_json::to_vec(&changes)?)?;
    }
    let apply = || -> io::Result<()> {
        for (path, tmp) in &pending {
            fs::rename(&tmp.0, path)?;
        }
        if journaled {
            fs::remove_file(&marker)?;
        }
        Ok(())
    };
    if let Err(err) = apply() {
        if journaled {
            recover(dir)
                .map_err(|rollback| io::Error::other(format!("{err}. Rollback: {rollback}")))?;
        }
        return Err(err);
    }
    Ok(())
}
