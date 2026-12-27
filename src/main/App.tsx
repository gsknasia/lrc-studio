import React, { useEffect, useMemo, useRef, useState } from "react";
import { confirm as confirmImport } from "@tauri-apps/plugin-dialog";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { fmt, getMessages } from "../shared/i18n";
import {
  findActiveLineIndex,
  formatCssFontFamily,
} from "../shared/lyricRender";
import type {
  AppSettings,
  InitialStatePayload,
  LoadedSong,
  LyricPreviewPayload,
  PlayerSnapshot,
  PlayerTickPayload,
  SearchCandidate,
  SongMeta,
} from "../shared/types";
import { FilesTab, type RawFileKind } from "./components/FilesTab";
import { LyricsTab, type EditingRubyState } from "./components/LyricsTab";
import { MainTopbar } from "./components/MainTopbar";
import { RubyEditModal } from "./components/RubyEditModal";
import { SearchTab } from "./components/SearchTab";
import { SettingsTab } from "./components/SettingsTab";
import { Sidebar, type TabId } from "./components/Sidebar";
import { useCoverArt } from "./hooks/useCoverArt";
import { useMainWindowZoom } from "./hooks/useMainWindowZoom";
import {
  buildCleanSearchBoxText,
  classifyImportFileKind,
  detectPlayerKeyClient,
  getPlayerOffsetFromSettings,
  matchesPlayingTrack,
  parseFileNameMeta,
  playerTrackKey,
  type ImportSlotKind,
} from "./utils/playerHelpers";
import { ViewingMode, type LiveClockRef } from "./ViewingMode";

export default function App() {
  const [viewMode, setViewMode] = useState<"edit" | "viewing">("edit");
  const [modeTransition, setModeTransition] = useState<
    "idle" | "exiting-edit" | "exiting-viewing" | "switching-zoom"
  >("idle");
  const viewModeRef = useRef<"edit" | "viewing">("edit");
  useEffect(() => {
    viewModeRef.current = viewMode;
  }, [viewMode]);

  // Two-phase choreographed mode transition:
  // 1) Animate out current view cleanly at its current WebView zoom
  // 2) Switch WebView zoom (120% <-> 100%) behind a brief dark veil so zero zoom snap is visible
  // 3) Mount & animate in target view already settled at its exact zoom!
  const handleEnterViewingMode = async () => {
    if (viewModeRef.current === "viewing" || modeTransition !== "idle") return;
    setModeTransition("exiting-edit");
    await new Promise((r) => window.setTimeout(r, 155));
    setModeTransition("switching-zoom");
    await invoke("set_main_window_zoom_override", { zoom: 1.0 }).catch(() => {});
    await new Promise((r) => window.setTimeout(r, 40));
    viewModeRef.current = "viewing";
    setViewMode("viewing");
    setModeTransition("idle");
  };

  const handleExitViewingMode = async () => {
    if (viewModeRef.current === "edit" || modeTransition !== "idle") return;
    setModeTransition("exiting-viewing");
    await new Promise((r) => window.setTimeout(r, 185));
    setModeTransition("switching-zoom");
    await invoke("set_main_window_zoom_override", { zoom: null }).catch(() => {});
    await new Promise((r) => window.setTimeout(r, 45));
    viewModeRef.current = "edit";
    const c = clockRef.current;
    let rawPos = c.basePosMs;
    if (c.isPlaying) {
      rawPos += performance.now() - c.basePerfMs;
      if (c.durationMs > 0 && rawPos > c.durationMs) rawPos = c.durationMs;
    }
    setDisplayPosMs(Math.max(0, Math.round(rawPos + c.effectiveOffsetMs)));
    setViewMode("edit");
    setModeTransition("idle");
  };

  const [tab, setTab] = useState<TabId>("lyrics");
  const [topbarToolsOpen, setTopbarToolsOpen] = useState(false);
  const topbarToolsRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    if (!topbarToolsOpen) return;
    const onDocDown = (e: MouseEvent) => {
      if (
        topbarToolsRef.current &&
        !topbarToolsRef.current.contains(e.target as Node)
      ) {
        setTopbarToolsOpen(false);
      }
    };
    window.addEventListener("mousedown", onDocDown);
    return () => window.removeEventListener("mousedown", onDocDown);
  }, [topbarToolsOpen]);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [player, setPlayer] = useState<PlayerSnapshot | null>(null);
  const [playingSong, setPlayingSong] = useState<LoadedSong | null>(null);
  const [editingSong, setEditingSong] = useState<LoadedSong | null>(null);
  const [manualPlayingOverride, setManualPlayingOverride] = useState(false);
  const lastMetaTrackRef = useRef<string>("");
  const returningRef = useRef(false);
  const [localSongs, setLocalSongs] = useState<SongMeta[]>([]);
  const [fetchStatus, setFetchStatus] = useState("idle");
  const [displayPosMs, setDisplayPosMs] = useState(0);
  const [toast, setToast] = useState<string | null>(null);

  const clockRef = useRef<LiveClockRef>({
    basePosMs: 0,
    basePerfMs: performance.now(),
    isPlaying: false,
    effectiveOffsetMs: 0,
    durationMs: 0,
  });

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

  const song = editingSong ?? playingSong;
  const isDetachedEditing = Boolean(
    editingSong &&
      (!playingSong || editingSong.folder_path !== playingSong.folder_path),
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

  // Search tab state
  const [searchQuery, setSearchQuery] = useState("");
  const [searching, setSearching] = useState(false);
  const [candidates, setCandidates] = useState<SearchCandidate[]>([]);
  const [applyingId, setApplyingId] = useState<string | null>(null);
  const [expandedPreviewKey, setExpandedPreviewKey] = useState<string | null>(
    null,
  );
  const [previewLoadingKey, setPreviewLoadingKey] = useState<string | null>(
    null,
  );
  const [previewCache, setPreviewCache] = useState<
    Record<string, LyricPreviewPayload>
  >({});

  // Import & Raw file editor state
  const [rawKind, setRawKind] = useState<RawFileKind>("trans");
  const rawKey = JSON.stringify([song?.folder_path, rawKind]);
  type Draft = { original: string; text: string };
  const drafts = useRef(new Map<string, Draft>());
  const draftKey = "lrcstudio:draft:" + rawKey;
  const draftWarning = useRef(false);
  const updateDraft = (value?: Draft) => {
    if (value) drafts.current.set(rawKey, value);
    else drafts.current.delete(rawKey);
    try {
      if (value) localStorage.setItem(draftKey, JSON.stringify(value));
      else localStorage.removeItem(draftKey);
      draftWarning.current = false;
    } catch {
      if (!draftWarning.current) showToast(t.draftUnavailable);
      draftWarning.current = true;
    }
  };
  const [raw, setRaw] = useState<{ key: string; draft: Draft } | null>(null);
  const [reloadToken, setReloadToken] = useState(0);
  const [saving, setSaving] = useState(false);
  const draft = raw?.key === rawKey ? raw.draft : null;
  const rawContent = draft?.text ?? "";
  const setRawContent = (text: string) => {
    if (!draft || saving) return;
    const next = { ...draft, text };
    updateDraft(text === draft.original ? undefined : next);
    setRaw({ key: rawKey, draft: next });
  };
  const [importSlot, setImportSlot] = useState<ImportSlotKind>("lyric");
  const [importText, setImportText] = useState("");
  const [importRoma, setImportRoma] = useState("");
  const [importTrans, setImportTrans] = useState("");
  const [importTitle, setImportTitle] = useState("");
  const [importArtist, setImportArtist] = useState("");
  const [importBusy, setImportBusy] = useState(false);
  const hasImport = useRef(false);
  hasImport.current = Boolean(importText || importTrans || importRoma || importBusy);

  // Ruby inline edit modal & fonts
  const [editingRuby, setEditingRuby] = useState<EditingRubyState | null>(null);
  const [systemFonts, setSystemFonts] = useState<string[]>([]);

  const rawCoverSrc =
    player?.thumbnail_data_url || playingSong?.meta.cover_url || "";
  const { coverSrc, coverFailed, onCoverError } = useCoverArt(rawCoverSrc);
  const viewingWakeRef = useRef<(() => void) | null>(null);

  const contentScrollRef = useRef<HTMLDivElement | null>(null);
  const activeRowRef = useRef<HTMLDivElement | null>(null);
  const playingLibRowRef = useRef<HTMLDivElement | null>(null);
  const toastTimer = useRef<number | null>(null);
  const flashTimer = useRef<number | null>(null);
  const [jumpFlash, setJumpFlash] = useState(false);

  const handleReturnToPlaying = async () => {
    if (returningRef.current) return false;
    if (manualPlayingOverride) {
      returningRef.current = true;
      try {
        const restored = await invoke<LoadedSong | null>("reset_to_playing_track");
        setPlayingSong(restored);
        setManualPlayingOverride(false);
      } catch (err) {
        showToast(fmt(t.toastLoadSongFailed, { err: String(err) }));
        return false;
      } finally {
        returningRef.current = false;
      }
    }
    setEditingSong(null);
    return true;
  };

  const handleJumpToPlayingInLibrary = async () => {
    if (isDetachedEditing || manualPlayingOverride) {
      if (!(await handleReturnToPlaying())) return;
      await new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
    }
    if (!playingSongRef.current) return;
    playingLibRowRef.current?.scrollIntoView({
      behavior: "smooth",
      block: "center",
    });
    setJumpFlash(true);
    if (flashTimer.current) window.clearTimeout(flashTimer.current);
    flashTimer.current = window.setTimeout(() => setJumpFlash(false), 1200);
  };

  const showToast = (msg: string) => {
    setToast(msg);
    if (toastTimer.current) window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), 3200);
  };

  useEffect(() => {
    invoke<InitialStatePayload>("get_initial_state")
      .then((init) => {
        setSettings(init.settings);
        lastMetaTrackRef.current = playerTrackKey(init.player);
        setPlayer(init.player);
        setPlayingSong(init.current_song);
        setLocalSongs(init.local_songs);
        setFetchStatus(init.fetch_status);
        const initKey = detectPlayerKeyClient(init.player.app_id);
        const effOff =
          getPlayerOffsetFromSettings(init.settings, initKey) +
          (init.current_song?.meta.offset_ms ?? 0);
        clockRef.current = {
          basePosMs: init.player.position_ms,
          basePerfMs: performance.now(),
          isPlaying: init.player.is_playing,
          effectiveOffsetMs: effOff,
          durationMs: init.player.duration_ms,
        };
        setDisplayPosMs(Math.max(0, init.player.position_ms + effOff));
        if (init.player.title) {
          setSearchQuery(
            buildCleanSearchBoxText(init.player.title, init.player.artist),
          );
        }
      })
      .catch((e) => showToast(`初始化失败: ${e}`));

    let lastUiSec = -1;
    let lastUiLineIdx = -2;
    const uTick = listen<PlayerTickPayload>("player-tick", (ev) => {
      const p = ev.payload;
      clockRef.current = {
        basePosMs: p.position_ms,
        basePerfMs: performance.now(),
        isPlaying: p.is_playing,
        effectiveOffsetMs: p.effective_offset_ms,
        durationMs: p.duration_ms,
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
          prev.has_timeline === p.has_timeline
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
          thumbnail_data_url: prev?.thumbnail_data_url ?? null,
          smtc_sessions: prev?.smtc_sessions ?? [],
          active_session_filter: prev?.active_session_filter ?? "qqmusic",
        };
      });

      // In Viewing Mode, `ViewingMode.tsx` drives all animation directly from `clockRef` with 0 React renders!
      if (viewModeRef.current === "viewing") {
        return;
      }

      const effPos = Math.max(0, p.position_ms + p.effective_offset_ms);
      const secNow = Math.floor(effPos / 1000);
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
      setPlayer(ev.payload);
      const trackKey = playerTrackKey(ev.payload);
      if (trackKey !== lastMetaTrackRef.current) {
        lastMetaTrackRef.current = trackKey;
        setManualPlayingOverride(false);
      }
      if (ev.payload.title) {
        setSearchQuery(
          buildCleanSearchBoxText(ev.payload.title, ev.payload.artist),
        );
        if (!hasImport.current) {
          setImportTitle(ev.payload.title);
          setImportArtist(ev.payload.artist);
        }
        setPreviewCache({});
      }
    });

    const uSong = listen<LoadedSong | null>("song-loaded", (ev) => {
      setPlayingSong(ev.payload);
      if (
        ev.payload &&
        editingSongRef.current &&
        editingSongRef.current.folder_path === ev.payload.folder_path
      ) {
        setEditingSong(ev.payload);
      }
    });

    const uLocalFileChanged = listen<string>(
      "local-song-file-changed",
      (ev) => {
        const changedFolder = ev.payload;
        const curEdit = editingSongRef.current;
        if (curEdit && curEdit.folder_path === changedFolder) {
          invoke<LoadedSong>("inspect_local_song", {
            folderName: curEdit.meta.folder_name,
          })
            .then((reloaded) => setEditingSong(reloaded))
            .catch(() => {});
        }
      },
    );

    const uStatus = listen<string>("song-status", (ev) => {
      setFetchStatus(ev.payload);
    });

    const uSettings = listen<AppSettings>("settings-updated", (ev) => {
      setSettings(ev.payload);
    });

    const uLib = listen<SongMeta[]>("library-updated", (ev) => {
      setLocalSongs(ev.payload);
    });

    return () => {
      uTick.then((f) => f());
      uMeta.then((f) => f());
      uSong.then((f) => f());
      uLocalFileChanged.then((f) => f());
      uStatus.then((f) => f());
      uSettings.then((f) => f());
      uLib.then((f) => f());
    };
  }, []);

  const { locale, t } = useMemo(
    () => getMessages(settings?.language),
    [settings?.language],
  );

  useEffect(() => {
    document.documentElement.lang = locale;
  }, [locale]);

  useEffect(() => {
    if (settings?.ui_font_family) {
      document.documentElement.style.setProperty(
        "--ui-font",
        formatCssFontFamily(settings.ui_font_family),
      );
    }
  }, [settings?.ui_font_family]);

  useEffect(() => {
    if (tab !== "settings" || systemFonts.length > 0) return;
    invoke<string[]>("list_system_fonts")
      .then((list) => setSystemFonts(list))
      .catch(() => {});
  }, [tab, systemFonts.length]);

  useEffect(() => {
    setRaw(null);
    if (tab !== "files" || !song) return;
    let cached = drafts.current.get(rawKey);
    if (!cached) {
      try {
        const stored = JSON.parse(localStorage.getItem(draftKey) ?? "null");
        if (typeof stored?.text === "string" && typeof stored?.original === "string") {
          cached = { text: stored.text, original: stored.original };
          drafts.current.set(rawKey, cached);
          showToast(t.draftRestored);
        }
      } catch {
        showToast(t.draftUnavailable);
      }
    }
    if (cached) {
      setRaw({ key: rawKey, draft: cached });
      return;
    }
    let active = true;
    invoke<string>("read_raw_companion_file", {
      fileKind: rawKind,
      folderPath: song.folder_path,
    }).then((text) => {
      if (active) setRaw({ key: rawKey, draft: { original: text, text } });
    }).catch((error) => {
      if (active) showToast(String(error));
    });
    return () => { active = false; };
  }, [tab, rawKey, song?.meta.updated_at, reloadToken]);

  const activeIdx = useMemo(
    () =>
      isDetachedEditing
        ? -1
        : findActiveLineIndex(song?.lines ?? [], displayPosMs),
    [song, displayPosMs, isDetachedEditing],
  );

  // Silky damped ease-out auto-scroll for LyricsTab (cancels cleanly if user scrolls manually)
  const smoothScrollRafRef = useRef<number>(0);
  const userScrolledUntilRef = useRef<number>(0);
  useEffect(() => {
    const sc = contentScrollRef.current;
    if (!sc) return;
    const onUserInteract = () => {
      if (smoothScrollRafRef.current) {
        cancelAnimationFrame(smoothScrollRafRef.current);
        smoothScrollRafRef.current = 0;
      }
      userScrolledUntilRef.current = performance.now() + 2600;
    };
    sc.addEventListener("wheel", onUserInteract, { passive: true });
    sc.addEventListener("pointerdown", onUserInteract, { passive: true });
    return () => {
      sc.removeEventListener("wheel", onUserInteract);
      sc.removeEventListener("pointerdown", onUserInteract);
    };
  }, [viewMode]);

  useEffect(() => {
    if (
      tab !== "lyrics" ||
      isDetachedEditing ||
      activeIdx < 0 ||
      !activeRowRef.current ||
      !contentScrollRef.current
    ) {
      return;
    }
    if (performance.now() < userScrolledUntilRef.current) {
      return;
    }

    const container = contentScrollRef.current;
    const row = activeRowRef.current;
    const containerRect = container.getBoundingClientRect();
    const rowRect = row.getBoundingClientRect();
    const targetTop = Math.max(
      0,
      Math.min(
        container.scrollHeight - container.clientHeight,
        container.scrollTop +
          (rowRect.top - containerRect.top) -
          (container.clientHeight - rowRect.height) * 0.45,
      ),
    );
    const startTop = container.scrollTop;
    const delta = targetTop - startTop;
    if (Math.abs(delta) < 2) return;

    if (smoothScrollRafRef.current) {
      cancelAnimationFrame(smoothScrollRafRef.current);
    }
    const startTime = performance.now();
    const duration = Math.min(560, Math.max(320, Math.abs(delta) * 0.65));

    const step = (now: number) => {
      const tNorm = Math.min(1, (now - startTime) / duration);
      // Quintic ease-out: silky fast glide, ultra-gentle landing
      const eased = 1 - Math.pow(1 - tNorm, 4);
      container.scrollTop = startTop + delta * eased;
      if (tNorm < 1) {
        smoothScrollRafRef.current = requestAnimationFrame(step);
      } else {
        smoothScrollRafRef.current = 0;
      }
    };
    smoothScrollRafRef.current = requestAnimationFrame(step);

    return () => {
      if (smoothScrollRafRef.current) {
        cancelAnimationFrame(smoothScrollRafRef.current);
        smoothScrollRafRef.current = 0;
      }
    };
  }, [activeIdx, tab, isDetachedEditing]);

  const saveSettings = async (next: AppSettings) => {
    setSettings(next);
    try {
      await invoke("update_settings", { newSettings: next });
    } catch (e) {
      showToast(fmt(t.toastSaveSettingsFailed, { err: String(e) }));
    }
  };

  const setUiScalePct = (pct: number) => {
    if (!settings) return;
    const clampedPct = Math.max(85, Math.min(180, Math.round(pct)));
    const nextScale = Number((clampedPct / 100).toFixed(2));
    saveSettings({ ...settings, ui_scale: nextScale });
  };

  useMainWindowZoom(settings, viewModeRef, saveSettings);

  const handleSearch = async () => {
    if (!searchQuery.trim()) return;
    setSearching(true);
    setExpandedPreviewKey(null);
    setPreviewCache({});
    try {
      const res = await invoke<SearchCandidate[]>("search_lyrics_online", {
        query: searchQuery.trim(),
      });
      setCandidates(res);
      if (res.length === 0) showToast(t.toastNoSearchResults);
    } catch (e) {
      showToast(fmt(t.toastSearchFailed, { err: String(e) }));
    } finally {
      setSearching(false);
    }
  };

  const handleTogglePreview = async (cand: SearchCandidate) => {
    const key = `${cand.source}:${cand.source_id}`;
    if (expandedPreviewKey === key) {
      setExpandedPreviewKey(null);
      return;
    }
    setExpandedPreviewKey(key);
    if (previewCache[key]) return;
    setPreviewLoadingKey(key);
    try {
      const payload = await invoke<LyricPreviewPayload>(
        "preview_search_candidate",
        { candidate: cand },
      );
      setPreviewCache((prev) => {
        const next: Record<string, LyricPreviewPayload> = { ...prev, [key]: payload };
        const keys = Object.keys(next);
        if (keys.length > 8) {
          delete next[keys[0]];
        }
        return next;
      });
    } catch (e) {
      showToast(fmt(t.toastPreviewFailed, { err: String(e) }));
      setExpandedPreviewKey(null);
    } finally {
      setPreviewLoadingKey((prev) => (prev === key ? null : prev));
    }
  };

  const handleApplyCandidate = async (cand: SearchCandidate) => {
    setApplyingId(`${cand.source}:${cand.source_id}`);
    try {
      await invoke("apply_search_candidate", {
        candidate: cand,
        bindToCurrentTrack: Boolean(player?.connected && player?.title),
      });
      setEditingSong(null);
      showToast(fmt(t.toastSwitchedSource, { source: cand.source }));
      setTab("lyrics");
    } catch (e) {
      showToast(fmt(t.toastFetchFailed, { err: String(e) }));
    } finally {
      setApplyingId(null);
    }
  };

  const importing = useRef(false);
  const uploadId = useRef(0);
  const handleImportLrc = async () => {
    if (importing.current) return;
    if (!importText.trim()) {
      showToast(t.toastPasteLrcFirst);
      return;
    }
    const title =
      importTitle.trim() || player?.title || t.manualImportDefaultTitle;
    const artist = importArtist.trim() || player?.artist || "";
    importing.current = true;
    setImportBusy(true);
    try {
      const args = {
        rawContent: importText,
        title,
        artist,
        rawRoma: importRoma.trim() ? importRoma : null,
        rawTrans: importTrans.trim() ? importTrans : null,
      };
      try {
        await invoke("import_local_lrc", { ...args, allowPartial: false });
      } catch (err) {
        const message = String(err);
        if (message.startsWith("NO_MATCH:")) {
          showToast(fmt(t.noMatchingRows, { file: message.slice(9) }));
          return;
        }
        if (!message.startsWith("PARTIAL:")) throw err;
        if (!await confirmImport(fmt(t.partialImport, { rows: message.slice(8) }), { kind: "warning" })) return;
        await invoke("import_local_lrc", { ...args, allowPartial: true });
      }
      setImportText("");
      setImportRoma("");
      setImportTrans("");
      setImportSlot("lyric");
      setEditingSong(null);
      showToast(t.toastImported);
      setTab("lyrics");
    } catch (e) {
      showToast(fmt(t.toastImportFailed, { err: String(e) }));
    } finally {
      importing.current = false;
      setImportBusy(false);
    }
  };

  const handleFileUpload = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const picked = Array.from(e.target.files ?? []);
    e.target.value = "";
    if (picked.length === 0) return;

    if (importing.current) return;
    setImportBusy(true);
    const request = ++uploadId.current;
    const staged = new Map<ImportSlotKind, string>();
    let nextTitle = importTitle;
    let nextArtist = importArtist;
    const loadedLabels: string[] = [];
    let lastLoadedSlot: ImportSlotKind | null = null;

    try {
      if (picked.length > 3) throw new Error(t.duplicateSlot);
      for (const file of picked) {
        if (file.size > 4 * 1024 * 1024) {
          throw new Error(`${file.name}: File exceeds 4 MiB`);
        }
        const guessed = parseFileNameMeta(file.name);
        const classified = classifyImportFileKind(file.name);
        const targetSlot: ImportSlotKind =
          classified.explicit || picked.length > 1
            ? classified.kind
            : importSlot;

        if (staged.has(targetSlot)) throw new Error(t.duplicateSlot);
        const isQrc = /\.qrc$/i.test(file.name);
        const buf = await file.arrayBuffer();
        const bytes = new Uint8Array(buf);
        let hasBinary = false;
        for (let i = 0; i < Math.min(bytes.length, 256); i++) {
          const b = bytes[i];
          if (b === 0 || b < 0x09 || (b > 0x0d && b < 0x20)) {
            hasBinary = true;
            break;
          }
        }

        const utf16 =
          bytes[0] === 0xff && bytes[1] === 0xfe
            ? "utf-16le"
            : bytes[0] === 0xfe && bytes[1] === 0xff
              ? "utf-16be"
              : null;

        let contentText = "";
        let metaTitle: string | undefined = guessed.title;
        let metaArtist: string | undefined = guessed.artist;

        if (!utf16 && (isQrc || hasBinary)) {
          const res = await invoke<{
            content: string;
            title?: string | null;
            artist?: string | null;
            album?: string | null;
            line_count: number;
            is_verbatim: boolean;
          }>("decrypt_local_qrc", { bytes: Array.from(bytes) });
          contentText = res.content;
          if (res.title) metaTitle = res.title;
          if (res.artist) metaArtist = res.artist;
        } else {
          contentText = new TextDecoder(utf16 ?? "utf-8", {
            fatal: true,
          }).decode(bytes);
        }

        if (request !== uploadId.current) return;
        staged.set(targetSlot, contentText);
        loadedLabels.push(targetSlot === "roma" ? t.importSlotRoma : targetSlot === "trans" ? t.importSlotTrans : t.importSlotLyric);
        lastLoadedSlot = targetSlot;

        if (!nextTitle && metaTitle) nextTitle = metaTitle;
        if (!nextArtist && metaArtist) nextArtist = metaArtist;
      }

      if (request !== uploadId.current) return;
      for (const [kind, value] of staged) {
        if (kind === "lyric") setImportText(value);
        else if (kind === "roma") setImportRoma(value);
        else setImportTrans(value);
      }
      setImportTitle(nextTitle);
      setImportArtist(nextArtist);
      if (picked.length > 1) {
        setImportSlot("lyric");
      } else if (lastLoadedSlot) {
        setImportSlot(lastLoadedSlot);
      }

      if (loadedLabels.length > 0) {
        showToast(
          fmt(t.toastQrcMultiLoaded, { summary: loadedLabels.join(" + ") }),
        );
      }
    } catch (err) {
      if (request === uploadId.current) showToast(fmt(t.toastImportFailed, { err: String(err) }));
    } finally {
      if (request === uploadId.current) setImportBusy(false);
    }
  };

  const companionWarnings = song?.read_warnings?.join("\n");
  useEffect(() => {
    if (companionWarnings) showToast(fmt(t.companionWarning, { err: companionWarnings }));
  }, [companionWarnings, song?.folder_path]);

  const handleToggleNoLyrics = async (next: boolean) => {
    try {
      const reloaded = await invoke<LoadedSong>("set_song_no_lyrics", {
        noLyrics: next,
        folderPath: song?.folder_path ?? null,
        title: null,
        artist: null,
      });
      syncAfterEdit(reloaded);
      showToast(next ? t.toastMarkedNoLyrics : t.toastUnmarkedNoLyrics);
    } catch (e) {
      showToast(fmt(t.toastNoLyricsFailed, { err: String(e) }));
    }
  };

  const handleMarkImportNoLyrics = async () => {
    const title = (importTitle.trim() || player?.title || "").trim();
    const artist = (importArtist.trim() || player?.artist || "").trim();
    if (!title) return;
    try {
      const reloaded = await invoke<LoadedSong>("set_song_no_lyrics", {
        noLyrics: true,
        folderPath: null,
        title,
        artist,
      });
      if (matchesPlayingTrack(player, { title, artist })) {
        setEditingSong(null);
        setManualPlayingOverride(false);
      } else {
        setEditingSong(reloaded);
      }
      showToast(t.toastMarkedNoLyrics);
      setTab("lyrics");
    } catch (e) {
      showToast(fmt(t.toastNoLyricsFailed, { err: String(e) }));
    }
  };

  const syncAfterEdit = (reloaded: LoadedSong) => {
    setEditingSong(current => current?.folder_path === reloaded.folder_path ? reloaded : current);
  };

  const handleSaveRawFile = async () => {
    if (!song || !draft || saving || !rawContent.trim()) return;
    setSaving(true);
    try {
      const reloaded = await invoke<LoadedSong>("save_raw_companion_file", {
        fileKind: rawKind,
        content: rawContent,
        original: draft.original,
        folderPath: song.folder_path,
      });
      updateDraft();
      setRaw(current => current?.key === rawKey
        ? { key: rawKey, draft: { original: rawContent, text: rawContent } }
        : current);
      syncAfterEdit(reloaded);
      showToast(fmt(t.toastSavedRaw, { kind: rawKind }));
    } catch (e) {
      showToast(fmt(t.toastSaveFailed, { err: String(e) }));
    } finally {
      setSaving(false);
    }
  };

  const handleRegenerateRuby = async (forceJapanese: boolean) => {
    if (!song) return;
    try {
      const reloaded = await invoke<LoadedSong>("regenerate_ruby", {
        forceJapanese,
        folderPath: song.folder_path,
      });
      syncAfterEdit(reloaded);
      showToast(t.toastRegeneratedRuby);
    } catch (e) {
      showToast(fmt(t.toastRegenerateRubyFailed, { err: String(e) }));
    }
  };

  const handleRegenerateRomaji = async () => {
    if (!song) return;
    try {
      const reloaded = await invoke<LoadedSong>("regenerate_romaji", {
        folderPath: song.folder_path,
      });
      syncAfterEdit(reloaded);
      showToast(t.toastRegeneratedRomaji);
    } catch (e) {
      showToast(fmt(t.toastRegenerateRomajiFailed, { err: String(e) }));
    }
  };

  const handleFixMismatchLine = async (lineIndex: number) => {
    if (!song) return;
    try {
      const reloaded = await invoke<LoadedSong>("regenerate_single_line_ruby", {
        lineIndex,
        folderPath: song.folder_path,
      });
      syncAfterEdit(reloaded);
      showToast(fmt(t.toastFixedLineRuby, { line: lineIndex + 1 }));
    } catch (e) {
      showToast(fmt(t.toastFixFailed, { err: String(e) }));
    }
  };

  const handleSaveRubyModal = async () => {
    if (!editingRuby || !song) return;
    try {
      const reloaded = await invoke<LoadedSong>("update_ruby_span", {
        lineIndex: editingRuby.lineIndex,
        charStart: editingRuby.ruby.char_start,
        charEnd: editingRuby.ruby.char_end,
        newReading: editingRuby.newReading.trim(),
        saveToGlobalDict: editingRuby.saveGlobal,
        folderPath: song.folder_path,
      });
      syncAfterEdit(reloaded);
      setEditingRuby(null);
      showToast(t.toastUpdatedRuby);
    } catch (e) {
      showToast(fmt(t.toastUpdateRubyFailed, { err: String(e) }));
    }
  };

  const handleExportTransTemplate = async () => {
    if (!song) return;
    try {
      const res = await invoke<{
        path: string;
        content: string;
        song?: LoadedSong | null;
      }>("export_translation_template", { folderPath: song.folder_path });
      if (res.song) syncAfterEdit(res.song);
      setTab("files");
      setRawKind("trans");

      let copied = false;
      try {
        await navigator.clipboard.writeText(res.content);
        copied = true;
      } catch {
        copied = false;
      }
      showToast(
        copied
          ? t.toastExportedAndCopied
          : fmt(t.toastExportedPath, { path: res.path }),
      );
    } catch (e) {
      showToast(fmt(t.toastExportFailed, { err: String(e) }));
    }
  };

  const handleCopyRawContent = async () => {
    if (!rawContent.trim()) {
      showToast(t.toastEmptyCannotCopy);
      return;
    }
    try {
      await navigator.clipboard.writeText(rawContent);
      showToast(fmt(t.toastCopiedRaw, { kind: rawKind }));
    } catch (e) {
      showToast(fmt(t.toastCopyFailed, { err: String(e) }));
    }
  };

  const displayedSongOffset =
    pendingSongOffset ?? playingSong?.meta.offset_ms ?? 0;
  const displayedGlobalOffset =
    pendingGlobalOffset ??
    getPlayerOffsetFromSettings(settings, activePlayerKey);

  const handleOffsetChange = (delta: number) => {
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

  const handleInspectLocalSong = (folderName: string) => {
    invoke<LoadedSong>("inspect_local_song", { folderName })
      .then((loaded) => {
        setEditingSong(
          playingSong && loaded.folder_path === playingSong.folder_path
            ? null
            : loaded,
        );
        if (tab === "search" || tab === "settings") {
          setTab("lyrics");
        }
      })
      .catch((e) => showToast(fmt(t.toastLoadSongFailed, { err: String(e) })));
  };

  const handlePlayLocalSong = (folderName: string) => {
    invoke<LoadedSong>("load_local_song", { folderName })
      .then((loaded) => {
        setEditingSong(null);
        setManualPlayingOverride(
          Boolean(player?.connected && player.title.trim() && !matchesPlayingTrack(player, loaded.meta)),
        );
        showToast(fmt(t.toastSwitchedOverlay, { title: loaded.meta.title }));
      })
      .catch((err) =>
        showToast(fmt(t.toastLoadSongFailed, { err: String(err) })),
      );
  };

  const activePlayerDisplayName =
    activePlayerKey === "applemusic"
      ? t.smtcApple
      : activePlayerKey === "qqmusic"
        ? t.smtcQQ
        : activePlayerKey === "cloudmusic"
          ? t.smtcNetEase
          : t.playerOtherLabel;

  const progressPct =
    player && player.duration_ms > 0
      ? Math.min(100, (displayPosMs / player.duration_ms) * 100)
      : 0;

  if (modeTransition === "switching-zoom") {
    return <div className="mode-switching-veil" />;
  }

  if (viewMode === "viewing" && settings) {
    return (
      <>
        <ViewingMode
          song={playingSong}
          player={player}
          settings={settings}
          coverSrc={coverSrc}
          coverFailed={coverFailed}
          onCoverError={onCoverError}
          clockRef={clockRef}
          wakeRef={viewingWakeRef}
          t={t}
          exiting={modeTransition === "exiting-viewing"}
          onExitViewing={handleExitViewingMode}
          onToggleOverlayVisible={() => invoke("toggle_overlay_visible")}
        />
        {toast && <div className="toast">{toast}</div>}
      </>
    );
  }

  return (
    <div
      className={`app-layout ${modeTransition === "exiting-edit" ? "studio-exiting" : ""}`}
    >
      <Sidebar
        tab={tab}
        onSelectTab={setTab}
        settings={settings}
        player={player}
        song={song}
        playingSong={playingSong}
        localSongs={localSongs}
        displayPosMs={displayPosMs}
        progressPct={progressPct}
        coverSrc={coverSrc}
        coverFailed={coverFailed}
        onCoverError={onCoverError}
        displayedSongOffset={displayedSongOffset}
        pendingSongOffset={pendingSongOffset}
        onSongOffsetChange={handleOffsetChange}
        activePlayerDisplayName={activePlayerDisplayName}
        displayedGlobalOffset={displayedGlobalOffset}
        pendingGlobalOffset={pendingGlobalOffset}
        onGlobalOffsetChange={handlePlayerGlobalOffsetChange}
        playingLibRowRef={playingLibRowRef}
        jumpFlash={jumpFlash}
        canReturnToPlaying={canReturnToPlaying}
        onReturnToPlaying={handleReturnToPlaying}
        onJumpToPlaying={handleJumpToPlayingInLibrary}
        onInspectLocalSong={handleInspectLocalSong}
        onPlayLocalSong={handlePlayLocalSong}
        t={t}
      />

      <main className="main-area">
        <MainTopbar
          song={song}
          settings={settings}
          fetchStatus={fetchStatus}
          topbarToolsOpen={topbarToolsOpen}
          topbarToolsRef={topbarToolsRef}
          onToggleTopbarTools={() => setTopbarToolsOpen((v) => !v)}
          onSetUiScalePct={setUiScalePct}
          onEnterViewingMode={handleEnterViewingMode}
          t={t}
        />

        <div ref={contentScrollRef} className="content-scroll">
          {canReturnToPlaying &&
            (tab === "lyrics" || tab === "files" || tab === "search") && (
              <div className="detached-banner">
                <span>
                  {fmt(t.detachedEditingHint, {
                    title: manualPlayingOverride
                      ? player?.title || "—"
                      : playingSong?.meta.title || player?.title || "—",
                  })}
                </span>
                <button
                  type="button"
                  className="btn sm primary"
                  onClick={handleReturnToPlaying}
                >
                  {t.returnToPlayingBtn}
                </button>
              </div>
            )}

          {tab === "lyrics" && (
            <LyricsTab
              song={song}
              player={player}
              activeIdx={activeIdx}
              activeRowRef={activeRowRef}
              onSelectTab={setTab}
              onRegenerateRuby={handleRegenerateRuby}
              onRegenerateRomaji={handleRegenerateRomaji}
              onExportTransTemplate={handleExportTransTemplate}
              onToggleNoLyrics={handleToggleNoLyrics}
              onFixMismatchLine={handleFixMismatchLine}
              onEditRuby={setEditingRuby}
              t={t}
            />
          )}

          {tab === "search" && (
            <SearchTab
              searchQuery={searchQuery}
              onSearchQueryChange={setSearchQuery}
              searching={searching}
              onSearch={handleSearch}
              candidates={candidates}
              applyingId={applyingId}
              expandedPreviewKey={expandedPreviewKey}
              previewLoadingKey={previewLoadingKey}
              previewCache={previewCache}
              onTogglePreview={handleTogglePreview}
              onApplyCandidate={handleApplyCandidate}
              t={t}
            />
          )}

          {tab === "files" && (
            <FilesTab
              song={song}
              player={player}
              rawKind={rawKind}
              onRawKindChange={setRawKind}
              rawBusy={!draft || saving}
              onReloadRaw={() => {
                if (saving || (drafts.current.has(rawKey) && !window.confirm(t.discardDraft))) return;
                updateDraft();
                setRaw(null);
                setReloadToken(n => n + 1);
              }}
              rawContent={rawContent}
              onRawContentChange={setRawContent}
              onExportTransTemplate={handleExportTransTemplate}
              onCopyRawContent={handleCopyRawContent}
              onSaveRawFile={handleSaveRawFile}
              importTitle={importTitle}
              onImportTitleChange={setImportTitle}
              importArtist={importArtist}
              onImportArtistChange={setImportArtist}
              importSlot={importSlot}
              onImportSlotChange={setImportSlot}
              importText={importText}
              onImportTextChange={setImportText}
              importRoma={importRoma}
              onImportRomaChange={setImportRoma}
              importTrans={importTrans}
              onImportTransChange={setImportTrans}
              onFileUpload={handleFileUpload}
              importBusy={importBusy}
              onImportLrc={handleImportLrc}
              onMarkImportNoLyrics={handleMarkImportNoLyrics}
              t={t}
            />
          )}

          {tab === "settings" && settings && (
            <SettingsTab
              settings={settings}
              player={player}
              systemFonts={systemFonts}
              onSaveSettings={saveSettings}
              onSetUiScalePct={setUiScalePct}
              onShowToast={showToast}
              t={t}
            />
          )}
        </div>
      </main>

      {editingRuby && (
        <RubyEditModal
          editingRuby={editingRuby}
          onChange={setEditingRuby}
          onClose={() => setEditingRuby(null)}
          onSave={handleSaveRubyModal}
          t={t}
        />
      )}

      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}
