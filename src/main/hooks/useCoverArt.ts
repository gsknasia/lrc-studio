import { useEffect, useState } from "react";

const MAX_COVER_EDGE = 512;
const DOWNSCALE_DATA_URL_THRESHOLD = 90_000;

/**
 * Resolve cover image URL and automatically downscale oversized SMTC base64 `data:`
 * covers (which can reach 1500x1500–3000x3000 / 10–36MB RGBA decoded) into a compact
 * <=512px revocable `blob:` URL (~30KB, ~1MB RGBA), revoking previous blobs on change/unmount.
 */
export function useCoverArt(rawCoverSrc: string): {
  coverSrc: string;
  coverFailed: boolean;
  onCoverError: () => void;
} {
  const [resolvedSrc, setResolvedSrc] = useState(rawCoverSrc);
  const [coverFailed, setCoverFailed] = useState(false);

  useEffect(() => {
    setCoverFailed(false);

    if (
      !rawCoverSrc ||
      !rawCoverSrc.startsWith("data:") ||
      rawCoverSrc.length < DOWNSCALE_DATA_URL_THRESHOLD
    ) {
      setResolvedSrc(rawCoverSrc);
      return;
    }

    let cancelled = false;
    let createdBlobUrl: string | null = null;
    const img = new Image();

    img.onload = () => {
      if (cancelled) return;
      const w = img.naturalWidth || 0;
      const h = img.naturalHeight || 0;
      if (w <= MAX_COVER_EDGE && h <= MAX_COVER_EDGE) {
        setResolvedSrc(rawCoverSrc);
        return;
      }

      const scale = MAX_COVER_EDGE / Math.max(w, h);
      const tw = Math.max(1, Math.round(w * scale));
      const th = Math.max(1, Math.round(h * scale));
      const canvas = document.createElement("canvas");
      canvas.width = tw;
      canvas.height = th;
      const ctx = canvas.getContext("2d", { alpha: false });
      if (!ctx) {
        setResolvedSrc(rawCoverSrc);
        return;
      }
      ctx.drawImage(img, 0, 0, tw, th);
      canvas.toBlob(
        (blob) => {
          canvas.width = 0;
          canvas.height = 0;
          if (cancelled || !blob) {
            if (!cancelled) setResolvedSrc(rawCoverSrc);
            return;
          }
          createdBlobUrl = URL.createObjectURL(blob);
          setResolvedSrc(createdBlobUrl);
        },
        "image/jpeg",
        0.86,
      );
    };

    img.onerror = () => {
      if (!cancelled) {
        setResolvedSrc(rawCoverSrc);
      }
    };

    img.src = rawCoverSrc;

    return () => {
      cancelled = true;
      img.onload = null;
      img.onerror = null;
      img.src = "";
      if (createdBlobUrl) {
        URL.revokeObjectURL(createdBlobUrl);
      }
    };
  }, [rawCoverSrc]);

  return {
    coverSrc: resolvedSrc,
    coverFailed,
    onCoverError: () => setCoverFailed(true),
  };
}
