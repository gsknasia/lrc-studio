import { invoke } from "@tauri-apps/api/core";
import {
  chooseVisualCoverCluster, rgbMeanAbsoluteError, rgbPearsonCorrelation, thumbCoverUrl,
  type VisualCandidateSample,
} from "./coverSelection";

const SAMPLE_SIZE = 16;

export async function decodeImage(img: HTMLImageElement, timeout: number) {
  const timer = window.setTimeout(() => img.removeAttribute("src"), timeout);
  try {
    await img.decode();
  } finally {
    window.clearTimeout(timer);
  }
}

export async function sampleImageRgbWithDims(
  url: string,
  cors: boolean,
  timeout = 3500,
  signal?: AbortSignal,
): Promise<{ w: number; h: number; pixels: Uint8ClampedArray | null }> {
  const img = new Image();
  if (cors) img.crossOrigin = "anonymous";
  img.referrerPolicy = "no-referrer";
  if (signal?.aborted) return { w: 0, h: 0, pixels: null };
  const abort = () => img.removeAttribute("src");
  signal?.addEventListener("abort", abort, { once: true });
  img.src = url;
  try {
    await decodeImage(img, timeout);
    const w = img.naturalWidth;
    const h = img.naturalHeight;
    if (!w || !h) return { w: 0, h: 0, pixels: null };
    const canvas = document.createElement("canvas");
    canvas.width = SAMPLE_SIZE;
    canvas.height = SAMPLE_SIZE;
    try {
      const ctx = canvas.getContext("2d", { willReadFrequently: true });
      if (!ctx) return { w, h, pixels: null };
      const side = Math.min(w, h);
      const sx = (w - side) * 0.5;
      const sy = (h - side) * 0.5;
      ctx.drawImage(img, sx, sy, side, side, 0, 0, SAMPLE_SIZE, SAMPLE_SIZE);
      return { w, h, pixels: ctx.getImageData(0, 0, SAMPLE_SIZE, SAMPLE_SIZE).data };
    } catch {
      return { w, h, pixels: null };
    } finally {
      canvas.width = 0;
      canvas.height = 0;
    }
  } catch {
    return { w: 0, h: 0, pixels: null };
  } finally {
    signal?.removeEventListener("abort", abort);
    img.removeAttribute("src");
  }
}

export async function sampleImageRgb(url: string, cors: boolean, signal?: AbortSignal): Promise<Uint8ClampedArray | null> {
  const res = await sampleImageRgbWithDims(url, cors, 3500, signal);
  return res.pixels;
}

/**
 * Compares candidate thumbnails against the player's SMTC cover using both RGB MAE and
 * Pearson spatial correlation, grouping visually identical cross-CDN artwork together.
 * Returns:
 * - non-empty `string[]`: winning artwork cluster (may contain both NetEase & QQ URLs)
 * - `[]`: pixel comparison completed and rejected all candidates (mismatch or ambiguous tie)
 * - `null`: pixels could not be sampled (caller may only fall back to strict exact-album matches)
 */
export async function pickVisualCoverCluster(
  refPixels: Uint8ClampedArray | null,
  candidates: string[],
  signal: AbortSignal,
): Promise<string[] | null> {
  const active = () => !signal.aborted;
  if (!refPixels || !active()) return null;
  const sampled = await Promise.all(
    candidates.map(async (url): Promise<VisualCandidateSample | null> => {
      const small = thumbCoverUrl(url);
      let pixels = await sampleImageRgb(small, true, signal);
      if (!pixels && active()) {
        const sample = await invoke<string | null>("cover_sample", { url: small }).catch(() => null);
        if (sample && active()) pixels = await sampleImageRgb(sample, false, signal);
      }
      if (!pixels && active() && small !== url) pixels = await sampleImageRgb(url, true, signal);
      if (!pixels || !active()) return null;
      return {
        url,
        mae: rgbMeanAbsoluteError(refPixels, pixels),
        corr: rgbPearsonCorrelation(refPixels, pixels),
        pixels,
      };
    }),
  );
  if (!active()) return [];
  const valid = sampled.filter(
    (item): item is VisualCandidateSample => item !== null && Number.isFinite(item.mae),
  );
  return valid.length ? chooseVisualCoverCluster(valid) : null;
}
