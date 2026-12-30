use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};

use super::transaction::{ensure_regular, safe_dir};
use crate::matching::normalize::{normalize_album_key, normalize_key};

pub const MAX_COVER_BYTES: usize = 8 * 1024 * 1024;
const MIN_COVER_EDGE: u32 = 64;
const MAX_COVER_EDGE: u32 = 16384;
const MAX_COVER_PIXELS: u64 = 36_000_000;
const COVER_INDEX_FILE: &str = "index.json";

/// Dedicated lock for `data/cache/covers/` writes/clears. Never held across network IO
/// and independent from `transaction::WRITER` (lyric bundle writes).
static COVER_CACHE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Jpeg,
    Png,
    Webp,
}

impl ImageFormat {
    pub fn ext(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Webp => "webp",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Jpeg => "image/jpeg",
            Self::Png => "image/png",
            Self::Webp => "image/webp",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageInfo {
    pub format: ImageFormat,
    pub width: u32,
    pub height: u32,
}

impl ImageInfo {
    pub fn min_edge(self) -> u32 {
        self.width.min(self.height)
    }

    pub fn area(self) -> u64 {
        (self.width as u64).saturating_mul(self.height as u64)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct CachedCoverData {
    pub data_url: String,
    pub source_label: String,
    pub width: u32,
    pub height: u32,
    pub cached: bool,
    pub manual: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct CoverCacheStats {
    pub file_count: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct CoverCacheClearResult {
    pub removed_files: u64,
    pub freed_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CoverIndexEntry {
    blob: String,
    source_label: String,
    width: u32,
    height: u32,
    #[serde(default)]
    manual: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source_url: Option<String>,
}

pub fn covers_cache_dir(data_root: &Path) -> PathBuf {
    data_root.join("cache").join("covers")
}

fn safe_cover_cache_hierarchy(data_root: &Path) -> bool {
    let cache_parent = data_root.join("cache");
    let covers_dir = covers_cache_dir(data_root);
    safe_dir(data_root) && safe_dir(&cache_parent) && safe_dir(&covers_dir)
}

fn ensure_safe_cover_cache_dir(data_root: &Path) -> Result<PathBuf, String> {
    if data_root.exists() && !safe_dir(data_root) {
        return Err("Unsafe data root directory".into());
    }
    fs::create_dir_all(data_root).map_err(|e| format!("Failed to create data root: {e}"))?;
    if !safe_dir(data_root) {
        return Err("Unsafe data root directory".into());
    }
    let cache_parent = data_root.join("cache");
    if cache_parent.exists() && !safe_dir(&cache_parent) {
        return Err("Unsafe cache directory".into());
    }
    let dir = covers_cache_dir(data_root);
    if dir.exists() && !safe_dir(&dir) {
        return Err("Unsafe cover cache directory".into());
    }
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create cover cache dir: {e}"))?;
    if !safe_cover_cache_hierarchy(data_root) {
        return Err("Unsafe cover cache directory".into());
    }
    Ok(dir)
}

fn valid_dims(width: u32, height: u32) -> bool {
    (MIN_COVER_EDGE..=MAX_COVER_EDGE).contains(&width)
        && (MIN_COVER_EDGE..=MAX_COVER_EDGE).contains(&height)
        && (width as u64).saturating_mul(height as u64) <= MAX_COVER_PIXELS
}

/// Pure-Rust magic-byte + header dimension parser for JPEG, PNG, and WebP.
/// Rejects truncated, non-image, or implausibly tiny/huge payloads without decoding pixels.
pub fn inspect_image_bytes(bytes: &[u8]) -> Option<ImageInfo> {
    if bytes.is_empty() || bytes.len() > MAX_COVER_BYTES {
        return None;
    }
    if let Some(info) = parse_png(bytes) {
        return Some(info);
    }
    if let Some(info) = parse_webp(bytes) {
        return Some(info);
    }
    parse_jpeg(bytes)
}

/// Stricter complete-file validation used for full network downloads (rejects truncated payloads
/// missing JPEG EOI, PNG IEND, or declared WebP RIFF byte length).
pub fn validate_complete_image_bytes(bytes: &[u8]) -> Option<ImageInfo> {
    let info = inspect_image_bytes(bytes)?;
    match info.format {
        ImageFormat::Jpeg => {
            let tail = &bytes[bytes.len().saturating_sub(64)..];
            tail.windows(2).any(|w| w == [0xff, 0xd9]).then_some(info)
        }
        ImageFormat::Png => {
            let tail = &bytes[bytes.len().saturating_sub(64)..];
            tail.windows(4).any(|w| w == b"IEND").then_some(info)
        }
        ImageFormat::Webp => {
            if bytes.len() < 12 {
                return None;
            }
            let riff_len = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
            (bytes.len() >= riff_len.saturating_add(8)).then_some(info)
        }
    }
}

fn parse_png(bytes: &[u8]) -> Option<ImageInfo> {
    if bytes.len() < 24 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    valid_dims(width, height).then_some(ImageInfo {
        format: ImageFormat::Png,
        width,
        height,
    })
}

fn parse_webp(bytes: &[u8]) -> Option<ImageInfo> {
    if bytes.len() < 30 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    let (width, height) = match &bytes[12..16] {
        b"VP8X" => {
            let w = 1 + (bytes[24] as u32 | ((bytes[25] as u32) << 8) | ((bytes[26] as u32) << 16));
            let h = 1 + (bytes[27] as u32 | ((bytes[28] as u32) << 8) | ((bytes[29] as u32) << 16));
            (w, h)
        }
        b"VP8L" if bytes[20] == 0x2f => {
            let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
            let w = (bits & 0x3fff) + 1;
            let h = ((bits >> 14) & 0x3fff) + 1;
            (w, h)
        }
        b"VP8 " if bytes[23..26] == [0x9d, 0x01, 0x2a] => {
            let w = (u16::from_le_bytes([bytes[26], bytes[27]]) & 0x3fff) as u32;
            let h = (u16::from_le_bytes([bytes[28], bytes[29]]) & 0x3fff) as u32;
            (w, h)
        }
        _ => return None,
    };
    valid_dims(width, height).then_some(ImageInfo {
        format: ImageFormat::Webp,
        width,
        height,
    })
}

fn parse_jpeg(bytes: &[u8]) -> Option<ImageInfo> {
    if bytes.len() < 4 || bytes[0] != 0xff || bytes[1] != 0xd8 {
        return None;
    }
    let mut i = 2usize;
    while i < bytes.len() {
        if bytes[i] != 0xff {
            return None;
        }
        while i < bytes.len() && bytes[i] == 0xff {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xd9 || marker == 0xda {
            return None;
        }
        if marker == 0x00 || marker == 0x01 || (0xd0..=0xd8).contains(&marker) {
            continue;
        }
        if i + 2 > bytes.len() {
            return None;
        }
        let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if seg_len < 2 || i + seg_len > bytes.len() {
            return None;
        }
        if matches!(
            marker,
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf
        ) {
            if seg_len < 7 {
                return None;
            }
            let height = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
            let width = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            return valid_dims(width, height).then_some(ImageInfo {
                format: ImageFormat::Jpeg,
                width,
                height,
            });
        }
        i += seg_len;
    }
    None
}

/// Standard FIPS 180-4 SHA-256 (no external crate required).
fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn is_generic_album_key(al: &str) -> bool {
    al.is_empty()
        || matches!(
            al,
            "unknown"
                | "unknownalbum"
                | "未知专辑"
                | "未知"
                | "single"
                | "ep"
                | "album"
                | "单曲"
                | "精选"
                | "精选集"
                | "合集"
                | "ost"
                | "soundtrack"
                | "originalsoundtrack"
        )
}

/// Computes a safe 32-char lowercase hex lookup key deduplicated per album release:
/// - When both a non-generic album name AND an SMTC thumbnail fingerprint are present, keys by
///   `(album, thumb_fp)` WITHOUT artist so multi-artist anime/compilation albums (e.g. `超かぐや姫！`,
///   `NX WIRED`) hit the same cache entry across all tracks & character singers while still
///   separating unrelated albums that happen to share a title!
/// - When SMTC omits `album` (or uses a generic placeholder), keys by `(primary_artist, thumb_fp)`.
/// - On disk, image payloads themselves are ALSO content-addressed (`img_<sha256>.<ext>`), so
///   identical cover images can NEVER be duplicated on disk even across different keys.
pub fn cover_cache_id(
    source: &str,
    title: &str,
    artist: &str,
    album: &str,
    thumb_fp: Option<&str>,
) -> String {
    let s = source.trim().to_ascii_lowercase();
    let t = {
        let k = normalize_key(title);
        if k.is_empty() {
            title.trim().to_lowercase()
        } else {
            k
        }
    };
    let primary_artist = crate::matching::artist::extract_artist_tokens(artist, title)
        .into_iter()
        .map(|tok| normalize_key(&tok))
        .find(|k| !k.is_empty())
        .unwrap_or_else(|| {
            let k = normalize_key(artist);
            if k.is_empty() {
                artist.trim().to_lowercase()
            } else {
                k
            }
        });
    let al = {
        let k = normalize_album_key(album);
        if k.is_empty() && !album.trim().is_empty() {
            album.trim().to_lowercase()
        } else {
            k
        }
    };
    let clean_fp = thumb_fp.map(str::trim).filter(|fp| !fp.is_empty());
    let payload = if !is_generic_album_key(&al) {
        if let Some(fp) = clean_fp {
            format!("v4|alfp|{:?}", (al.as_str(), fp))
        } else {
            format!("v4|al|{:?}", (primary_artist.as_str(), al.as_str()))
        }
    } else if let Some(fp) = clean_fp {
        format!("v4|fp|{:?}", (primary_artist.as_str(), t.as_str(), fp))
    } else {
        format!(
            "v4|tr|{:?}",
            (s.as_str(), t.as_str(), primary_artist.as_str(), "nothumb")
        )
    };
    let digest = sha256(payload.as_bytes());
    hex::encode(&digest[..16])
}

/// Stable player scope for manual cover bindings so switching `preferred_lyric_source`
/// (e.g. for Apple Music) never invalidates previously chosen manual covers.
pub fn canonical_cover_player_scope(app_id: Option<&str>, fallback_source: &str) -> String {
    if let Some(raw) = app_id.map(str::trim).filter(|s| !s.is_empty()) {
        let lower = raw.to_ascii_lowercase();
        if lower.contains("qqmusic") {
            return "qqmusic".to_string();
        }
        if lower.contains("cloudmusic") || lower.contains("netease") {
            return "netease".to_string();
        }
        if lower.contains("applemusic") || lower.contains("appleinc.applemusic") {
            return "applemusic".to_string();
        }
        return lower;
    }
    fallback_source.trim().to_ascii_lowercase()
}

fn is_valid_cache_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_valid_blob_filename(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("img_") else {
        return false;
    };
    let Some((hash, ext)) = rest.split_once('.') else {
        return false;
    };
    is_valid_cache_id(hash) && matches!(ext, "jpg" | "png" | "webp")
}

fn source_label_for_tag(tag: &str) -> Option<&'static str> {
    match tag {
        "ncm" => Some("NetEase"),
        "qq" => Some("QQ Music"),
        _ => None,
    }
}

pub fn encode_cover_data_url(format: ImageFormat, bytes: &[u8]) -> String {
    format!("data:{};base64,{}", format.mime(), STANDARD.encode(bytes))
}

fn atomic_stage_and_rename(dir: &Path, target_name: &str, bytes: &[u8]) -> Result<(), String> {
    let target = dir.join(target_name);
    ensure_regular(&target)?;
    static TMP_ID: AtomicU64 = AtomicU64::new(0);
    let (mut file, tmp_path) = loop {
        let seq = TMP_ID.fetch_add(1, Ordering::Relaxed);
        let candidate = dir.join(format!(".cover.{}.{seq}.tmp", std::process::id()));
        match fs::File::create_new(&candidate) {
            Ok(f) => break (f, candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Failed to stage cover cache file: {e}")),
        }
    };
    if let Err(err) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to write cover cache file: {err}"));
    }
    drop(file);
    if let Err(err) = fs::rename(&tmp_path, &target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to commit cover cache file: {err}"));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlobReadError {
    MissingOrCorrupt,
    TransientIo,
}

fn load_index_locked(dir: &Path) -> Result<BTreeMap<String, CoverIndexEntry>, String> {
    let path = dir.join(COVER_INDEX_FILE);
    ensure_regular(&path)?;
    match fs::read_to_string(&path) {
        Ok(s) => match serde_json::from_str::<BTreeMap<String, CoverIndexEntry>>(&s) {
            Ok(map) => Ok(map),
            Err(parse_err) => {
                // Quarantine corrupt index instead of silently wiping user mappings & orphaning blobs.
                let stamp = chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default();
                let dest = dir.join(format!("{COVER_INDEX_FILE}.corrupt-{stamp}"));
                if dest.try_exists().map_err(|e| e.to_string())? {
                    return Err(format!(
                        "Cover cache index is corrupt ({parse_err}) and quarantine path already exists"
                    ));
                }
                fs::rename(&path, &dest).map_err(|e| {
                    format!("Cover cache index is corrupt ({parse_err}) and could not be quarantined: {e}")
                })?;
                eprintln!(
                    "Quarantined corrupt cover cache index to {} ({parse_err})",
                    dest.display()
                );
                Ok(BTreeMap::new())
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(format!("Failed to read cover cache index: {e}")),
    }
}

fn save_index_locked(dir: &Path, index: &BTreeMap<String, CoverIndexEntry>) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(index).map_err(|e| e.to_string())?;
    atomic_stage_and_rename(dir, COVER_INDEX_FILE, &json)
}

fn blob_matches_content_hash(blob_name: &str, bytes: &[u8]) -> bool {
    let Some(rest) = blob_name.strip_prefix("img_") else {
        return false;
    };
    let Some((expected_hash, _)) = rest.split_once('.') else {
        return false;
    };
    expected_hash.len() == 32 && hex::encode(&sha256(bytes)[..16]) == expected_hash
}

fn read_blob_locked(dir: &Path, entry: &CoverIndexEntry) -> Result<CachedCoverData, BlobReadError> {
    if !is_valid_blob_filename(&entry.blob) {
        return Err(BlobReadError::MissingOrCorrupt);
    }
    let path = dir.join(&entry.blob);
    let meta = match fs::symlink_metadata(&path) {
        Ok(md) => md,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(BlobReadError::MissingOrCorrupt);
        }
        Err(_) => return Err(BlobReadError::TransientIo),
    };
    if ensure_regular(&path).is_err() {
        return Err(BlobReadError::MissingOrCorrupt);
    }
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_COVER_BYTES as u64 {
        let _ = fs::remove_file(&path);
        return Err(BlobReadError::MissingOrCorrupt);
    }
    let bytes = match fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(BlobReadError::MissingOrCorrupt);
        }
        Err(_) => return Err(BlobReadError::TransientIo),
    };
    if !blob_matches_content_hash(&entry.blob, &bytes) {
        let _ = fs::remove_file(&path);
        return Err(BlobReadError::MissingOrCorrupt);
    }
    let Some(info) = inspect_image_bytes(&bytes) else {
        let _ = fs::remove_file(&path);
        return Err(BlobReadError::MissingOrCorrupt);
    };
    Ok(CachedCoverData {
        data_url: encode_cover_data_url(info.format, &bytes),
        source_label: entry.source_label.clone(),
        width: info.width,
        height: info.height,
        cached: true,
        manual: entry.manual,
        source_url: entry.source_url.clone(),
    })
}

fn gc_blob_if_unreferenced_locked(
    dir: &Path,
    index: &BTreeMap<String, CoverIndexEntry>,
    blob_name: &str,
) {
    if !is_valid_blob_filename(blob_name) {
        return;
    }
    if index.values().any(|e| e.blob == blob_name) {
        return;
    }
    let path = dir.join(blob_name);
    if ensure_regular(&path).is_ok() {
        let _ = fs::remove_file(&path);
    }
}

pub fn read_cached_cover(data_root: &Path, id: &str) -> Option<CachedCoverData> {
    if !is_valid_cache_id(id) {
        return None;
    }
    let dir = covers_cache_dir(data_root);
    let _guard = COVER_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !safe_cover_cache_hierarchy(data_root) {
        return None;
    }
    let Ok(mut index) = load_index_locked(&dir) else {
        return None;
    };
    if let Some(entry) = index.get(id).cloned() {
        match read_blob_locked(&dir, &entry) {
            Ok(data) => return Some(data),
            Err(BlobReadError::TransientIo) => return None,
            Err(BlobReadError::MissingOrCorrupt) => {
                // Self-heal dangling index entry ONLY when blob is definitively missing or corrupt.
                index.remove(id);
                let _ = save_index_locked(&dir, &index);
            }
        }
    }
    None
}

// Manual choices belong to a recording, independent of late or re-encoded SMTC images.
pub fn manual_cover_id(source: &str, title: &str, artist: &str, album: &str) -> String {
    let fields = [source, title, artist, album].map(|value| value.trim().to_lowercase());
    let payload = format!("manual-v1|{fields:?}");
    hex::encode(&sha256(payload.as_bytes())[..16])
}

pub fn read_track_cover(root: &Path, manual_id: &str, auto_id: &str) -> Option<CachedCoverData> {
    read_cached_cover(root, manual_id).or_else(|| read_cached_cover(root, auto_id))
}

pub fn write_cached_cover(
    data_root: &Path,
    id: &str,
    source_tag: &str,
    bytes: &[u8],
    manual: bool,
) -> Result<CachedCoverData, String> {
    write_cached_cover_with_options(data_root, id, source_tag, bytes, manual, None, &[])
}

pub fn write_cached_cover_with_options(
    data_root: &Path,
    id: &str,
    source_tag: &str,
    bytes: &[u8],
    manual: bool,
    source_url: Option<&str>,
    protect_manual_ids: &[&str],
) -> Result<CachedCoverData, String> {
    if !is_valid_cache_id(id) {
        return Err("Invalid cover cache ID".into());
    }
    let source_label = source_label_for_tag(source_tag).ok_or("Invalid cover source tag")?;
    let info = inspect_image_bytes(bytes).ok_or("Invalid or unsupported cover image")?;
    let content_hash = hex::encode(&sha256(bytes)[..16]);
    let blob_name = format!("img_{content_hash}.{}", info.format.ext());
    let clean_source_url = source_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    {
        let _guard = COVER_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = ensure_safe_cover_cache_dir(data_root)?;
        let mut index = load_index_locked(&dir)?;

        // Never allow an automatic fetch to overwrite a user's manually selected cover
        // (checks both the target key and any separate manual binding keys).
        if !manual {
            for check_id in std::iter::once(id).chain(protect_manual_ids.iter().copied()) {
                if let Some(existing) = index.get(check_id).filter(|e| e.manual).cloned() {
                    if let Ok(data) = read_blob_locked(&dir, &existing) {
                        return Ok(data);
                    }
                }
            }
        }

        // Content-addressed blob write: verify exact bytes/hash on disk before reusing so
        // corrupted blobs with identical file length self-heal on re-download.
        let blob_path = dir.join(&blob_name);
        let already_valid = ensure_regular(&blob_path).is_ok()
            && fs::symlink_metadata(&blob_path)
                .is_ok_and(|md| md.is_file() && md.len() == bytes.len() as u64)
            && fs::read(&blob_path).ok().as_deref() == Some(bytes);
        let already_referenced = index.values().any(|e| e.blob == blob_name);
        if !already_valid {
            atomic_stage_and_rename(&dir, &blob_name, bytes)?;
        }

        let prev_entry = index.get(id).cloned();
        let prev_blob = prev_entry.as_ref().map(|e| e.blob.clone());
        index.insert(
            id.to_string(),
            CoverIndexEntry {
                blob: blob_name.clone(),
                source_label: source_label.to_string(),
                width: info.width,
                height: info.height,
                manual,
                source_url: clean_source_url.clone(),
            },
        );
        if let Err(err) = save_index_locked(&dir, &index) {
            if !already_valid && !already_referenced {
                let _ = fs::remove_file(&blob_path);
            }
            return Err(err);
        }

        if let Some(old_blob) = prev_blob.filter(|old| old != &blob_name) {
            gc_blob_if_unreferenced_locked(&dir, &index, &old_blob);
        }
    }

    Ok(CachedCoverData {
        data_url: encode_cover_data_url(info.format, bytes),
        source_label: source_label.to_string(),
        width: info.width,
        height: info.height,
        cached: true,
        manual,
        source_url: clean_source_url,
    })
}

pub fn remove_cached_cover(data_root: &Path, id: &str) -> Result<bool, String> {
    if !is_valid_cache_id(id) {
        return Ok(false);
    }
    let dir = covers_cache_dir(data_root);
    let _guard = COVER_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !dir.exists() {
        return Ok(false);
    }
    if !safe_cover_cache_hierarchy(data_root) {
        return Err("Unsafe cover cache directory".into());
    }
    let mut index = load_index_locked(&dir)?;
    let removed = index.remove(id);
    if let Some(entry) = removed {
        save_index_locked(&dir, &index)?;
        gc_blob_if_unreferenced_locked(&dir, &index, &entry.blob);
        return Ok(true);
    }
    Ok(false)
}

fn is_cache_image_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".jpg") || lower.ends_with(".png") || lower.ends_with(".webp")
}

pub fn get_cover_cache_stats(data_root: &Path) -> CoverCacheStats {
    let dir = covers_cache_dir(data_root);
    let _guard = COVER_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !safe_cover_cache_hierarchy(data_root) {
        return CoverCacheStats::default();
    }
    let Ok(entries) = fs::read_dir(&dir) else {
        return CoverCacheStats::default();
    };
    let mut stats = CoverCacheStats::default();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || !is_cache_image_filename(&name) {
            continue;
        }
        if ensure_regular(&path).is_err() {
            continue;
        }
        if let Ok(md) = fs::symlink_metadata(&path) {
            if md.is_file() {
                stats.file_count += 1;
                stats.total_bytes = stats.total_bytes.saturating_add(md.len());
            }
        }
    }
    stats
}

pub fn clear_cover_cache(data_root: &Path) -> Result<CoverCacheClearResult, String> {
    let dir = covers_cache_dir(data_root);
    let _guard = COVER_CACHE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !dir.exists() {
        return Ok(CoverCacheClearResult::default());
    }
    if !safe_cover_cache_hierarchy(data_root) {
        return Err("Unsafe cover cache directory".into());
    }
    let entries = fs::read_dir(&dir).map_err(|e| format!("Failed to read cover cache dir: {e}"))?;
    let mut res = CoverCacheClearResult::default();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let is_img = is_cache_image_filename(&name);
        let is_housekeeping = name == COVER_INDEX_FILE || name.ends_with(".tmp");
        if !is_img && !is_housekeeping {
            continue;
        }
        if ensure_regular(&path).is_err() {
            continue;
        }
        let Ok(md) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !md.is_file() {
            continue;
        }
        let len = md.len();
        if fs::remove_file(&path).is_ok() && is_img && !name.starts_with('.') {
            res.removed_files += 1;
            res.freed_bytes = res.freed_bytes.saturating_add(len);
        }
    }
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_png(width: u32, height: u32) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        v.extend_from_slice(&13u32.to_be_bytes());
        v.extend_from_slice(b"IHDR");
        v.extend_from_slice(&width.to_be_bytes());
        v.extend_from_slice(&height.to_be_bytes());
        v.extend_from_slice(&[8, 2, 0, 0, 0]);
        v
    }

    fn make_jpeg(width: u16, height: u16) -> Vec<u8> {
        let mut v = vec![0xff, 0xd8];
        v.extend_from_slice(&[0xff, 0xe0, 0x00, 0x10]);
        v.extend_from_slice(&[0u8; 14]);
        v.extend_from_slice(&[0xff, 0xc0, 0x00, 0x0b, 0x08]);
        v.extend_from_slice(&height.to_be_bytes());
        v.extend_from_slice(&width.to_be_bytes());
        v.extend_from_slice(&[1, 1, 0x11, 0]);
        v.extend_from_slice(&[0xff, 0xd9]);
        v
    }

    fn make_webp_vp8x(width: u32, height: u32) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&22u32.to_le_bytes());
        v.extend_from_slice(b"WEBP");
        v.extend_from_slice(b"VP8X");
        v.extend_from_slice(&10u32.to_le_bytes());
        v.extend_from_slice(&[0u8; 4]);
        let w = width - 1;
        let h = height - 1;
        v.push((w & 0xff) as u8);
        v.push(((w >> 8) & 0xff) as u8);
        v.push(((w >> 16) & 0xff) as u8);
        v.push((h & 0xff) as u8);
        v.push(((h >> 8) & 0xff) as u8);
        v.push(((h >> 16) & 0xff) as u8);
        v
    }

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            hex::encode(sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex::encode(sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn inspect_image_bytes_parses_jpeg_png_and_webp() {
        assert_eq!(
            inspect_image_bytes(&make_jpeg(1600, 1600)),
            Some(ImageInfo {
                format: ImageFormat::Jpeg,
                width: 1600,
                height: 1600
            })
        );
        assert_eq!(
            inspect_image_bytes(&make_png(1200, 1200)),
            Some(ImageInfo {
                format: ImageFormat::Png,
                width: 1200,
                height: 1200
            })
        );
        assert_eq!(
            inspect_image_bytes(&make_webp_vp8x(800, 800)),
            Some(ImageInfo {
                format: ImageFormat::Webp,
                width: 800,
                height: 800
            })
        );
        assert_eq!(inspect_image_bytes(&make_png(16, 16)), None);
        assert_eq!(inspect_image_bytes(b"<html>not an image</html>"), None);
    }

    #[test]
    fn manual_binding_survives_thumbnail_changes_and_reset_restores_auto() {
        let base = std::env::temp_dir().join(format!("lrc_manual_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let manual = manual_cover_id("netease", "Song", "Artist", "");
        assert_ne!(manual, manual_cover_id("netease", "Other", "Artist", ""));
        assert_ne!(manual, manual_cover_id("netease", "Song", "Artist", "Live"));
        write_cached_cover(&base, &manual, "qq", &make_jpeg(800, 800), true).unwrap();
        for fp in [None, Some("first"), Some("changed")] {
            let auto = cover_cache_id("netease", "Song", "Artist", "", fp);
            write_cached_cover(&base, &auto, "ncm", &make_png(900, 900), false).unwrap();
            assert!(read_track_cover(&base, &manual, &auto).unwrap().manual);
        }
        remove_cached_cover(&base, &manual).unwrap();
        let auto = cover_cache_id("netease", "Song", "Artist", "", Some("changed"));
        assert!(!read_track_cover(&base, &manual, &auto).unwrap().manual);
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn cover_cache_roundtrip_content_dedup_manual_priority_and_clear() {
        let base = std::env::temp_dir().join(format!(
            "lrcstudio_cover_cache_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let id1 = cover_cache_id("qqmusic", "夜に駆ける", "YOASOBI", "THE BOOK", Some("fp1"));
        let id2 = cover_cache_id("netease", "夜に駆ける", "YOASOBI", "", Some("fp1"));
        assert!(read_cached_cover(&base, &id1).is_none());
        assert_eq!(get_cover_cache_stats(&base).file_count, 0);

        let qq_img = make_jpeg(800, 800);
        let written_qq = write_cached_cover(&base, &id1, "qq", &qq_img, false).unwrap();
        assert_eq!(written_qq.source_label, "QQ Music");
        assert_eq!(written_qq.width, 800);
        assert!(!written_qq.manual);
        assert_eq!(get_cover_cache_stats(&base).file_count, 1);

        // Upgrading id1 to NetEase garbage-collects the unreferenced QQ blob cleanly.
        let ncm_img = make_png(1600, 1600);
        let written_ncm = write_cached_cover(&base, &id1, "ncm", &ncm_img, false).unwrap();
        assert_eq!(written_ncm.source_label, "NetEase");
        assert_eq!(written_ncm.width, 1600);
        assert_eq!(get_cover_cache_stats(&base).file_count, 1);

        // Writing the EXACT SAME image bytes under a DIFFERENT cache key deduplicates to 1 blob on disk!
        write_cached_cover(&base, &id2, "ncm", &ncm_img, false).unwrap();
        let stats = get_cover_cache_stats(&base);
        assert_eq!(stats.file_count, 1);
        assert_eq!(stats.total_bytes, ncm_img.len() as u64);

        // Removing id2 must NOT delete the shared blob still referenced by id1.
        assert!(remove_cached_cover(&base, &id2).unwrap());
        assert_eq!(get_cover_cache_stats(&base).file_count, 1);
        assert!(read_cached_cover(&base, &id1).is_some());

        // Manual cover wins and cannot be overwritten by a subsequent automatic write.
        let manual_img = make_jpeg(1000, 1000);
        let written_manual = write_cached_cover(&base, &id1, "qq", &manual_img, true).unwrap();
        assert!(written_manual.manual);
        assert_eq!(written_manual.width, 1000);
        let auto_attempt = write_cached_cover(&base, &id1, "ncm", &ncm_img, false).unwrap();
        assert!(auto_attempt.manual);
        assert_eq!(auto_attempt.source_label, "QQ Music");
        assert_eq!(auto_attempt.width, 1000);
        assert_eq!(get_cover_cache_stats(&base).file_count, 1);

        let cleared = clear_cover_cache(&base).unwrap();
        assert_eq!(cleared.removed_files, 1);
        assert_eq!(cleared.freed_bytes, manual_img.len() as u64);
        assert_eq!(get_cover_cache_stats(&base).file_count, 0);
        assert_eq!(get_cover_cache_stats(&base).total_bytes, 0);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn cache_key_deduplicates_multi_artist_compilation_albums_and_separates_distinct_art() {
        // Different character singers on the same anime compilation album (`超かぐや姫！`)
        // with the same SMTC cover art share ONE cache key -> instant hit, 0 API calls!
        let va1 = cover_cache_id(
            "qqmusic",
            "Track 1",
            "声優A",
            "超かぐや姫！",
            Some("kaguya_fp"),
        );
        let va2 = cover_cache_id(
            "qqmusic",
            "ray (超かぐや姫！ Version)",
            "夏吉ゆうこ / 早見沙織",
            "超かぐや姫！",
            Some("kaguya_fp"),
        );
        assert_eq!(va1, va2);

        // Two unrelated albums sharing a common title ("LOVE") stay separated by thumbnail fp.
        let love1 = cover_cache_id("qqmusic", "A", "Artist 1", "LOVE", Some("fp_love_1"));
        let love2 = cover_cache_id("qqmusic", "B", "Artist 2", "LOVE", Some("fp_love_2"));
        assert_ne!(love1, love2);

        // Release suffix normalization matches `- Single` with bare album name.
        let a1 = cover_cache_id("qqmusic", "Show", "Ado", "Show - Single", Some("fp_show"));
        let a2 = cover_cache_id("qqmusic", "Show", "Ado", "Show", Some("fp_show"));
        assert_eq!(a1, a2);

        // M9: albumless tracks by the same artist stay separated by title even on matching flat fp.
        let s1 = cover_cache_id("netease", "Track A", "Ado", "", Some("flat_fp"));
        let s2 = cover_cache_id("netease", "Track B", "Ado", "", Some("flat_fp"));
        assert_ne!(s1, s2);

        // M9: Apple Music player scope is independent of preferred lyric source.
        assert_eq!(
            canonical_cover_player_scope(Some("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"), "netease"),
            canonical_cover_player_scope(Some("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App"), "qqmusic")
        );
    }

    #[test]
    fn corrupt_index_is_quarantined_and_manual_source_url_and_protection_work() {
        let base = std::env::temp_dir().join(format!(
            "lrcstudio_cover_corrupt_test_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        let _ = fs::remove_dir_all(&base);
        let dir = covers_cache_dir(&base);
        fs::create_dir_all(&dir).unwrap();

        // H5: corrupt index.json is quarantined instead of silently overwritten.
        fs::write(dir.join(COVER_INDEX_FILE), b"{broken json").unwrap();
        let manual_id = manual_cover_id("applemusic", "Show", "Ado", "Show");
        let auto_id = cover_cache_id("netease", "Show", "Ado", "Show", Some("fp1"));
        let qq_img = make_jpeg(800, 800);
        let ncm_img = make_jpeg(1600, 1600);
        let src_url = "https://y.gtimg.cn/music/photo_new/T002R300x300M000abc.jpg";

        let saved_manual = write_cached_cover_with_options(
            &base,
            &manual_id,
            "qq",
            &qq_img,
            true,
            Some(src_url),
            &[],
        )
        .unwrap();
        assert_eq!(saved_manual.source_url.as_deref(), Some(src_url));
        let quarantined = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("index.json.corrupt-"));
        assert!(quarantined, "corrupt index.json must be preserved as backup");

        // M4: source_url survives disk roundtrip.
        let reloaded = read_cached_cover(&base, &manual_id).unwrap();
        assert_eq!(reloaded.source_url.as_deref(), Some(src_url));
        assert!(reloaded.manual);

        // M3: automatic write under a separate `auto_id` respects `protect_manual_ids`.
        let auto_res = write_cached_cover_with_options(
            &base,
            &auto_id,
            "ncm",
            &ncm_img,
            false,
            None,
            &[manual_id.as_str()],
        )
        .unwrap();
        assert!(auto_res.manual);
        assert_eq!(auto_res.source_url.as_deref(), Some(src_url));
        assert!(read_cached_cover(&base, &auto_id).is_none());

        // Low #2: complete-file validation rejects truncated JPEG/PNG/WebP payloads.
        let mut complete_png = make_png(800, 800);
        assert!(validate_complete_image_bytes(&complete_png).is_none());
        complete_png.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0, 0, 0, 0]);
        assert!(validate_complete_image_bytes(&complete_png).is_some());

        let trunc_jpg = &qq_img[..qq_img.len() - 2];
        assert!(inspect_image_bytes(trunc_jpg).is_some());
        assert!(validate_complete_image_bytes(trunc_jpg).is_none());
        assert!(validate_complete_image_bytes(&qq_img).is_some());

        let webp = make_webp_vp8x(800, 800);
        assert!(validate_complete_image_bytes(&webp).is_some());
        assert!(validate_complete_image_bytes(&webp[..webp.len() - 1]).is_none());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn corrupted_blob_with_same_length_self_heals_on_read_and_rewrite_and_caps_pixel_area() {
        // Audit M5: pixel-area cap rejects 16384x16384 RGBA bomb (~1 GiB decoded).
        let huge_png = make_png(16384, 16384);
        assert!(inspect_image_bytes(&huge_png).is_none());

        let base = std::env::temp_dir().join(format!(
            "lrcstudio_cover_m5_test_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        let _ = fs::remove_dir_all(&base);

        let mut good_png = make_png(64, 64);
        good_png.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0, 0, 0, 0]);
        let manual_id = manual_cover_id("netease", "Track", "Artist", "Album");
        let saved = write_cached_cover(&base, &manual_id, "ncm", &good_png, true).unwrap();
        assert_eq!(saved.width, 64);

        // Corrupt the trailing IEND bytes WITHOUT changing file length or IHDR.
        let dir = covers_cache_dir(&base);
        let idx_raw = fs::read_to_string(dir.join(COVER_INDEX_FILE)).unwrap();
        let idx: BTreeMap<String, CoverIndexEntry> = serde_json::from_str(&idx_raw).unwrap();
        let blob_path = dir.join(&idx[&manual_id].blob);
        let mut corrupt = good_png.clone();
        let n = corrupt.len();
        corrupt[n - 8..n - 4].copy_from_slice(b"XXXX");
        assert_eq!(corrupt.len(), good_png.len());
        fs::write(&blob_path, &corrupt).unwrap();

        // Reading detects SHA-256 mismatch, deletes corrupt blob, and clears dangling index entry.
        assert!(read_cached_cover(&base, &manual_id).is_none());
        assert!(!blob_path.exists());

        // Even if corrupted blob exists on disk right before a re-write of the exact good bytes,
        // byte verification refuses to reuse it and overwrites with the healthy image.
        fs::write(&blob_path, &corrupt).unwrap();
        let healed = write_cached_cover(&base, &manual_id, "ncm", &good_png, true).unwrap();
        assert_eq!(healed.width, 64);
        assert_eq!(fs::read(&blob_path).unwrap(), good_png);
        assert!(read_cached_cover(&base, &manual_id).is_some());

        let _ = fs::remove_dir_all(&base);
    }
}
