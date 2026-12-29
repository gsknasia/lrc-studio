import { useCallback, useEffect, useRef, useState, type SetStateAction } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { SongMeta } from "../shared/types";

export function useLocalLibrary() {
  const revision = useRef(0);
  const [songs, setSongs] = useState<SongMeta[]>([]);
  const update = useCallback((next: SetStateAction<SongMeta[]>) => {
    revision.current++;
    setSongs(next);
  }, []);

  useEffect(() => {
    let disposed = false;
    const subscriptions = [
      listen<SongMeta[]>("library-updated", ({ payload }) => {
        if (!disposed) update(payload);
      }),
      listen("library-refresh-requested", async () => {
        if (disposed) return;
        const request = ++revision.current;
        try {
          const result = await invoke<SongMeta[]>("list_local_library");
          if (request === revision.current) update(result);
        } catch (err) {
          console.error("Library refresh failed", err);
        }
      }),
    ];
    return () => {
      disposed = true;
      revision.current++;
      for (const subscription of subscriptions) {
        void subscription.then(stop => stop()).catch(console.error);
      }
    };
  }, [update]);

  return [songs, update, revision] as const;
}
