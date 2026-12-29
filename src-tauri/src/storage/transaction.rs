use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

// Serialize only naming and migration decisions, never configuration writes.
pub(super) static ALLOCATOR: Mutex<()> = Mutex::new(());
pub(crate) static WRITER: Mutex<()> = Mutex::new(());

#[cfg(windows)]
fn is_windows_name_surrogate_reparse_point(path: &Path) -> bool {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[repr(C)]
    struct Win32FindDataW {
        file_attributes: u32,
        creation_time: FileTime,
        last_access_time: FileTime,
        last_write_time: FileTime,
        file_size_high: u32,
        file_size_low: u32,
        reserved0: u32,
        reserved1: u32,
        file_name: [u16; 260],
        alternate_file_name: [u16; 14],
    }

    extern "system" {
        fn FindFirstFileW(file_name: *const u16, find_file_data: *mut Win32FindDataW) -> isize;
        fn FindClose(handle: isize) -> i32;
    }

    // `FindFirstFileW` rejects trailing directory separators (except drive roots).
    let raw = path.as_os_str();
    let trimmed_str = raw.to_string_lossy();
    let stripped = trimmed_str.trim_end_matches(['\\', '/']);
    let query: Vec<u16> = if stripped.is_empty() || stripped.ends_with(':') {
        return false;
    } else {
        OsStr::new(stripped).encode_wide().chain(Some(0)).collect()
    };

    unsafe {
        let mut data: Win32FindDataW = std::mem::zeroed();
        let handle = FindFirstFileW(query.as_ptr(), &mut data);
        if handle == -1 {
            return false;
        }
        FindClose(handle);
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
        const IO_REPARSE_TAG_SYMLINK: u32 = 0xA000_000C;
        (data.file_attributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0
            && matches!(
                data.reserved0,
                IO_REPARSE_TAG_SYMLINK | IO_REPARSE_TAG_MOUNT_POINT
            )
    }
}

fn linked(path: &Path, md: &fs::Metadata) -> bool {
    if md.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Only reject actual symlinks & NTFS junctions; allow OneDrive Files On-Demand
        // (`IO_REPARSE_TAG_CLOUD_*`), WOF, and Dedup reparse points.
        if (md.file_attributes() & 0x400) != 0 {
            return is_windows_name_surrogate_reparse_point(path);
        }
        false
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

pub(crate) fn safe_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|md| md.is_dir() && !linked(path, &md))
}

pub(crate) fn ensure_regular(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(md) if md.is_file() && !linked(path, &md) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("{}: {e}", path.display())),
        _ => Err(format!("Not a regular file: {}", path.display())),
    }
}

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
    let (mut f, guard) = loop {
        let id = ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = sibling(path, &format!(".{}.{id}.tmp", std::process::id()));
        match fs::File::create_new(&tmp) {
            Ok(file) => break (file, Temp(tmp)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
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
    ensure_regular(path).map_err(io::Error::other)?;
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
pub(crate) fn recover(dir: &Path) -> io::Result<()> {
    if !safe_dir(dir) {
        return Err(io::Error::other(format!("Unsafe directory: {}", dir.display())));
    }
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
            Some(optional(&sibling(&path, ".bak"))?.ok_or_else(|| io::Error::other("Missing rollback backup"))?)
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
pub(crate) fn commit(files: &[(PathBuf, &[u8])]) -> io::Result<()> {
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

pub(super) fn clean_abandoned_stages(dir: &Path) {
    if !safe_dir(dir) || has_pending(dir) { return; }
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str().and_then(|s| s.strip_suffix(".tmp")) else { continue };
        let mut parts = name.rsplitn(3, '.');
        let Some(_id) = parts.next().and_then(|s| s.parse::<u64>().ok()) else { continue };
        let Some(pid) = parts.next().and_then(|s| s.parse::<u32>().ok()) else { continue };
        if pid == std::process::id() || !parts.next().is_some_and(song_file) { continue; }
        let Ok(md) = fs::symlink_metadata(entry.path()) else { continue };
        let Some(age) = md.modified().ok().and_then(|v| v.elapsed().ok()) else { continue };
        if md.is_file() && !linked(&entry.path(), &md) && age.as_secs() > 7 * 86400 {
            let _ = fs::remove_file(entry.path());
        }
    }
}
