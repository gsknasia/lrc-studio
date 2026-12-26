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

// Caller holds WRITER. Prepare every file and backup before replacing any original.
pub(super) fn commit(files: &[(PathBuf, &[u8])]) -> io::Result<()> {
    let mut pending = Vec::new();
    for (path, data) in files {
        let tmp = stage(path, data)?;
        let backup = match fs::read(path) {
            Ok(old) => {
                let bak = sibling(path, ".bak");
                let copy = stage(&bak, &old)?;
                fs::rename(&copy.0, &bak)?;
                Some(bak)
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        pending.push((path, tmp, backup));
    }
    for (i, (path, tmp, _)) in pending.iter().enumerate() {
        if let Err(err) = fs::rename(&tmp.0, path) {
            let mut failures = Vec::new();
            for (dst, _, bak) in pending[..i].iter().rev() {
                let result = match bak {
                    Some(src) => fs::rename(src, dst),
                    None => fs::remove_file(dst),
                };
                if let Err(e) = result {
                    failures.push(format!("{}: {e}", dst.display()));
                }
            }
            return Err(io::Error::new(
                err.kind(),
                format!("{}: {err}, rollback errors: {failures:?}", path.display()),
            ));
        }
    }
    Ok(())
}
