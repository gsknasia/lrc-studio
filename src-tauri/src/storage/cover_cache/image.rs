use base64::{engine::general_purpose::STANDARD, Engine as _};

pub const MAX_COVER_BYTES: usize = 8 * 1024 * 1024;
const MIN_COVER_EDGE: u32 = 64;
const MAX_COVER_EDGE: u32 = 16384;
const MAX_COVER_PIXELS: u64 = 36_000_000;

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
            (riff_len >= 22 && bytes.len() >= riff_len.saturating_add(8)).then_some(info)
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

pub fn encode_cover_data_url(format: ImageFormat, bytes: &[u8]) -> String {
    format!("data:{};base64,{}", format.mime(), STANDARD.encode(bytes))
}
