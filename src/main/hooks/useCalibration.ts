import React, { useMemo, useRef, useState } from "react";
import { confirm as confirmImport, message } from "@tauri-apps/plugin-dialog";
import { invoke } from "@tauri-apps/api/core";

import { useOffsetWriter } from "../../shared/useQueuedWrites";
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
  t: Messages;
  player: PlayerSnapshot | null;
  playingSong: LoadedSong | null;
  setSettings: (settings: AppSettings | null) => void;
  songRevisionRef: React.MutableRefObject<number>;
  setPlayingSong: React.Dispatch<React.SetStateAction<LoadedSong | null>>;
  setEditingSong: React.Dispatch<React.SetStateAction<LoadedSong | null>>;
  setLocalSongs: React.Dispatch<React.SetStateAction<SongMeta[]>>;
  showToast: (message: string) => void;
}

export function useCalibration({
  settings, t, player, playingSong, setSettings, setPlayingSong, setEditingSong,
  setLocalSongs, showToast, songRevisionRef,
}: Options) {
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

  const onError = (err: unknown) => showToast(fmt(t.toastOffsetFailed, { err: String(err) }));
  const folder = playingSong?.folder_path ?? "";
  const songWriter = useOffsetWriter(folder, false, onError, undefined, saved => {
    const update = (song: LoadedSong | null) => song?.folder_path === saved.folder_path
      ? { ...song, meta: { ...song.meta, offset_ms: saved.meta.offset_ms } } : song;
    setPlayingSong(update);
    setEditingSong(update);
  }, () => songRevisionRef.current);
  const globalWriter = useOffsetWriter(activePlayerKey, true, onError, setSettings);
  const pendingSongOffset = songWriter.value(folder, playingSong?.meta.offset_ms);
  const pendingGlobalOffset = globalWriter.value(activePlayerKey, getPlayerOffsetFromSettings(settings, activePlayerKey));
  const displayedSongOffset =
    pendingSongOffset ?? playingSong?.meta.offset_ms ?? 0;
  const displayedGlobalOffset =
    pendingGlobalOffset ??
    getPlayerOffsetFromSettings(settings, activePlayerKey);

  const [resettingLibrary, setResettingLibrary] = useState(false);
  const resetting = useRef(false);
  const currentDir = useRef(settings?.lyrics_dir);
  currentDir.current = settings?.lyrics_dir;
  const resetLibrary = async () => {
    if (!settings || resetting.current) return;
    resetting.current = true;
    setResettingLibrary(true);
    try {
      if (!(await confirmImport(t.resetLibraryDesc, { title: t.resetLibraryTitle, kind: "warning" }))) return;
      await songWriter.flush();
      songWriter.clear();
      if (settings.lyrics_dir !== currentDir.current) return;
      const { changed, skipped } = await invoke<{
        changed: Record<string, number | null>;
        skipped: string[];
      }>("clear_library_calibration", { lyricsDir: settings.lyrics_dir });
      if (settings.lyrics_dir !== currentDir.current) return;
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
      resetting.current = false;
      setResettingLibrary(false);
    }
  };

  const handleOffsetChange = (delta: number) => {
    if (!resetting.current && playingSong) songWriter.add(folder, playingSong.meta.offset_ms, delta);
  };
  const handlePlayerGlobalOffsetChange = (delta: number) => {
    globalWriter.add(activePlayerKey, getPlayerOffsetFromSettings(settings, activePlayerKey), delta);
  };

  return {
    pendingSongOffset, pendingGlobalOffset, activePlayerKey, displayedSongOffset,
    displayedGlobalOffset, resettingLibrary, resetLibrary, handleOffsetChange,
    handlePlayerGlobalOffsetChange,
  };
}
