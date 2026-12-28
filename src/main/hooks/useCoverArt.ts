import { invoke } from "@tauri-apps/api/core";
import { useEffect, useMemo, useState } from "react";
import type { PlayerSnapshot } from "../../shared/types";
import { selectCover } from "./coverSelection";

export function useCoverArt(player: PlayerSnapshot | null, source: string, local: string) {
  const primary = player?.thumbnail_data_url ?? "";
  const { title, artist, album, app_id: appId, connected } = player ?? {};
  // Ignore playback position updates. Never reuse a different track's online result.
  const request = useMemo(() => ({
    primary, local, source, title, artist, album, appId, connected,
  }), [primary, local, source, title, artist, album, appId, connected]);
  const [result, setResult] = useState<{ request: typeof request; url: string } | null>(null);
  const current = result?.request === request ? result : null;

  useEffect(() => {
    let cancelled = false;
    let pending: HTMLImageElement | undefined;
    const publish = (url: string) => {
      if (!cancelled) setResult({ request, url });
    };
    const lookup = async () => {
      if (!connected) return local;
      if (!source || !album?.trim() || !title?.trim() || !artist?.trim()) return "";
      // Let the full SMTC snapshot arrive after a lightweight track change.
      if (!primary) await new Promise(resolve => setTimeout(resolve, 350));
      if (cancelled) return "";
      // Saved lyric metadata may be rebound to another release by manual search.
      try {
        return await invoke<string | null>("resolve_album_cover", {
          source, title, artist, album, appId,
        }) ?? "";
      } catch {
        return "";
      }
    };
    const measure = async (url: string) => {
      if (cancelled) return 0;
      const image = new Image();
      pending = image;
      image.referrerPolicy = "no-referrer";
      image.src = url;
      try {
        await image.decode();
      } catch {
        return 0;
      } finally {
        pending = undefined;
      }
      if (cancelled) return 0;
      if (url === primary) publish(primary);
      return Math.min(image.naturalWidth, image.naturalHeight);
    };

    void selectCover(primary, lookup, measure, () => !cancelled).then(publish);
    return () => {
      cancelled = true;
      pending?.removeAttribute("src");
    };
  }, [request, primary, local, source, title, artist, album, appId, connected]);

  return {
    coverSrc: current?.url ?? "",
    coverFailed: current?.url === "",
    onCoverError: () => {
      if (!current) return;
      setResult(previous => previous === current
        ? { request, url: current.url === primary ? "" : primary }
        : previous);
    },
  };
}
