use std::sync::OnceLock;
use std::time::Duration;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use reqwest::Client;

pub(super) fn cover_http_client() -> Option<&'static Client> {
    static HTTP: OnceLock<Option<Client>> = OnceLock::new();
    HTTP.get_or_init(|| {
        Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(7))
            .build()
            .ok()
    })
    .as_ref()
}

fn valid_qq_art_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn valid_netease_host(host: &str) -> bool {
    let Some(server) = host
        .strip_suffix(".music.126.net")
        .and_then(|s| s.strip_prefix('p'))
    else {
        return false;
    };
    !server.is_empty() && server.bytes().all(|b| b.is_ascii_digit())
}

fn valid_image_path_ext(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    !lower.contains("..")
        && (lower.ends_with(".jpg")
            || lower.ends_with(".jpeg")
            || lower.ends_with(".png")
            || lower.ends_with(".webp"))
}

// Some CDN responses are displayable in WebView2 but cannot be read by canvas.
// Only accept the two catalog thumbnail formats, never arbitrary image URLs.
fn sample_url(raw: &str) -> Option<reqwest::Url> {
    if raw.len() > 2048 { return None; }
    let url = reqwest::Url::parse(raw).ok()?;
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    if host == "y.gtimg.cn" {
        let id = url
            .path()
            .strip_prefix("/music/photo_new/T002R300x300M000")?
            .strip_suffix(".jpg")?;
        if !valid_qq_art_id(id) || url.query().is_some() {
            return None;
        }
    } else {
        if !valid_netease_host(host) || !valid_image_path_ext(url.path()) {
            return None;
        }
        let query = url.query()?;
        if query.len() > 256 {
            return None;
        }
        let mut saw_param = false;
        for (k, v) in url.query_pairs() {
            if k.eq_ignore_ascii_case("param") {
                if v != "64y64" {
                    return None;
                }
                saw_param = true;
            }
        }
        if !saw_param {
            return None;
        }
    }
    Some(url)
}

fn netease_variant(base: &reqwest::Url, size: Option<u32>) -> Option<reqwest::Url> {
    let mut url = base.clone();
    let _ = url.set_scheme("https");
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| !k.eq_ignore_ascii_case("param"))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    url.set_query(None);
    if !kept.is_empty() || size.is_some() {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in kept {
            pairs.append_pair(&k, &v);
        }
        if let Some(s) = size {
            pairs.append_pair("param", &format!("{s}y{s}"));
        }
    }
    Some(url)
}

/// Validates a catalog cover URL against strict NetEase / QQ CDN allowlists and expands it
/// into a descending-resolution variant ladder.
pub(super) fn allowed_cover_variants(raw: &str) -> Option<(&'static str, Vec<reqwest::Url>)> {
    if raw.len() > 2048 { return None; }
    let url = reqwest::Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    if host == "y.gtimg.cn" {
        if url.query().is_some() {
            return None;
        }
        let stem = url
            .path()
            .strip_prefix("/music/photo_new/T002")?
            .strip_suffix(".jpg")?;
        let (_, id) = stem.split_once("M000")?;
        if !valid_qq_art_id(id) {
            return None;
        }
        let variants = [
            format!("https://y.gtimg.cn/music/photo_new/T002M000{id}.jpg"),
            format!("https://y.gtimg.cn/music/photo_new/T002R1200x1200M000{id}.jpg"),
            format!("https://y.gtimg.cn/music/photo_new/T002R800x800M000{id}.jpg"),
            format!("https://y.gtimg.cn/music/photo_new/T002R500x500M000{id}.jpg"),
            format!("https://y.gtimg.cn/music/photo_new/T002R300x300M000{id}.jpg"),
        ]
        .into_iter()
        .filter_map(|u| reqwest::Url::parse(&u).ok())
        .collect();
        return Some(("qq", variants));
    }
    if valid_netease_host(host) && valid_image_path_ext(url.path()) {
        let variants = [None, Some(1600), Some(1080), Some(800)]
            .into_iter()
            .filter_map(|sz| netease_variant(&url, sz))
            .collect();
        return Some(("ncm", variants));
    }
    None
}

pub(super) async fn download_bounded(
    client: &Client,
    url: reqwest::Url,
    limit: usize,
) -> Option<Vec<u8>> {
    let mut response = client.get(url).send().await.ok()?;
    if !response.status().is_success() || response.content_length().unwrap_or(0) > limit as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > limit {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    Some(bytes)
}

#[tauri::command]
pub async fn cover_sample(url: String) -> Option<String> {
    const LIMIT: usize = 512 * 1024;
    let url = sample_url(&url)?;
    let http = cover_http_client()?;
    let bytes = download_bounded(http, url, LIMIT).await?;
    let mime = if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "image/jpeg"
    } else if bytes.starts_with(&[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]) {
        "image/png"
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        return None;
    };
    Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_catalog_thumbnails_can_be_sampled() {
        assert!(sample_url("https://p2.music.126.net/abc/123.jpg?param=64y64").is_some());
        assert!(sample_url("https://p2.music.126.net/abc/123.png?param=64y64").is_some());
        assert!(sample_url("https://p2.music.126.net/abc/123.jpg?token=xyz&param=64y64").is_some());
        assert!(sample_url("https://y.gtimg.cn/music/photo_new/T002R300x300M000abc.jpg").is_some());
        assert!(sample_url(
            "https://y.gtimg.cn/music/photo_new/T002R300x300M000002k2G8Z0j3wcO_1.jpg"
        )
        .is_some());
        for bad in [
            "https://example.org/abc.jpg?param=64y64",
            "https://p2.music.126.net/abc.jpg?param=1600y1600",
            "https://p2.music.126.net/abc.jpg?token=xyz&param=1600y1600",
            "https://p2.music.126.net/abc.jpg?token=xyz",
            "https://p2.music.126.net.example.org/abc.jpg?param=64y64",
            "http://p2.music.126.net/abc.jpg?param=64y64",
            "https://y.gtimg.cn/other.jpg",
            "https://y.gtimg.cn/music/photo_new/T002R300x300M000../etc.jpg",
        ] {
            assert!(sample_url(bad).is_none(), "should reject {bad}");
        }
    }

    #[test]
    fn allowed_cover_variants_expands_hd_ladders_and_rejects_arbitrary_hosts() {
        let (tag, qq) = allowed_cover_variants(
            "https://y.gtimg.cn/music/photo_new/T002R300x300M000002k2G8Z0j3wcO_1.jpg",
        )
        .unwrap();
        assert_eq!(tag, "qq");
        assert_eq!(
            qq[0].as_str(),
            "https://y.gtimg.cn/music/photo_new/T002M000002k2G8Z0j3wcO_1.jpg"
        );
        assert_eq!(
            qq[1].as_str(),
            "https://y.gtimg.cn/music/photo_new/T002R1200x1200M000002k2G8Z0j3wcO_1.jpg"
        );
        assert_eq!(
            qq[2].as_str(),
            "https://y.gtimg.cn/music/photo_new/T002R800x800M000002k2G8Z0j3wcO_1.jpg"
        );

        let (tag, ncm) =
            allowed_cover_variants("http://p1.music.126.net/abc/123.jpg?param=300y300&token=xyz")
                .unwrap();
        assert_eq!(tag, "ncm");
        assert_eq!(
            ncm[0].as_str(),
            "https://p1.music.126.net/abc/123.jpg?token=xyz"
        );
        assert_eq!(
            ncm[1].as_str(),
            "https://p1.music.126.net/abc/123.jpg?token=xyz&param=1600y1600"
        );

        assert!(allowed_cover_variants("https://evil.example/art.jpg").is_none());
        assert!(allowed_cover_variants("file:///C:/Windows/win.ini").is_none());
    }
}
