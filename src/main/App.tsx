import React, { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  AlertTriangle,
  ChevronLeft,
  ChevronRight,
  Eye,
  EyeOff,
  FolderOpen,
  Lock,
  Maximize2,
  Minus,
  Square,
  Unlock,
  X,
} from "lucide-react";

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
  OverlaySettings,
  PlayerSnapshot,
  PlayerTickPayload,
  SearchCandidate,
  SongMeta,
} from "../shared/types";
import { FilesTab, type RawFileKind } from "./components/FilesTab";
import { LyricsTab, type EditingRubyState } from "./components/LyricsTab";
import { RubyEditModal } from "./components/RubyEditModal";
import { SearchTab } from "./components/SearchTab";
import { SettingsTab } from "./components/SettingsTab";
import { Sidebar, type TabId } from "./components/Sidebar";
import { ViewingMode, type LiveClockRef } from "./ViewingMode";

function detectPlayerKeyClient(appId: string | undefined | null): string {
  const lower = (appId || "").toLowerCase();
  if (lower.includes("qqmusic")) return "qqmusic";
  if (lower.includes("cloudmusic") || lower.includes("netease"))
    return "cloudmusic";
  if (
    lower.includes("applemusic") ||
    lower.includes("appleinc.applemusic") ||
    lower.includes("itunes")
  ) {
    return "applemusic";
  }
  return "other";
}

function getPlayerOffsetFromSettings(
  settings: AppSettings | null,
  key: string,
): number {
  if (!settings) return 0;
  const po = settings.player_offsets;
  if (po) {
    if (key === "qqmusic") return po.qqmusic ?? 0;
    if (key === "cloudmusic") return po.cloudmusic ?? 0;
    if (key === "applemusic") return po.applemusic ?? 0;
    if ((po.other ?? 0) !== 0) return po.other;
  }
  return settings.global_offset_ms ?? 0;
}

const GENERIC_ARTIST_RE =
  /^(?:various\s*artists?|various|v\.?\s*a\.?|unknown(?:\s*artist)?|群星|华语群星|欧美群星|日本群星|日韩群星|韩国群星|纯音乐群星|网络群星|动漫群星|影视群星|合辑|未知歌手|未知艺术家|佚名)$/i;

function buildCleanSearchBoxText(title: string, artist: string): string {
  let cleanTitle = title
    .replace(
      /\s*[(\[（【]\s*(?:feat\.?|ft\.?|featuring|prod\.?|cv\s*[:：]|with\s+)[^)\]）】]*[)\]）】]/gi,
      "",
    )
    .replace(/\s*[(（][^()（）]{3,}[)）]\s*$/, "")
    .trim();
  if (!cleanTitle) cleanTitle = title.trim();

  const firstArtist = artist
    .split(/[/、&,;×]/)
    .map((part) =>
      part.replace(/\s*[(\[（【][^)\]）】]*[)\]）】]/g, "").trim(),
    )
    .find((t) => t.length > 0 && !GENERIC_ARTIST_RE.test(t));

  return firstArtist ? `${cleanTitle} ${firstArtist}` : cleanTitle;
}

function parseFileNameMeta(fileName: string): {
  artist?: string;
  title?: string;
} {
  const stem = fileName
    .replace(/\.(lrc|qrc|txt)$/i, "")
    .replace(/\s*-\s*_qm$/i, "")
    .replace(/_qm$/i, "")
    .replace(/\s*-\s*\d+\s*$/i, "")
    .trim();
  if (!stem) return {};
  const sepIdx = stem.indexOf(" - ");
  if (sepIdx > 0) {
    const artist = stem.slice(0, sepIdx).trim();
    const title = stem.slice(sepIdx + 3).trim();
    return { artist: artist || undefined, title: title || undefined };
  }
  return { title: stem };
}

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
  const [rawContent, setRawContent] = useState("");
  const [importText, setImportText] = useState("");
  const [importTitle, setImportTitle] = useState("");
  const [importArtist, setImportArtist] = useState("");

  // Ruby inline edit modal & fonts
  const [editingRuby, setEditingRuby] = useState<EditingRubyState | null>(null);
  const [systemFonts, setSystemFonts] = useState<string[]>([]);
  const [coverFailed, setCoverFailed] = useState(false);

  const coverSrc =
    player?.thumbnail_data_url || playingSong?.meta.cover_url || "";
  useEffect(() => {
    setCoverFailed(false);
  }, [coverSrc]);

  const contentScrollRef = useRef<HTMLDivElement | null>(null);
  const activeRowRef = useRef<HTMLDivElement | null>(null);
  const playingLibRowRef = useRef<HTMLDivElement | null>(null);
  const toastTimer = useRef<number | null>(null);
  const flashTimer = useRef<number | null>(null);
  const [jumpFlash, setJumpFlash] = useState(false);

  const handleJumpToPlayingInLibrary = () => {
    if (!playingSong) return;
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
      if (ev.payload.title) {
        setSearchQuery(
          buildCleanSearchBoxText(ev.payload.title, ev.payload.artist),
        );
        setImportTitle(ev.payload.title);
        setImportArtist(ev.payload.artist);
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
    if (tab !== "files" || !song) return;
    invoke<string>("read_raw_companion_file", {
      fileKind: rawKind,
      folderPath: song.folder_path,
    })
      .then((text) => setRawContent(text))
      .catch(() => setRawContent(""));
  }, [tab, rawKind, song?.folder_path, song?.meta.updated_at]);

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
      // Keep Viewing Mode locked to 1.0 native zoom even when toggling settings inside Viewing Mode
      if (viewModeRef.current === "viewing") {
        await invoke("set_main_window_zoom_override", { zoom: 1.0 }).catch(
          () => {},
        );
      }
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

  // Ctrl + ± / 0 / Wheel zoom for Edit Mode (skipped in Viewing Mode, which has its own scaling)
  const settingsRef = useRef<AppSettings | null>(null);
  settingsRef.current = settings;
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (viewModeRef.current === "viewing") return;
      if (!e.ctrlKey || e.altKey || e.shiftKey) return;
      const cur = settingsRef.current;
      if (!cur) return;
      const curPct = Math.round((cur.ui_scale || 1) * 100);
      if (e.key === "=" || e.key === "+") {
        e.preventDefault();
        const next = Math.min(180, curPct + 10);
        saveSettings({ ...cur, ui_scale: Number((next / 100).toFixed(2)) });
      } else if (e.key === "-") {
        e.preventDefault();
        const next = Math.max(85, curPct - 10);
        saveSettings({ ...cur, ui_scale: Number((next / 100).toFixed(2)) });
      } else if (e.key === "0") {
        e.preventDefault();
        saveSettings({ ...cur, ui_scale: 1.0 });
      }
    };
    const onWheel = (e: WheelEvent) => {
      if (viewModeRef.current === "viewing") return;
      if (!e.ctrlKey) return;
      e.preventDefault();
      const cur = settingsRef.current;
      if (!cur) return;
      const curPct = Math.round((cur.ui_scale || 1) * 100);
      const delta = e.deltaY < 0 ? 5 : -5;
      const next = Math.max(85, Math.min(180, curPct + delta));
      saveSettings({ ...cur, ui_scale: Number((next / 100).toFixed(2)) });
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("wheel", onWheel);
    };
  }, []);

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

  const handleImportLrc = async () => {
    if (!importText.trim()) {
      showToast(t.toastPasteLrcFirst);
      return;
    }
    const title =
      importTitle.trim() || player?.title || t.manualImportDefaultTitle;
    const artist = importArtist.trim() || player?.artist || "";
    try {
      await invoke("import_local_lrc", {
        rawContent: importText,
        title,
        artist,
      });
      setImportText("");
      setEditingSong(null);
      showToast(t.toastImported);
      setTab("lyrics");
    } catch (e) {
      showToast(fmt(t.toastImportFailed, { err: String(e) }));
    }
  };

  const handleFileUpload = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;

    const guessed = parseFileNameMeta(file.name);
    const isQrc = /\.qrc$/i.test(file.name);

    try {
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

      if (isQrc || hasBinary) {
        const res = await invoke<{
          content: string;
          title?: string | null;
          artist?: string | null;
          album?: string | null;
          line_count: number;
          is_verbatim: boolean;
        }>("decrypt_local_qrc", { bytes: Array.from(bytes) });
        setImportText(res.content);
        if (!importTitle) setImportTitle(res.title || guessed.title || "");
        if (!importArtist) setImportArtist(res.artist || guessed.artist || "");
        showToast(fmt(t.toastQrcDecrypted, { count: res.line_count }));
      } else {
        const text = new TextDecoder("utf-8").decode(bytes);
        setImportText(text);
        if (!importTitle && guessed.title) setImportTitle(guessed.title);
        if (!importArtist && guessed.artist) setImportArtist(guessed.artist);
      }
    } catch (err) {
      showToast(fmt(t.toastQrcDecryptFailed, { err: String(err) }));
    }
  };

  const syncAfterEdit = (reloaded: LoadedSong) => {
    if (editingSong) setEditingSong(reloaded);
  };

  const handleSaveRawFile = async () => {
    if (!song) return;
    try {
      const reloaded = await invoke<LoadedSong>("save_raw_companion_file", {
        fileKind: rawKind,
        content: rawContent,
        folderPath: song.folder_path,
      });
      syncAfterEdit(reloaded);
      showToast(fmt(t.toastSavedRaw, { kind: rawKind }));
    } catch (e) {
      showToast(fmt(t.toastSaveFailed, { err: String(e) }));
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
      setRawContent(res.content);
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
          onCoverError={() => setCoverFailed(true)}
          clockRef={clockRef}
          t={t}
          exiting={modeTransition === "exiting-viewing"}
          onExitViewing={handleExitViewingMode}
          onPatchOverlay={(patch: Partial<OverlaySettings>) =>
            saveSettings({
              ...settings,
              overlay: { ...settings.overlay, ...patch },
            })
          }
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
        onCoverError={() => setCoverFailed(true)}
        displayedSongOffset={displayedSongOffset}
        pendingSongOffset={pendingSongOffset}
        onSongOffsetChange={handleOffsetChange}
        activePlayerDisplayName={activePlayerDisplayName}
        displayedGlobalOffset={displayedGlobalOffset}
        pendingGlobalOffset={pendingGlobalOffset}
        onGlobalOffsetChange={handlePlayerGlobalOffsetChange}
        playingLibRowRef={playingLibRowRef}
        jumpFlash={jumpFlash}
        onJumpToPlaying={handleJumpToPlayingInLibrary}
        onInspectLocalSong={handleInspectLocalSong}
        onPlayLocalSong={handlePlayLocalSong}
        t={t}
      />

      <main className="main-area">
        <header
          className="topbar"
          data-tauri-drag-region
          onDoubleClick={(e) => {
            if ((e.target as HTMLElement).closest("button, input") === null) {
              getCurrentWindow().toggleMaximize().catch(() => {});
            }
          }}
        >
          <div className="topbar-left" data-tauri-drag-region>
            <span className="topbar-title" data-tauri-drag-region>
              {song ? song.meta.title : t.noLyricsLoaded}
            </span>
            {song && <span className="badge info">{song.meta.source}</span>}
            {song?.has_ruby_warnings && (
              <span className="badge err">
                <AlertTriangle size={11} /> {t.rubyNeedsFixBadge}
              </span>
            )}
            {fetchStatus === "loading" && (
              <span className="badge warn">{t.matchingBadge}</span>
            )}
          </div>

          <div className="topbar-actions">
            {/* Collapsible floating toolbar anchor (opens as a sleek glass overlay to the left of [<]) */}
            <div ref={topbarToolsRef} className="topbar-tools-anchor">
              <div
                className={`topbar-floating-drawer ${topbarToolsOpen ? "open" : ""}`}
              >
                {song && (
                  <button
                    type="button"
                    className="topbar-icon-btn"
                    title={t.openSongFolderTitle}
                    onClick={() =>
                      invoke("open_path_in_explorer", { path: song.folder_path })
                    }
                  >
                    <FolderOpen size={14} />
                  </button>
                )}
                {settings && (
                  <>
                    <div className="pill-group" title={t.uiZoomTooltip}>
                      <button
                        type="button"
                        className="btn"
                        onClick={() =>
                          setUiScalePct(
                            Math.round((settings.ui_scale || 1) * 100) - 10,
                          )
                        }
                      >
                        A-
                      </button>
                      <button
                        type="button"
                        className="btn"
                        style={{ minWidth: 40, justifyContent: "center" }}
                        title={t.uiZoomResetTooltip}
                        onClick={() => setUiScalePct(100)}
                      >
                        {Math.round((settings.ui_scale || 1) * 100)}%
                      </button>
                      <button
                        type="button"
                        className="btn"
                        onClick={() =>
                          setUiScalePct(
                            Math.round((settings.ui_scale || 1) * 100) + 10,
                          )
                        }
                      >
                        A+
                      </button>
                    </div>

                    <button
                      type="button"
                      className={`topbar-icon-btn ${settings.overlay.visible ? "active" : ""}`}
                      title={`${t.overlayBtn} — ${t.overlayToggleTitle}`}
                      onClick={() => invoke("toggle_overlay_visible")}
                    >
                      {settings.overlay.visible ? (
                        <Eye size={14} />
                      ) : (
                        <EyeOff size={14} />
                      )}
                    </button>
                    <button
                      type="button"
                      className={`topbar-icon-btn ${settings.overlay.locked ? "active" : ""}`}
                      title={`${settings.overlay.locked ? t.lockedBtn : t.lockBtn} — ${t.overlayLockTitle}`}
                      onClick={() => invoke("toggle_overlay_lock")}
                    >
                      {settings.overlay.locked ? (
                        <Lock size={14} />
                      ) : (
                        <Unlock size={14} />
                      )}
                    </button>
                  </>
                )}
              </div>

              <button
                type="button"
                className={`topbar-icon-btn ${topbarToolsOpen ? "active" : ""}`}
                title={topbarToolsOpen ? t.hidePreviewBtn : t.navSettings}
                onClick={() => setTopbarToolsOpen((v) => !v)}
              >
                {topbarToolsOpen ? (
                  <ChevronRight size={15} />
                ) : (
                  <ChevronLeft size={15} />
                )}
              </button>
            </div>

            {/* Always-visible compact icon button for Viewing Mode */}
            {settings && (
              <button
                type="button"
                className="topbar-icon-btn accent"
                title={t.switchToViewingBtn}
                onClick={handleEnterViewingMode}
              >
                <Maximize2 size={14} />
              </button>
            )}

            <div className="win-controls">
              <button
                type="button"
                className="win-ctrl-btn"
                onClick={() => getCurrentWindow().minimize().catch(() => {})}
                aria-label="Minimize"
              >
                <Minus size={14} />
              </button>
              <button
                type="button"
                className="win-ctrl-btn"
                onClick={() => getCurrentWindow().toggleMaximize().catch(() => {})}
                aria-label="Maximize"
              >
                <Square size={11} />
              </button>
              <button
                type="button"
                className="win-ctrl-btn close"
                onClick={() => getCurrentWindow().close().catch(() => {})}
                aria-label="Close"
              >
                <X size={14} />
              </button>
            </div>
          </div>
        </header>

        <div ref={contentScrollRef} className="content-scroll">
          {isDetachedEditing && (tab === "lyrics" || tab === "files") && (
            <div className="detached-banner">
              <span>
                {fmt(t.detachedEditingHint, {
                  title: playingSong?.meta.title || player?.title || "—",
                })}
              </span>
              <button
                type="button"
                className="btn sm primary"
                onClick={() => setEditingSong(null)}
              >
                {t.returnToPlayingBtn}
              </button>
            </div>
          )}

          {tab === "lyrics" && (
            <LyricsTab
              song={song}
              activeIdx={activeIdx}
              activeRowRef={activeRowRef}
              onSelectTab={setTab}
              onRegenerateRuby={handleRegenerateRuby}
              onRegenerateRomaji={handleRegenerateRomaji}
              onExportTransTemplate={handleExportTransTemplate}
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
              rawContent={rawContent}
              onRawContentChange={setRawContent}
              onExportTransTemplate={handleExportTransTemplate}
              onCopyRawContent={handleCopyRawContent}
              onSaveRawFile={handleSaveRawFile}
              importTitle={importTitle}
              onImportTitleChange={setImportTitle}
              importArtist={importArtist}
              onImportArtistChange={setImportArtist}
              importText={importText}
              onImportTextChange={setImportText}
              onFileUpload={handleFileUpload}
              onImportLrc={handleImportLrc}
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
