use crate::storage::ImageInfo;
use std::time::Duration;

// All resized variants are descending resolution ceilings. After obtaining a
// successful tier above the next ceiling, smaller fallbacks cannot beat it.
// At the exact next ceiling, keep probing because area is the secondary rank.
pub(super) fn variant_is_sufficient(source_tag: &str, idx: usize, edge: u32) -> bool {
    match source_tag {
        "ncm" => idx == 0 || (idx == 1 && edge > 1080) || (idx == 2 && edge > 800),
        "qq" => (idx == 0 && edge >= 800) || edge >= 1200
            || (idx == 2 && edge >= 800) || (idx == 3 && edge >= 500),
        _ => false,
    }
}

pub(super) async fn probe_best_with_deadline<F, Fut>(
    source_tag: &str, variants: Vec<reqwest::Url>, budget: Duration, probe: F,
) -> Option<(reqwest::Url, ImageInfo)>
where
    F: Fn(reqwest::Url) -> Fut,
    Fut: std::future::Future<Output = Option<ImageInfo>>,
{
    let mut best: Option<(reqwest::Url, ImageInfo)> = None;
    // Keep successful earlier probes even if a lower resolution tier stalls.
    let _ = tokio::time::timeout(budget, async {
        for (idx, variant) in variants.into_iter().enumerate() {
            let Some(info) = probe(variant.clone()).await else {
                continue;
            };
            if best.as_ref().is_none_or(|(_, cur)| {
                (info.min_edge(), info.area()) > (cur.min_edge(), cur.area())
            }) {
                best = Some((variant, info));
            }
            if variant_is_sufficient(source_tag, idx, info.min_edge()) {
                break;
            }
        }
    }).await;
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::inspect_image_bytes;

    #[test]
    fn descending_resizes_stop_only_at_sufficient_actual_resolution() {
        assert!(variant_is_sufficient("ncm", 0, 100));
        assert!(variant_is_sufficient("ncm", 1, 1600));
        assert!(variant_is_sufficient("ncm", 1, 1200));
        assert!(!variant_is_sufficient("ncm", 1, 1080));
        assert!(!variant_is_sufficient("ncm", 1, 500));
        assert!(variant_is_sufficient("ncm", 2, 1080));
        assert!(variant_is_sufficient("ncm", 2, 900));
        assert!(!variant_is_sufficient("ncm", 2, 800));
        assert!(variant_is_sufficient("qq", 1, 1200));
        assert!(variant_is_sufficient("qq", 2, 800));
        assert!(!variant_is_sufficient("qq", 2, 200));
    }

    #[tokio::test]
    async fn deadline_keeps_successful_partial_probe() {
        let first = reqwest::Url::parse("https://example.com/first.jpg").unwrap();
        let second = reqwest::Url::parse("https://example.com/slow.jpg").unwrap();
        // A 64x64 legacy PNG header, using real image parser.
        let mut png = vec![0; 29];
        png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        png[8..12].copy_from_slice(&13u32.to_be_bytes());
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&64u32.to_be_bytes());
        png[20..24].copy_from_slice(&64u32.to_be_bytes());
        let info = inspect_image_bytes(&png).unwrap();
        let result = probe_best_with_deadline("qq", vec![first.clone(), second], Duration::from_millis(40), |url| async move {
            if url.path() == "/first.jpg" { Some(info) } else { std::future::pending().await }
        }).await;
        assert_eq!(result, Some((first, info)));
    }

}
