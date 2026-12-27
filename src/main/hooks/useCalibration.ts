import React, { useEffect, useMemo, useRef, useState } from "react";
import { confirm as confirmImport, message } from "@tauri-apps/plugin-dialog";
import { invoke } from "@tauri-apps/api/core";

import { fmt, type Messages } from "../../shared/i18n";
import type {
  AppSettings,
  LoadedSong,
  PlayerSnapshot,
  SongMeta,
} from "../../shared/types";
import {
  detectPlayerKeyClient,
  getPlayerOffsetFromSettings,
} from "../utils/playerHelpers";

interface Options {
  settings: AppSettings | null;
  setSettings: (value: AppSettings | null) => void;
  t: Messages;
  player: PlayerSnapshot | null;
  playingSong: LoadedSong | null;
  setPlayingSong: React.Dispatch<React.SetStateAction<LoadedSong | null>>;
  setEditingSong: React.Dispatch<React.SetStateAction<LoadedSong | null>>;
  setLocalSongs: React.Dispatch<React.SetStateAction<SongMeta[]>>;
  showToast: (message: string) => void;
}

export function useCalibration({
  settings, setSettings, t, player, playingSong, setPlayingSong, setEditingSong,
  setLocalSongs, showToast,
}: Options) {
  // Optimistic debounced offsets (zero rapid-click snapback)
  const [pendingSongOffset, setPendingSongOffset] = useState<number | null>(
    null,
  );
  const [pendingGlobalOffset, setPendingGlobalOffset] = useState<number | null>(
    null,
  );
  const pendingSongOffsetRef = useRef<number | null>(null);
  const pendingGlobalOffsetRef = useRef<number | null>(null);
  const songOffsetTimerRef = useRef<number | null>(null);
  const globalOffsetTimerRef = useRef<number | null>(null);

  const activePlayerKey = useMemo(() => {
    if (player?.connected && player.app_id) {
      return detectPlayerKeyClient(player.app_id);
    }
    const pref = settings?.preferred_player || "auto";
    if (pref === "qqmusic" || pref === "cloudmusic" || pref === "applemusic") {
      return pref;
    }
    return "other";
  }, [player?.connected, player?.app_id, settings?.preferred_player]);

  useEffect(() => {
    if (songOffsetTimerRef.current) {
      window.clearTimeout(songOffsetTimerRef.current);
      songOffsetTimerRef.current = null;
    }
    pendingSongOffsetRef.current = null;
    setPendingSongOffset(null);
  }, [playingSong?.folder_path]);

  useEffect(() => {
    if (globalOffsetTimerRef.current) {
      window.clearTimeout(globalOffsetTimerRef.current);
      globalOffsetTimerRef.current = null;
    }
    pendingGlobalOffsetRef.current = null;
    setPendingGlobalOffset(null);
  }, [activePlayerKey]);

  const displayedSongOffset =
    pendingSongOffset ?? playingSong?.meta.offset_ms ?? 0;
  const displayedGlobalOffset =
    pendingGlobalOffset ??
    getPlayerOffsetFromSettings(settings, activePlayerKey);

  const [resettingLibrary, setResettingLibrary] = useState(false);
  const resetLibrary = async () => {
    if (!settings || resettingLibrary) return;
    setResettingLibrary(true);
    try {
      if (!(await confirmImport(t.resetLibraryDesc, { title: t.resetLibraryTitle, kind: "warning" }))) return;
      if (songOffsetTimerRef.current !== null) window.clearTimeout(songOffsetTimerRef.current);
      songOffsetTimerRef.current = null;
      pendingSongOffsetRef.current = null;
      setPendingSongOffset(null);
      const { changed, skipped } = await invoke<{
        changed: Record<string, number | null>;
        skipped: string[];
      }>("clear_library_calibration", { lyricsDir: settings.lyrics_dir });
      const refresh = (meta: SongMeta) => {
        const tag = changed[meta.folder_name];
        return tag === undefined ? meta : { ...meta, offset_ms: tag ?? 0, embedded_offset_ms: tag };
      };
      setLocalSongs(list => list.map(refresh));
      setEditingSong(song => song && { ...song, meta: refresh(song.meta) });
      const summary = fmt(t.resetLibraryResult, { count: Object.keys(changed).length, skipped: skipped.length });
      if (skipped.length) {
        await message([summary, ...skipped.slice(0, 10)].join("\n"), { title: t.resetLibraryTitle, kind: "warning" });
      } else showToast(summary);
    } catch (err) {
      showToast(fmt(t.toastOffsetFailed, { err: String(err) }));
    } finally {
      setResettingLibrary(false);
    }
  };

  const handleOffsetChange = (delta: number) => {
    if (resettingLibrary) return;
    if (!playingSong) return;
    const base = pendingSongOffsetRef.current ?? playingSong.meta.offset_ms;
    const next = base + delta;
    pendingSongOffsetRef.current = next;
    setPendingSongOffset(next);
    const folderPath = playingSong.folder_path;

    if (songOffsetTimerRef.current) {
      window.clearTimeout(songOffsetTimerRef.current);
    }
    songOffsetTimerRef.current = window.setTimeout(async () => {
      const toCommit = pendingSongOffsetRef.current;
      songOffsetTimerRef.current = null;
      if (toCommit === null) return;
      try {
        const updated = await invoke<LoadedSong>("set_song_offset", {
          offsetMs: toCommit,
          folderPath,
        });
        setPlayingSong((prev) =>
          prev && prev.folder_path === updated.folder_path ? updated : prev,
        );
      } catch (e) {
        showToast(fmt(t.toastOffsetFailed, { err: String(e) }));
      } finally {
        if (pendingSongOffsetRef.current === toCommit) {
          pendingSongOffsetRef.current = null;
          setPendingSongOffset(null);
        }
      }
    }, 400);
  };

  const handlePlayerGlobalOffsetChange = (delta: number) => {
    const key = activePlayerKey;
    const base =
      pendingGlobalOffsetRef.current ??
      getPlayerOffsetFromSettings(settings, key);
    const next = base + delta;
    pendingGlobalOffsetRef.current = next;
    setPendingGlobalOffset(next);

    if (globalOffsetTimerRef.current) {
      window.clearTimeout(globalOffsetTimerRef.current);
    }
    globalOffsetTimerRef.current = window.setTimeout(async () => {
      const toCommit = pendingGlobalOffsetRef.current;
      globalOffsetTimerRef.current = null;
      if (toCommit === null) return;
      try {
        const updated = await invoke<AppSettings>("set_player_global_offset", {
          playerKey: key,
          offsetMs: toCommit,
        });
        setSettings(updated);
      } catch (e) {
        showToast(fmt(t.toastOffsetFailed, { err: String(e) }));
      } finally {
        if (pendingGlobalOffsetRef.current === toCommit) {
          pendingGlobalOffsetRef.current = null;
          setPendingGlobalOffset(null);
        }
      }
    }, 400);
  };

  return {
    pendingSongOffset, pendingGlobalOffset, activePlayerKey, displayedSongOffset,
    displayedGlobalOffset, resettingLibrary, resetLibrary, handleOffsetChange,
    handlePlayerGlobalOffsetChange,
  };
}
