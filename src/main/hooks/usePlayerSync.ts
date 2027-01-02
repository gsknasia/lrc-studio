import { useLocalLibrary } from "../useLocalLibrary";
import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { fmt, type Messages } from "../../shared/i18n";
import { findActiveLineIndex } from "../../shared/lyricRender";
import type {
  AppSettings,
  InitialStatePayload,
  LoadedSong,
  PlayerSnapshot,
  PlayerTickPayload,
} from "../../shared/types";
import type { TabId } from "../components/Sidebar";
import {
  detectPlayerKeyClient,
  getPlayerOffsetFromSettings,
  matchesPlayingTrack,
  playerTrackKey,
} from "../utils/playerHelpers";
import type { LiveClockRef } from "../../shared/player";

function normalizeFolderPath(p?: string | null): string {
  return (p ?? "").trim().replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();
}

function sameFolderPath(a?: string | null, b?: string | null): boolean {
  const na = normalizeFolderPath(a);
  return Boolean(na) && na === normalizeFolderPath(b);
}

interface Options {
  settings: AppSettings | null;
  setSettings: (value: AppSettings | null) => void;
  t: Messages;
  viewModeRef: React.MutableRefObject<"edit" | "viewing">;
  tab: TabId;
  setTab: (tab: TabId) => void;
  showToast: (message: string) => void;
}

export function usePlayerSync({
  settings, setSettings, t, viewModeRef, tab, setTab, showToast,
}: Options) {
  const [player, setPlayer] = useState<PlayerSnapshot | null>(null);
  const [playingSong, setPlayingSong] = useState<LoadedSong | null>(null);
  const [editingSong, setEditingSong] = useState<LoadedSong | null>(null);
  const [manualPlayingOverride, setManualPlayingOverride] = useState(false);
  const lastMetaTrackRef = useRef<string>("");
  // IPC responses from optimistic edits may complete after a newer authoritative
  // song event or inspection; callers capture this revision before writing.
  const songRevisionRef = useRef(0);
  const selectionId = useRef(0);
  const returningRef = useRef<number | null>(null);
  const [localSongs, setLocalSongs, libraryRevision] = useLocalLibrary();
  const [fetchStatus, setFetchStatus] = useState("idle");
  const [displayPosMs, setDisplayPosMs] = useState(0);
  const clockRef = useRef<LiveClockRef>({
    basePosMs: 0,
    basePerfMs: performance.now(),
    isPlaying: false,
    effectiveOffsetMs: 0,
    durationMs: 0,
  });

  const libraryPath = useRef<string | undefined>(undefined);
  useEffect(() => {
    if (libraryPath.current && libraryPath.current !== settings?.lyrics_dir) {
      selectionId.current++;
      setEditingSong(null);
      setManualPlayingOverride(false);
    }
    libraryPath.current = settings?.lyrics_dir;
  }, [settings?.lyrics_dir]);

  useEffect(() => {
    if (editingSong && playingSong && sameFolderPath(editingSong.folder_path, playingSong.folder_path)) setEditingSong(null);
  }, [editingSong, playingSong]);
  const song = editingSong ?? playingSong;
  const isDetachedEditing = Boolean(
    editingSong &&
      (!playingSong || !sameFolderPath(editingSong.folder_path, playingSong.folder_path)),
  );
  const canReturnToPlaying = isDetachedEditing || manualPlayingOverride;
  const editingSongRef = useRef<LoadedSong | null>(null);
  useEffect(() => {
    editingSongRef.current = editingSong;
  }, [editingSong]);
  const playingSongRef = useRef<LoadedSong | null>(null);
  useEffect(() => {
    playingSongRef.current = playingSong;
  }, [playingSong]);

  const viewingWakeRef = useRef<(() => void) | null>(null);

  const handleReturnToPlaying = async () => {
    if (returningRef.current === selectionId.current) return false;
    const request = ++selectionId.current;
    if (manualPlayingOverride) {
      returningRef.current = request;
      const songRevision = songRevisionRef.current;
      try {
        const restored = await invoke<LoadedSong | null>("reset_to_playing_track");
        if (request !== selectionId.current) return false;
        if (songRevision === songRevisionRef.current) {
          songRevisionRef.current++;
          setPlayingSong(restored);
        }
        setManualPlayingOverride(false);
      } catch (err) {
        if (request !== selectionId.current) return false;
        showToast(fmt(t.toastLoadSongFailed, { err: String(err) }));
        return false;
      } finally {
        if (returningRef.current === request) returningRef.current = null;
      }
    }
    setEditingSong(null);
    return true;
  };

  const syncAfterEdit = (reloaded: LoadedSong) => {
    if (sameFolderPath(editingSongRef.current?.folder_path, reloaded.folder_path)) {
      songRevisionRef.current++;
    }
    setEditingSong(current => (current && sameFolderPath(current.folder_path, reloaded.folder_path) ? reloaded : current));
  };

  useEffect(() => {
    let disposed = false;
    let fileReload = 0;
    const initialRevision = libraryRevision.current;
    let settingsSeen = false, statusSeen = false, songSeen = false;
    let lastSettings: AppSettings | undefined;
    let lastSong: LoadedSong | null = null;
    let lastMeta: PlayerSnapshot | undefined;
    let lastTick: PlayerTickPayload | undefined;
    const initialize = () => invoke<InitialStatePayload>("get_initial_state")
      .then((init) => {
        if (disposed) return;
        if (!settingsSeen) setSettings(init.settings);
        if (libraryRevision.current === initialRevision) setLocalSongs(init.local_songs);
        if (!statusSeen) setFetchStatus(init.fetch_status);
        const matchesInitial = (p: PlayerSnapshot | PlayerTickPayload) =>
          p.app_id === init.player.app_id && p.title === init.player.title &&
          p.artist === init.player.artist && p.album === init.player.album &&
          p.connected === init.player.connected;
        const sameTrack = !lastTick || matchesInitial(lastTick);
        const hadTick = !!lastTick;
        const sameInitialMeta = !lastMeta || matchesInitial(lastMeta);
        if (!songSeen && sameTrack && sameInitialMeta) {
          songRevisionRef.current++;
          setPlayingSong(init.current_song);
        }
        if (!lastMeta) {
          if (sameTrack) lastMetaTrackRef.current = playerTrackKey(init.player);
          setPlayer(prev => !hadTick || !prev ? init.player : {
            ...prev,
            thumbnail_data_url: sameTrack ? init.player.thumbnail_data_url : prev.thumbnail_data_url,
            smtc_sessions: init.player.smtc_sessions,
            active_session_filter: init.player.active_session_filter,
          });
        }
        if (lastTick) return;
        const clockPlayer = lastMeta ?? init.player;
        const initKey = detectPlayerKeyClient(clockPlayer.app_id);
        // A newer metadata/song event may already have superseded the initialization
        // snapshot even when no tick has arrived. Never inject its old song offset.
        const initialSongOffset = !songSeen && sameInitialMeta
          ? init.current_song?.meta.offset_ms ?? 0
          : songSeen && lastSong && matchesPlayingTrack(clockPlayer, lastSong.meta)
            ? lastSong.meta.offset_ms : 0;
        const effOff = clockPlayer.connected
          ? getPlayerOffsetFromSettings(lastSettings ?? init.settings, initKey) + initialSongOffset
          : 0;
        clockRef.current = {
          basePosMs: clockPlayer.connected ? clockPlayer.position_ms : 0,
          basePerfMs: performance.now(),
          isPlaying: clockPlayer.connected && clockPlayer.is_playing,
          effectiveOffsetMs: effOff,
          durationMs: clockPlayer.connected ? clockPlayer.duration_ms : 0,
        };
        setDisplayPosMs(clockRef.current.basePosMs + effOff);
      })
      .catch((e) => { if (!disposed) showToast(fmt(t.toastLoadSongFailed, { err: String(e) })); });

    let lastUiSec = -1;
    let lastUiLineIdx = -2;
    const observeTrack = (track: PlayerSnapshot | PlayerTickPayload) => {
      const key = playerTrackKey(track);
      if (key !== lastMetaTrackRef.current) {
        if (lastMetaTrackRef.current) selectionId.current++;
        lastMetaTrackRef.current = key;
        setManualPlayingOverride(false);
        lastUiSec = -1;
        lastUiLineIdx = -2;
      }
    };
    const uTick = listen<PlayerTickPayload>("player-tick", (ev) => {
      if (disposed) return;
      lastTick = ev.payload;
      const p = ev.payload;
      observeTrack(p);
      clockRef.current = {
        basePosMs: p.connected ? p.position_ms : 0,
        basePerfMs: performance.now(),
        isPlaying: p.connected && p.is_playing,
        effectiveOffsetMs: p.connected ? p.effective_offset_ms : 0,
        durationMs: p.connected ? p.duration_ms : 0,
      };
      viewingWakeRef.current?.();

      // Only update React `player` state when metadata/playstate/duration actually changed!
      // (Live progress is tracked via `clockRef` / `displayPosMs`, eliminating constant tree re-renders!)
      setPlayer((prev) => {
        if (
          prev &&
          prev.connected === p.connected &&
          prev.app_id === p.app_id &&
          prev.title === p.title &&
          prev.artist === p.artist &&
          prev.album === p.album &&
          prev.is_playing === p.is_playing &&
          prev.duration_ms === p.duration_ms &&
          prev.has_timeline === p.has_timeline &&
          prev.seek_id === p.seek_id
        ) {
          return prev;
        }
        return {
          connected: p.connected,
          app_id: p.app_id,
          title: p.title,
          artist: p.artist,
          album: p.album,
          is_playing: p.is_playing,
          position_ms: p.position_ms,
          duration_ms: p.duration_ms,
          has_timeline: p.has_timeline,
          seek_id: p.seek_id,
          thumbnail_data_url:
            prev?.app_id === p.app_id && prev.title === p.title &&
            prev.artist === p.artist && prev.album === p.album
              ? prev.thumbnail_data_url : null,
          smtc_sessions: prev?.smtc_sessions ?? [],
          active_session_filter: prev?.active_session_filter ?? "qqmusic",
        };
      });

      // In Viewing Mode, `ViewingMode.tsx` drives all animation directly from `clockRef` with 0 React renders!
      if (viewModeRef.current === "viewing") {
        return;
      }

      const effPos = clockRef.current.basePosMs + clockRef.current.effectiveOffsetMs;
      const secNow = Math.floor(clockRef.current.basePosMs / 1000);
      const lineIdxNow = findActiveLineIndex(
        playingSongRef.current?.lines ?? [],
        effPos,
      );
      if (secNow !== lastUiSec || lineIdxNow !== lastUiLineIdx) {
        lastUiSec = secNow;
        lastUiLineIdx = lineIdxNow;
        setDisplayPosMs(effPos);
      }
    });

    const uMeta = listen<PlayerSnapshot>("player-meta-updated", (ev) => {
      if (disposed) return;
      lastMeta = ev.payload;
      setPlayer(ev.payload);
      observeTrack(ev.payload);
    });

    const uSong = listen<LoadedSong | null>("song-loaded", (ev) => {
      if (disposed) return;
      songSeen = true;
      lastSong = ev.payload;
      songRevisionRef.current++;
      setPlayingSong(ev.payload);
      if (
        ev.payload &&
        editingSongRef.current &&
        sameFolderPath(editingSongRef.current.folder_path, ev.payload.folder_path)
      ) {
        fileReload++;
        setEditingSong(ev.payload);
      }
    });

    const uLocalFileChanged = listen<string>(
      "local-song-file-changed",
      (ev) => {
        if (disposed) return;
        const changedFolder = ev.payload;
        const curEdit = editingSongRef.current;
        if (curEdit && sameFolderPath(curEdit.folder_path, changedFolder)) {
          const reload = ++fileReload;
          const request = selectionId.current;
          invoke<LoadedSong>("inspect_local_song", {
            folderName: curEdit.meta.folder_name,
          })
            .then((reloaded) => {
              if (!disposed && reload === fileReload && request === selectionId.current) syncAfterEdit(reloaded);
            })
            .catch(() => {});
        }
      },
    );

    const uStatus = listen<string>("song-status", (ev) => {
      if (disposed) return;
      statusSeen = true;
      setFetchStatus(ev.payload);
    });

    const uSettings = listen<AppSettings>("settings-updated", (ev) => {
      if (disposed) return;
      settingsSeen = true;
      lastSettings = ev.payload;
      setSettings(ev.payload);
    });

    void Promise.allSettled([uTick, uMeta, uSong, uStatus, uSettings, uLocalFileChanged])
      .then(() => { if (!disposed) return initialize(); });

    return () => {
      disposed = true;
      void uTick.then(stop => stop()).catch(console.error);
      void uMeta.then(stop => stop()).catch(console.error);
      void uSong.then(stop => stop()).catch(console.error);
      void uLocalFileChanged.then(stop => stop()).catch(console.error);
      void uStatus.then(stop => stop()).catch(console.error);
      void uSettings.then(stop => stop()).catch(console.error);
    };
  }, []);

  const handleInspectLocalSong = (folderName: string) => {
    const request = ++selectionId.current;
    invoke<LoadedSong>("inspect_local_song", { folderName })
      .then((loaded) => {
        if (request !== selectionId.current) return;
        if (sameFolderPath(loaded.folder_path, playingSongRef.current?.folder_path) && matchesPlayingTrack(player, loaded.meta)) {
          setManualPlayingOverride(false);
        }
        songRevisionRef.current++;
        setEditingSong(
          sameFolderPath(loaded.folder_path, playingSongRef.current?.folder_path)
            ? null
            : loaded,
        );
        if (tab === "search" || tab === "settings") {
          setTab("lyrics");
        }
      })
      .catch((e) => {
        if (request === selectionId.current) showToast(fmt(t.toastLoadSongFailed, { err: String(e) }));
      });
  };

  const handlePlayLocalSong = (folderName: string) => {
    const request = ++selectionId.current;
    invoke<LoadedSong>("load_local_song", { folderName })
      .then((loaded) => {
        if (request !== selectionId.current) return;
        setEditingSong(null);
        setManualPlayingOverride(
          Boolean(player?.connected && player.title.trim() && !matchesPlayingTrack(player, loaded.meta)),
        );
        showToast(fmt(t.toastSwitchedOverlay, { title: loaded.meta.title }));
      })
      .catch((err) => {
        if (request === selectionId.current) showToast(fmt(t.toastLoadSongFailed, { err: String(err) }));
      });
  };

  return {
    player, playingSong, setPlayingSong, setEditingSong,
    manualPlayingOverride, setManualPlayingOverride, selectionId, songRevisionRef, localSongs,
    setLocalSongs, fetchStatus, displayPosMs, setDisplayPosMs, clockRef, song,
    isDetachedEditing, canReturnToPlaying, playingSongRef, viewingWakeRef,
    handleReturnToPlaying, syncAfterEdit, handleInspectLocalSong,
    handlePlayLocalSong,
  };
}
