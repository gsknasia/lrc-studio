import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useMemo, useState } from "react";
import type { PlayerSnapshot } from "../../shared/types";
import {
  chooseBestVisualCandidate,
  releaseCover,
  rgbMeanAbsoluteError,
  selectCover,
  thumbCoverUrl,
} from "./coverSelection";

const SAMPLE_SIZE = 16;
const EMPTY_COVER_GRACE_MS = 1600;
const MAX_COVER_CACHE = 24;

// Deduplicate in-flight & recent `resolve_album_cover` calls across rapid SMTC snapshots
// (`player-tick` -> `player-meta-updated` -> `song-loaded`) so lookups never restart mid-flight.
const coverLookupCache = new Map<string, Promise<string[]>>();

function fetchCoverCandidates(
  source: string,
  title: string,
  artist: string,
  album: string,
  appId: string,
  hasThumbnail: boolean,
): Promise<string[]> {
  const key = `${hasThumbnail}:${source}\u0000${appId}\u0000${title}\u0000${artist}\u0000${album}`;
  const cached = coverLookupCache.get(key);
  if (cached) return cached;
  const req = invoke<string[]>("resolve_album_cover", {
    source, title, artist, album, appId, hasThumbnail,
  })
    .then((list) => {
      if (!list?.length && coverLookupCache.get(key) === req) coverLookupCache.delete(key);
      return list ?? [];
    })
    .catch(() => {
      if (coverLookupCache.get(key) === req) coverLookupCache.delete(key);
      return [];
    });
  if (coverLookupCache.size >= MAX_COVER_CACHE) {
    const oldest = coverLookupCache.keys().next().value;
    if (oldest !== undefined) coverLookupCache.delete(oldest);
  }
  coverLookupCache.set(key, req);
  return req;
}

async function decodeImage(img: HTMLImageElement, timeout: number) {
  const timer = window.setTimeout(() => img.removeAttribute("src"), timeout);
  try {
    await img.decode();
  } finally {
    window.clearTimeout(timer);
  }
}

async function sampleImageRgb(url: string, cors: boolean): Promise<Uint8ClampedArray | null> {
  const img = new Image();
  if (cors) img.crossOrigin = "anonymous";
  img.referrerPolicy = "no-referrer";
  img.src = url;
  try {
    await decodeImage(img, 3500);
    const w = img.naturalWidth;
    const h = img.naturalHeight;
    if (!w || !h) return null;
    const canvas = document.createElement("canvas");
    canvas.width = SAMPLE_SIZE;
    canvas.height = SAMPLE_SIZE;
    try {
      const ctx = canvas.getContext("2d", { willReadFrequently: true });
      if (!ctx) return null;
      const side = Math.min(w, h);
      const sx = (w - side) * 0.5;
      const sy = (h - side) * 0.5;
      ctx.drawImage(img, sx, sy, side, side, 0, 0, SAMPLE_SIZE, SAMPLE_SIZE);
      return ctx.getImageData(0, 0, SAMPLE_SIZE, SAMPLE_SIZE).data;
    } finally {
      canvas.width = 0;
      canvas.height = 0;
    }
  } catch {
    return null;
  } finally {
    img.removeAttribute("src");
  }
}

async function pickVisualCoverMatch(
  primary: string,
  candidates: string[],
  active: () => boolean,
): Promise<string | null> {
  const refPixels = await sampleImageRgb(primary, false);
  if (!refPixels || !active()) return null;
  const scored = await Promise.all(
    candidates.map(async (url) => {
      const small = thumbCoverUrl(url);
      let pixels = await sampleImageRgb(small, true);
      if (!pixels && active()) {
        const sample = await invoke<string | null>("cover_sample", { url: small }).catch(() => null);
        if (sample && active()) pixels = await sampleImageRgb(sample, false);
      }
      if (!pixels && active() && small !== url) pixels = await sampleImageRgb(url, true);
      if (!pixels || !active()) return { url, mae: Infinity };
      return { url, mae: rgbMeanAbsoluteError(refPixels, pixels) };
    }),
  );
  if (!active()) return "";
  return scored.some(item => Number.isFinite(item.mae)) ? chooseBestVisualCandidate(scored) : null;
}

export function useCoverArt(
  player: PlayerSnapshot | null,
  source: string,
  local: string,
) {
  const primary = player?.thumbnail_data_url ?? "";
  const { title, artist, app_id: appId, connected } = player ?? {};
  // A lyric provider can return a different edition of the same track.
  // Never use its album as evidence for the currently playing release.
  const album = player?.album ?? "";
  // Ignore playback position updates. Hold the previous valid cover while waiting for the next
  // track's SMTC thumbnail / online artwork so switching tracks cross-fades cleanly with zero flash.
  const request = useMemo(() => ({
    primary, local, source, title, artist, album, appId, connected,
  }), [primary, local, source, title, artist, album, appId, connected]);
  type Note = "coverSearching" | "coverNotFound" | "coverMismatch" | "coverUnreadable" | "coverNotLarger";
  const [result, setResult] = useState<{ request: typeof request; url: string; note?: Note } | null>(null);
  const [hint, setHint] = useState<{ request: typeof request; url: string } | null>(null);
  const [lastValidUrl, setLastValidUrl] = useState("");
  const current = result?.request === request ? result : null;

  useEffect(() => {
    if (!connected) {
      setLastValidUrl("");
    }
  }, [connected]);

  useEffect(() => {
    let cancelled = false;
    let pending: HTMLImageElement | undefined;
    let note: Note | undefined;
    const publish = (url: string) => {
      if (cancelled) return;
      setResult({ request, url, note: url === primary ? note : undefined });
      if (url) setLastValidUrl(url);
    };
    if (!connected && !local) {
      publish("");
      return;
    }
    const lookup = async (hasThumbnail: boolean) => {
      if (!connected) return local;
      if (!source || !title?.trim() || !artist?.trim() || !appId) return "";
      note = "coverSearching";
      if (hasThumbnail) publish(primary);
      const candidates = await fetchCoverCandidates(
        source, title, artist, album ?? "", appId, hasThumbnail,
      );
      if (cancelled || !candidates.length) {
        note = "coverNotFound";
        return "";
      }
      const selected = await releaseCover(candidates, Boolean(album?.trim()), hasThumbnail ? primary : "",
        async (image, urls) => {
          const match = await pickVisualCoverMatch(image, urls, () => !cancelled);
          if (match !== null || cancelled) return match ?? "";
          // Missing pixels are not evidence of a different cover. Require an
          // independently verified exact, unique recording before using it.
          note = "coverUnreadable";
          if (urls.length !== 1) return "";
          const exact = await fetchCoverCandidates(source, title, artist, album, appId, false);
          return exact.length === 1 && exact[0] === urls[0] ? exact[0] : "";
        });
      if (selected) note = "coverUnreadable";
      else if (note === "coverSearching") note = "coverMismatch";
      return selected;
    };
    const measure = async (url: string) => {
      if (cancelled) return 0;
      const image = new Image();
      pending = image;
      image.referrerPolicy = "no-referrer";
      image.src = url;
      try {
        await decodeImage(image, 6500);
      } catch {
        return 0;
      } finally {
        pending = undefined;
      }
      if (cancelled) return 0;
      if (url === primary) publish(primary);
      else note = "coverNotLarger";
      return Math.min(image.naturalWidth, image.naturalHeight);
    };

    void selectCover(primary, lookup, measure, () => !cancelled, source)
      .then(publish)
      .catch(error => {
        if (!cancelled) console.warn("Cover lookup failed", error);
      });
    return () => {
      cancelled = true;
      pending?.removeAttribute("src");
    };
  }, [request, primary, local, source, title, artist, album, appId, connected]);

  // A same-release automatic search may finish before or after the dedicated
  // artwork query. Manual lyric changes never publish this event.
  useEffect(() => {
    if (!connected || !album.trim()) return;
    let active = true;
    const subscription = listen<[string, string, string, string, string]>("auto-cover", ({ payload }) => {
      const [app, track, singer, release, url] = payload;
      if (active && app === appId && track === title && singer === artist && release === album) {
        setHint({ request, url });
      }
    });
    return () => {
      active = false;
      void subscription.then(stop => stop()).catch(console.error);
    };
  }, [connected, album, appId, title, artist, request]);

  useEffect(() => {
    if (hint?.request !== request || !current) return;
    if (current.url && (current.url !== primary || current.note !== "coverNotFound")) return;
    let active = true;
    const image = new Image();
    image.referrerPolicy = "no-referrer";
    void selectCover(current.url, async () => hint.url, async url => {
      image.src = url;
      try {
        await decodeImage(image, 6500);
        return Math.min(image.naturalWidth, image.naturalHeight);
      } catch {
        return 0;
      }
    }, () => active, source).then(url => {
      if (!active) return;
      setHint(null);
      if (url && url !== primary) {
        setResult({ request, url });
        setLastValidUrl(url);
      }
    });
    return () => {
      active = false;
      image.removeAttribute("src");
    };
  }, [hint, current, request, primary, source]);

  // If a track genuinely has no SMTC thumbnail and no online cover, release the held previous
  // cover gracefully after a short grace period instead of flashing a placeholder mid-switch.
  useEffect(() => {
    if (!connected || !lastValidUrl || current?.url) return;
    // Even a nonempty SMTC data URL can fail decoding. Never keep stale art indefinitely.
    const timer = window.setTimeout(() => setLastValidUrl(""), EMPTY_COVER_GRACE_MS);
    return () => window.clearTimeout(timer);
  }, [connected, request, lastValidUrl, Boolean(current?.url)]);

  const displayedUrl = current?.url || (connected ? lastValidUrl : "");

  return {
    coverSrc: displayedUrl,
    coverNote: current?.note,
    coverFailed: !displayedUrl && current?.url === "",
    onCoverError: () => {
      if (displayedUrl === lastValidUrl && !current?.url) {
        setLastValidUrl("");
        return;
      }
      if (!current) return;
      setLastValidUrl("");
      setResult(previous => previous === current
        ? { request, url: current.url === primary ? "" : primary }
        : previous);
    },
  };
}
