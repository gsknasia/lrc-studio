import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { CachedCoverPayload, PlayerSnapshot } from "../../shared/types";
import { quantizedRgbFingerprint } from "./coverSelection";
import { clearCoverMemoryCache, fetchCoverCandidates, invalidatePendingCoverLookups } from "./coverLookup";
import { decodeImage, sampleImageRgbWithDims, sampleImageRgb, pickVisualCoverCluster } from "./coverSampling";

export { clearCoverMemoryCache } from "./coverLookup";

const EMPTY_COVER_GRACE_MS = 1600;
const NATIVE_HD_EDGE = 1600;

export type CoverNote =
  | "coverSearching"
  | "coverNotFound"
  | "coverMismatch"
  | "coverUnreadable"
  | "coverNotLarger";

export interface CoverInfo {
  src: string;
  sourceLabel: string;
  width: number;
  height: number;
  cached: boolean;
  manual: boolean;
  manualSourceUrl?: string;
  note?: CoverNote;
}

function safeDisplayCover(raw: string): string {
  if (/^data:image\/(?:png|jpeg|jpg|webp|gif|bmp);base64,/i.test(raw)) return raw;
  if (!raw || raw.length > 2048) return "";
  try {
    const url = new URL(raw);
    if (!["http:", "https:"].includes(url.protocol) || url.username || url.password || url.port || url.hash) return "";
    if (url.hostname !== "y.gtimg.cn" && !/^p\d+\.music\.126\.net$/.test(url.hostname)) return "";
    if (!/\.(?:jpe?g|png|webp)$/i.test(url.pathname)) return "";
    url.protocol = "https:";
    return url.href;
  } catch { return ""; }
}
function inferUrlSourceLabel(url: string): string {
  if (!url) return "";
  if (url.startsWith("data:")) return "SMTC";
  if (/^https?:\/\/y\.gtimg\.cn\//i.test(url)) return "QQ Music";
  if (/^https?:\/\/[\w.-]+\.music\.126\.net\//i.test(url)) return "NetEase";
  return "";
}

export function useCoverArt(
  player: PlayerSnapshot | null,
  source: string,
  local: string,
) {
  const primary = safeDisplayCover(player?.thumbnail_data_url ?? "");
  local = safeDisplayCover(local);
  const { title, artist, app_id: appId, connected } = player ?? {};
  // A lyric provider can return a different edition of the same track.
  // Never use its album as evidence for the currently playing release.
  const album = player?.album ?? "";
  const [reloadSeq, setReloadSeq] = useState(0);

  // Ignore playback position updates. Hold the previous valid cover while waiting for the next
  // track's SMTC thumbnail / online artwork so switching tracks cross-fades cleanly with zero flash.
  const recording = useMemo(
    () => ({ source, title, artist, album, appId, connected }),
    [source, title, artist, album, appId, connected],
  );
  const request = useMemo(
    () => ({ primary, local, source, title, artist, album, appId, connected, reloadSeq }),
    [primary, local, source, title, artist, album, appId, connected, reloadSeq],
  );

  interface ResultState {
    request: typeof request;
    url: string;
    sourceLabel: string;
    width: number;
    height: number;
    cached: boolean;
    manual: boolean;
    manualSourceUrl?: string;
    note?: CoverNote;
  }

  const [result, setResult] = useState<ResultState | null>(null);
  const [hint, setHint] = useState<{ recording: typeof recording; url: string } | null>(null);
  const [lastValid, setLastValid] = useState<Omit<ResultState, "request" | "note">>({
    url: "",
    sourceLabel: "",
    width: 0,
    height: 0,
    cached: false,
    manual: false,
  });
  const thumbFpRef = useRef<{ primary: string; fp: string | null }>({ primary: "", fp: null });
  const manualRequest = useRef<typeof request | null>(null);
  // Lives above the search tab so unmounting that tab cannot reset ordering.
  const mutationSequence = useRef(0);
  const recordingRef = useRef(recording);
  useEffect(() => { invalidatePendingCoverLookups(); }, [recording]);
  recordingRef.current = recording;
  const requestRef = useRef(request);
  requestRef.current = request;

  const current = result?.request === request ? result : null;

  const resolveThumbFp = useCallback(async (rawPrimary: string) => {
    if (!rawPrimary) return null;
    if (thumbFpRef.current.primary === rawPrimary) {
      return thumbFpRef.current.fp;
    }
    const pixels = await sampleImageRgb(rawPrimary, false);
    const fp = pixels ? quantizedRgbFingerprint(pixels) || null : null;
    thumbFpRef.current = { primary: rawPrimary, fp };
    return fp;
  }, []);

  useEffect(() => {
    if (!connected) {
      setLastValid({
        url: "",
        sourceLabel: "",
        width: 0,
        height: 0,
        cached: false,
        manual: false,
      });
    }
  }, [connected]);

  useEffect(() => {
    const onGlobalCacheCleared = () => {
      mutationSequence.current++;
      manualRequest.current = null;
      clearCoverMemoryCache();
      setLastValid({
        url: "",
        sourceLabel: "",
        width: 0,
        height: 0,
        cached: false,
        manual: false,
      });
      setReloadSeq((n) => n + 1);
    };
    window.addEventListener("cover-cache-cleared", onGlobalCacheCleared);
    return () => window.removeEventListener("cover-cache-cleared", onGlobalCacheCleared);
  }, []);

  useEffect(() => {
    let cancelled = false;
    const sampling = new AbortController();
    let note: CoverNote | undefined;

    const publish = (
      url: string,
      meta: {
        sourceLabel?: string;
        width?: number;
        height?: number;
        cached?: boolean;
        manual?: boolean;
        manualSourceUrl?: string;
      } = {},
    ) => {
      if (cancelled || requestRef.current !== request || manualRequest.current === request) return;
      const sourceLabel = meta.sourceLabel ?? inferUrlSourceLabel(url);
      const width = meta.width ?? 0;
      const height = meta.height ?? 0;
      const cached = meta.cached ?? false;
      const manual = meta.manual ?? false;
      const manualSourceUrl = meta.manualSourceUrl;
      setResult({
        request,
        url,
        sourceLabel,
        width,
        height,
        cached,
        manual,
        manualSourceUrl,
        note: url === primary || !url ? note : undefined,
      });
      if (url) {
        setLastValid({ url, sourceLabel, width, height, cached, manual, manualSourceUrl });
      }
    };

    if (!connected && !local) {
      publish("");
      return;
    }
    if (!connected) {
      publish(local);
      return;
    }

    const run = async () => {
      // Single-pass decode + 16x16 RGB sample of SMTC cover (avoids decoding `primary` twice
      // and avoids flashing low-res SMTC art before checking the instant local disk cache).
      const sampledPrimary = primary
        ? await sampleImageRgbWithDims(primary, false, 6500, sampling.signal)
        : { w: 0, h: 0, pixels: null };
      if (cancelled) return;
      const dims = { w: sampledPrimary.w, h: sampledPrimary.h };
      const edge = Math.min(dims.w, dims.h);
      const primaryMeta = { sourceLabel: "SMTC", width: dims.w, height: dims.h };
      let refPixels: Uint8ClampedArray | null = sampledPrimary.pixels;
      let thumbFp: string | null = null;
      if (edge > 0 && refPixels) {
        thumbFp = quantizedRgbFingerprint(refPixels) || null;
        thumbFpRef.current = { primary, fp: thumbFp };
      }

      if (!source || !title?.trim() || !artist?.trim() || !appId) {
        publish(edge > 0 ? primary : "", edge > 0 ? primaryMeta : {});
        return;
      }

      // 1. Check local disk cache first (instant, zero API calls; manual picks always win).
      const cached = await invoke<CachedCoverPayload | null>("get_cached_cover", {
        source,
        title,
        artist,
        album: album ?? "",
        thumbFp,
        appId,
      }).catch(() => undefined);
      if (cancelled) return;
      if (cached === undefined) {
        // I/O failure isn't a cache miss: do not bypass manual priority.
        publish(edge > 0 ? primary : "", edge > 0 ? primaryMeta : {});
        return;
      }
      if (cached && (cached.manual || Math.min(cached.width, cached.height) > edge)) {
        publish(cached.data_url, {
          sourceLabel: cached.source_label,
          width: cached.width,
          height: cached.height,
          cached: cached.cached,
          manual: cached.manual,
          manualSourceUrl: cached.source_url ?? undefined,
        });
        return;
      }

      if (edge >= NATIVE_HD_EDGE) {
        publish(primary, primaryMeta);
        return;
      }

      // 2. Cache miss: publish SMTC cover while querying both NetEase & QQ Music concurrently.
      note = "coverSearching";
      if (edge > 0) publish(primary, primaryMeta);
      const candidates = await fetchCoverCandidates(
        source, title, artist, album ?? "", appId, edge > 0,
      );
      if (cancelled) return;
      if (!candidates.length) {
        note = "coverNotFound";
        publish(edge > 0 ? primary : "", edge > 0 ? primaryMeta : {});
        return;
      }

      // 3. Visually verify candidates against the live SMTC thumbnail whenever available.
      let verifiedUrls: string[] = [];
      if (edge > 0) {
        if (!refPixels) {
          refPixels = await sampleImageRgb(primary, false, sampling.signal);
          if (cancelled) return;
          if (refPixels && !thumbFp) {
            thumbFp = quantizedRgbFingerprint(refPixels) || null;
            thumbFpRef.current = { primary, fp: thumbFp };
          }
        }
        const cluster = await pickVisualCoverCluster(refPixels, candidates, sampling.signal);
        if (cancelled) return;
        if (cluster === null) {
          // Pixel sampling failed; only trust independently verified exact matches.
          note = "coverUnreadable";
          const exact = await fetchCoverCandidates(source, title, artist, album ?? "", appId, false);
          if (cancelled) return;
          verifiedUrls = exact.filter((u) => candidates.includes(u));
          if (!verifiedUrls.length) {
            publish(primary, primaryMeta);
            return;
          }
        } else if (!cluster.length) {
          note = "coverMismatch";
          publish(primary, primaryMeta);
          return;
        } else {
          verifiedUrls = cluster;
        }
      } else {
        // Without a live SMTC thumbnail, `resolve_album_cover(..., false)` already enforces
        // strict exact-album or unique-recording gating.
        verifiedUrls = candidates;
      }

      // 4. Download verified sources concurrently in Rust, pick highest resolution, and save to disk.
      const downloaded = await invoke<CachedCoverPayload | null>("download_best_cover", {
        source,
        title,
        artist,
        album: album ?? "",
        appId,
        thumbFp,
        urls: verifiedUrls,
        minEdge: edge,
      }).catch(() => null);
      if (cancelled) return;
      if (downloaded) {
        publish(downloaded.data_url, {
          sourceLabel: downloaded.source_label,
          width: downloaded.width,
          height: downloaded.height,
          cached: downloaded.cached,
          manual: downloaded.manual,
          manualSourceUrl: downloaded.source_url ?? undefined,
        });
      } else {
        note = edge > 0 ? "coverNotLarger" : "coverNotFound";
        publish(edge > 0 ? primary : "", edge > 0 ? primaryMeta : {});
      }
    };

    void run().catch((error) => {
      if (!cancelled) console.warn("Cover lookup failed", error);
    });
    return () => {
      cancelled = true;
      sampling.abort();
    };
  }, [request, primary, local, source, title, artist, album, appId, connected]);

  // A same-release automatic lyric search may finish before or after the dedicated
  // artwork query. Manual lyric changes never publish this event.
  useEffect(() => {
    let active = true;
    const subscription = listen<[string, string, string, string, string]>("auto-cover", ({ payload }) => {
      const [app, track, singer, release, url] = payload;
      const live = recordingRef.current;
      if (active && live.connected && live.album.trim() && app === live.appId && track === live.title && singer === live.artist && release === live.album) {
        const safe = safeDisplayCover(url);
        if (safe) setHint({ recording: live, url: safe });
      }
    });
    return () => {
      active = false;
      void subscription.then((stop) => stop()).catch(console.error);
    };
  }, []);

  useEffect(() => {
    if (hint?.recording !== recording || !current || !source || !title || !artist || !appId) return;
    if (
      current.manual ||
      (current.url &&
        (current.url !== primary ||
          !current.note ||
          current.note === "coverSearching" ||
          current.note === "coverMismatch"))
    ) {
      return;
    }
    let active = true;
    const sampling = new AbortController();
    const image = new Image();
    image.referrerPolicy = "no-referrer";
    const runHint = async () => {
      let edge = 0;
      if (primary) {
        image.src = primary;
        try {
          await decodeImage(image, 4500);
          edge = Math.min(image.naturalWidth, image.naturalHeight);
        } catch {
          edge = 0;
        }
      }
      if (!active || edge >= NATIVE_HD_EDGE) return;
      let hintThumbFp: string | null = null;
      if (edge > 0) {
        const refPixels = await sampleImageRgb(primary, false, sampling.signal);
        if (!active) return;
        hintThumbFp = refPixels ? quantizedRgbFingerprint(refPixels) || null : null;
        const cluster = await pickVisualCoverCluster(refPixels, [hint.url], sampling.signal);
        if (!active) return;
        if (cluster !== null && cluster.length === 0) return;
      }
      const downloaded = await invoke<CachedCoverPayload | null>("download_best_cover", {
        source,
        title,
        artist,
        album: album ?? "",
        appId,
        thumbFp: hintThumbFp,
        urls: [hint.url],
        minEdge: edge,
      }).catch(() => null);
      if (!active || !downloaded || requestRef.current !== request || manualRequest.current === request) return;
      setResult({
        request,
        url: downloaded.data_url,
        sourceLabel: downloaded.source_label,
        width: downloaded.width,
        height: downloaded.height,
        cached: downloaded.cached,
        manual: downloaded.manual,
        manualSourceUrl: downloaded.source_url ?? undefined,
      });
      setLastValid({
        url: downloaded.data_url,
        sourceLabel: downloaded.source_label,
        width: downloaded.width,
        height: downloaded.height,
        cached: downloaded.cached,
        manual: downloaded.manual,
        manualSourceUrl: downloaded.source_url ?? undefined,
      });
    };
    void runHint().catch((error) => {
      if (active) console.warn("Automatic cover fallback failed", error);
    });
    return () => {
      active = false;
      sampling.abort();
      image.removeAttribute("src");
    };
  }, [hint, current, request, primary, source, title, artist, album, appId, recording]);

  // If a track genuinely has no SMTC thumbnail and no online cover, release the held previous
  // cover gracefully after a short grace period instead of flashing a placeholder mid-switch.
  useEffect(() => {
    if (!connected || !lastValid.url || current?.url) return;
    const timer = window.setTimeout(
      () =>
        setLastValid({
          url: "",
          sourceLabel: "",
          width: 0,
          height: 0,
          cached: false,
          manual: false,
        }),
      EMPTY_COVER_GRACE_MS,
    );
    return () => window.clearTimeout(timer);
  }, [connected, request, lastValid.url, Boolean(current?.url)]);

  const applyManualCover = useCallback(
    async (url: string): Promise<CachedCoverPayload> => {
      if (!connected || !source || !title?.trim() || !artist?.trim() || !appId) {
        throw new Error("No active track to bind cover");
      }
      const sequence = ++mutationSequence.current;
      const saved = await invoke<CachedCoverPayload>("apply_manual_cover", {
        source,
        title,
        artist,
        album: album ?? "",
        appId,
        url,
      });
      const latest = requestRef.current;
      if (sequence === mutationSequence.current && recordingRef.current === recording) {
        manualRequest.current = latest;
        setResult({
          request: latest,
          url: saved.data_url,
          sourceLabel: saved.source_label,
          width: saved.width,
          height: saved.height,
          cached: saved.cached,
          manual: saved.manual,
          manualSourceUrl: url,
        });
        setLastValid({
          url: saved.data_url,
          sourceLabel: saved.source_label,
          width: saved.width,
          height: saved.height,
          cached: saved.cached,
          manual: saved.manual,
          manualSourceUrl: url,
        });
      }
      return saved;
    },
    [connected, source, title, artist, album, appId, recording],
  );

  const resetTrackCover = useCallback(async () => {
    if (!connected || !source || !title?.trim() || !artist?.trim()) return;
    const sequence = ++mutationSequence.current;
    const startRec = recordingRef.current;
    const thumbFp = await resolveThumbFp(primary);
    if (sequence !== mutationSequence.current || recordingRef.current !== startRec) return;
    await invoke<boolean>("clear_track_cover_cache", {
      source,
      title,
      artist,
      album: album ?? "",
      thumbFp,
      appId: appId ?? null,
    });
    if (sequence !== mutationSequence.current || recordingRef.current !== startRec) return;
    manualRequest.current = null;
    clearCoverMemoryCache();
    setReloadSeq((n) => n + 1);
  }, [connected, source, title, artist, album, appId, primary, resolveThumbFp]);

  const activeData = current?.url ? current : connected ? lastValid : null;
  const displayedUrl = activeData?.url ?? "";

  const coverInfo: CoverInfo = {
    src: displayedUrl,
    sourceLabel: activeData?.sourceLabel ?? "",
    width: activeData?.width ?? 0,
    height: activeData?.height ?? 0,
    // The held art belongs to the previous recording until the current request settles.
    // Never expose its edit/reset controls as actions on the new playback target.
    cached: current?.url ? current.cached : false,
    manual: current?.url ? current.manual : false,
    manualSourceUrl: current?.url ? current.manualSourceUrl : undefined,
    note: current?.note,
  };

  return {
    coverSrc: displayedUrl,
    coverInfo,
    coverFailed: !displayedUrl && current?.url === "",
    applyManualCover,
    resetTrackCover,
    onCoverError: () => {
      if (displayedUrl === lastValid.url && !current?.url) {
        setLastValid({
          url: "",
          sourceLabel: "",
          width: 0,
          height: 0,
          cached: false,
          manual: false,
        });
        return;
      }
      if (!current) return;
      setLastValid({
        url: "",
        sourceLabel: "",
        width: 0,
        height: 0,
        cached: false,
        manual: false,
      });
      setResult((previous) =>
        previous === current
          ? (() => {
              const fallbackUrl = current.url === primary ? "" : primary;
              return {
                request,
                url: fallbackUrl,
                sourceLabel: fallbackUrl ? "SMTC" : "",
                width: 0,
                height: 0,
                cached: false,
                manual: false,
              };
            })()
          : previous,
      );
    },
  };
}
