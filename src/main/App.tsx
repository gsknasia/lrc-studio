import React, { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  AlertTriangle,
  Eye,
  EyeOff,
  FileCode2,
  FolderOpen,
  Languages,
  LocateFixed,
  Lock,
  Maximize2,
  Music2,
  Play,
  RefreshCw,
  Search,
  Settings,
  Sparkles,
  Unlock,
  Upload,
} from "lucide-react";

import { fmt, getMessages, type Messages } from "../shared/i18n";
import {
  buildRenderSegments,
  findActiveLineIndex,
  formatCssFontFamily,
  formatTimeClock,
} from "../shared/lyricRender";
import type {
  AppSettings,
  InitialStatePayload,
  LoadedSong,
  LyricPreviewPayload,
  OverlaySettings,
  PlayerSnapshot,
  PlayerTickPayload,
  RubySpan,
  SearchCandidate,
  SongMeta,
} from "../shared/types";
import { ViewingMode, type LiveClockRef } from "./ViewingMode";

type TabId = "lyrics" | "search" | "files" | "settings";
type RawFileKind = "lyric" | "trans" | "ruby" | "roma";

function detectPlayerKeyClient(appId: string | undefined | null): string {
  const lower = (appId || "").toLowerCase();
  if (lower.includes("qqmusic")) return "qqmusic";
  if (lower.includes("cloudmusic") || lower.includes("netease")) return "cloudmusic";
  if (lower.includes("applemusic") || lower.includes("appleinc.applemusic") || lower.includes("itunes")) {
    return "applemusic";
  }
  return "other";
}

function getPlayerOffsetFromSettings(settings: AppSettings | null, key: string): number {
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

interface EditingRubyState {
  lineIndex: number;
  ruby: RubySpan;
  newReading: string;
  saveGlobal: boolean;
}

interface FontSizeControlProps {
  label?: string;
  value: number;
  min: number;
  max: number;
  unit?: string;
  inline?: boolean;
  inputTitle?: string;
  onCommit: (next: number) => void;
}

function FontSizeControl({
  label,
  value,
  min,
  max,
  unit = "px",
  inline = false,
  inputTitle,
  onCommit,
}: FontSizeControlProps) {
  const [draft, setDraft] = useState(String(value));

  useEffect(() => {
    setDraft(String(value));
  }, [value]);

  const commitDraft = () => {
    const parsed = Math.round(Number(draft));
    if (!Number.isFinite(parsed) || draft.trim() === "") {
      setDraft(String(value));
      return;
    }
    const clamped = Math.max(min, Math.min(max, parsed));
    setDraft(String(clamped));
    if (clamped !== value) {
      onCommit(clamped);
    }
  };

  const numBox = (
    <div className="size-input-wrap">
      <input
        type="number"
        className="size-num-input"
        min={min}
        max={max}
        value={draft}
        title={inputTitle ?? `${min}~${max}`}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            commitDraft();
            (e.currentTarget as HTMLInputElement).blur();
          } else if (e.key === "Escape") {
            setDraft(String(value));
            (e.currentTarget as HTMLInputElement).blur();
          }
        }}
        onBlur={commitDraft}
      />
      <span className="size-unit">{unit}</span>
    </div>
  );

  if (inline) {
    return (
      <div className="inline-size-ctrl">
        <input
          type="range"
          min={min}
          max={max}
          value={value}
          onChange={(e) => onCommit(Number(e.target.value))}
        />
        {numBox}
      </div>
    );
  }

  return (
    <div className="field">
      <div className="size-field-head">
        {label && <label>{label}</label>}
        {numBox}
      </div>
      <input
        type="range"
        min={min}
        max={max}
        value={value}
        onChange={(e) => onCommit(Number(e.target.value))}
      />
    </div>
  );
}

function ToggleSwitch({
  checked,
  onChange,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <label className="switch">
      <input
        type="checkbox"
        checked={checked}
        onChange={(e) => onChange(e.target.checked)}
      />
      <span className="switch-track" />
    </label>
  );
}

interface FontPickerProps {
  label?: string;
  value: string;
  fonts: string[];
  t: Messages;
  onChange: (next: string) => void;
}

function FontPicker({ label, value, fonts, t, onChange }: FontPickerProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const wrapRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onDocClick = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onDocClick);
    return () => document.removeEventListener("mousedown", onDocClick);
  }, [open]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return fonts;
    return fonts.filter((f) => f.toLowerCase().includes(q));
  }, [fonts, query]);

  const primaryDisplay = value.split(",")[0].replace(/^['"]|['"]$/g, "").trim() || value;

  return (
    <div className="field font-picker" ref={wrapRef}>
      {label && <label>{label}</label>}
      <button
        type="button"
        className={`font-picker-trigger ${open ? "open" : ""}`}
        onClick={() => {
          setOpen((prev) => !prev);
          setQuery("");
        }}
      >
        <span
          className="font-picker-val"
          style={{ fontFamily: formatCssFontFamily(value) }}
        >
          {primaryDisplay}
        </span>
        <span style={{ fontSize: 10, color: "var(--muted)" }}>▼</span>
      </button>

      {open && (
        <div className="font-picker-popover">
          <input
            className="input"
            autoFocus
            placeholder={fmt(t.fontSearchPlaceholder, { count: fonts.length })}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && query.trim()) {
                const pick = filtered[0] ?? query.trim();
                onChange(pick);
                setOpen(false);
              } else if (e.key === "Escape") {
                setOpen(false);
              }
            }}
          />
          <div className="font-picker-list">
            {filtered.length === 0 ? (
              <button
                type="button"
                className="font-picker-option"
                onClick={() => {
                  if (query.trim()) onChange(query.trim());
                  setOpen(false);
                }}
              >
                {fmt(t.fontCustomApply, { query })}
              </button>
            ) : (
              filtered.map((f) => {
                const selected = primaryDisplay.toLowerCase() === f.toLowerCase();
                return (
                  <button
                    key={f}
                    type="button"
                    className={`font-picker-option ${selected ? "selected" : ""}`}
                    onClick={() => {
                      onChange(f);
                      setOpen(false);
                    }}
                  >
                    <span style={{ fontFamily: formatCssFontFamily(f) }}>{f}</span>
                    <span
                      style={{
                        fontFamily: formatCssFontFamily(f),
                        fontSize: 12,
                        color: "var(--muted)",
                      }}
                    >
                      {t.fontPreviewSample}
                    </span>
                  </button>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
}

const GENERIC_ARTIST_RE =
  /^(?:various\s*artists?|various|v\.?\s*a\.?|unknown(?:\s*artist)?|群星|华语群星|欧美群星|日本群星|日韩群星|韩国群星|纯音乐群星|网络群星|动漫群星|影视群星|合辑|未知歌手|未知艺术家|佚名)$/i;

function buildCleanSearchBoxText(title: string, artist: string): string {
  // Strip (feat. ...), (Prod. ...), (CV: ...) and trailing QQ translated parens
  let cleanTitle = title
    .replace(/\s*[(\[（【]\s*(?:feat\.?|ft\.?|featuring|prod\.?|cv\s*[:：]|with\s+)[^)\]）】]*[)\]）】]/gi, "")
    .replace(/\s*[(（][^()（）]{3,}[)）]\s*$/, "")
    .trim();
  if (!cleanTitle) cleanTitle = title.trim();

  // Pick the first real artist token (skipping `Various Artists`, `群星`, `V.A.`, etc.)
  const firstArtist = artist
    .split(/[/、&,;×]/)
    .map((part) => part.replace(/\s*[(\[（【][^)\]）】]*[)\]）】]/g, "").trim())
    .find((t) => t.length > 0 && !GENERIC_ARTIST_RE.test(t));

  return firstArtist ? `${cleanTitle} ${firstArtist}` : cleanTitle;
}

export default function App() {
  const [viewMode, setViewMode] = useState<"edit" | "viewing">("edit");
  const [tab, setTab] = useState<TabId>("lyrics");
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [player, setPlayer] = useState<PlayerSnapshot | null>(null);
  const [playingSong, setPlayingSong] = useState<LoadedSong | null>(null);
  const [editingSong, setEditingSong] = useState<LoadedSong | null>(null);
  const [localSongs, setLocalSongs] = useState<SongMeta[]>([]);
  const [fetchStatus, setFetchStatus] = useState("idle");
  const [displayPosMs, setDisplayPosMs] = useState(0);
  const [toast, setToast] = useState<string | null>(null);

  // Live 120fps monotonic clock ref shared with ViewingMode
  const clockRef = useRef<LiveClockRef>({
    basePosMs: 0,
    basePerfMs: performance.now(),
    isPlaying: false,
    effectiveOffsetMs: 0,
    durationMs: 0,
  });

  // Optimistic debounced offsets (zero rapid-click snapback!)
  const [pendingSongOffset, setPendingSongOffset] = useState<number | null>(null);
  const [pendingGlobalOffset, setPendingGlobalOffset] = useState<number | null>(null);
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

  // Clear pending song offset when switching to another playing song
  useEffect(() => {
    if (songOffsetTimerRef.current) {
      window.clearTimeout(songOffsetTimerRef.current);
      songOffsetTimerRef.current = null;
    }
    pendingSongOffsetRef.current = null;
    setPendingSongOffset(null);
  }, [playingSong?.folder_path]);

  // Clear pending global offset when active player changes
  useEffect(() => {
    if (globalOffsetTimerRef.current) {
      window.clearTimeout(globalOffsetTimerRef.current);
      globalOffsetTimerRef.current = null;
    }
    pendingGlobalOffsetRef.current = null;
    setPendingGlobalOffset(null);
  }, [activePlayerKey]);

  // Active song shown & edited in Main Window (follows playingSong unless detached via sidebar click)
  const song = editingSong ?? playingSong;
  const isDetachedEditing = Boolean(
    editingSong && (!playingSong || editingSong.folder_path !== playingSong.folder_path),
  );
  const editingSongRef = useRef<LoadedSong | null>(null);
  useEffect(() => {
    editingSongRef.current = editingSong;
  }, [editingSong]);

  // Search tab state
  const [searchQuery, setSearchQuery] = useState("");
  const [searching, setSearching] = useState(false);
  const [candidates, setCandidates] = useState<SearchCandidate[]>([]);
  const [applyingId, setApplyingId] = useState<string | null>(null);
  const [expandedPreviewKey, setExpandedPreviewKey] = useState<string | null>(null);
  const [previewLoadingKey, setPreviewLoadingKey] = useState<string | null>(null);
  const [previewCache, setPreviewCache] = useState<Record<string, LyricPreviewPayload>>({});

  // Import & Raw file editor state
  const [rawKind, setRawKind] = useState<RawFileKind>("trans");
  const [rawContent, setRawContent] = useState("");
  const [importText, setImportText] = useState("");
  const [importTitle, setImportTitle] = useState("");
  const [importArtist, setImportArtist] = useState("");

  // Ruby inline edit modal
  const [editingRuby, setEditingRuby] = useState<EditingRubyState | null>(null);
  const [systemFonts, setSystemFonts] = useState<string[]>([]);
  const [coverFailed, setCoverFailed] = useState(false);

  const coverSrc = player?.thumbnail_data_url || playingSong?.meta.cover_url || "";
  useEffect(() => {
    setCoverFailed(false);
  }, [coverSrc]);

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

    const uTick = listen<PlayerTickPayload>("player-tick", (ev) => {
      const p = ev.payload;
      setPlayer((prev) => ({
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
      }));
      clockRef.current = {
        basePosMs: p.position_ms,
        basePerfMs: performance.now(),
        isPlaying: p.is_playing,
        effectiveOffsetMs: p.effective_offset_ms,
        durationMs: p.duration_ms,
      };
      setDisplayPosMs(Math.max(0, p.position_ms + p.effective_offset_ms));
    });

    const uMeta = listen<PlayerSnapshot>("player-meta-updated", (ev) => {
      setPlayer(ev.payload);
      if (ev.payload.title) {
        setSearchQuery(
          buildCleanSearchBoxText(ev.payload.title, ev.payload.artist),
        );
        setImportTitle(ev.payload.title);
        setImportArtist(ev.payload.artist);
      }
    });

    const uSong = listen<LoadedSong | null>("song-loaded", (ev) => {
      setPlayingSong(ev.payload);
      // If user was explicitly editing this same song, sync its copy too
      if (
        ev.payload &&
        editingSongRef.current &&
        editingSongRef.current.folder_path === ev.payload.folder_path
      ) {
        setEditingSong(ev.payload);
      }
    });

    const uLocalFileChanged = listen<string>("local-song-file-changed", (ev) => {
      const changedFolder = ev.payload;
      const curEdit = editingSongRef.current;
      if (curEdit && curEdit.folder_path === changedFolder) {
        invoke<LoadedSong>("inspect_local_song", {
          folderName: curEdit.meta.folder_name,
        })
          .then((reloaded) => setEditingSong(reloaded))
          .catch(() => {});
      }
    });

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

  // Apply custom UI font dynamically to main window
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

  // Load installed system fonts lazily when entering Settings tab
  useEffect(() => {
    if (tab !== "settings" || systemFonts.length > 0) return;
    invoke<string[]>("list_system_fonts")
      .then((list) => setSystemFonts(list))
      .catch(() => {});
  }, [tab, systemFonts.length]);

  // Load raw file content when switching to Files tab or changing kind/song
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

  // Gently keep active line visible in lyrics view (only when synced to playing track)
  useEffect(() => {
    if (tab === "lyrics" && !isDetachedEditing && activeRowRef.current) {
      activeRowRef.current.scrollIntoView({
        behavior: "smooth",
        block: "center",
      });
    }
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

  // Support standard Ctrl + / Ctrl - / Ctrl 0 and Ctrl + Wheel zoom in main window
  const settingsRef = useRef<AppSettings | null>(null);
  settingsRef.current = settings;
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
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
      const payload = await invoke<LyricPreviewPayload>("preview_search_candidate", {
        candidate: cand,
      });
      setPreviewCache((prev) => ({ ...prev, [key]: payload }));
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
    const title = importTitle.trim() || player?.title || t.manualImportDefaultTitle;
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

  const parseFileNameMeta = (fileName: string): { artist?: string; title?: string } => {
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
  };

  const handleFileUpload = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    // Reset input value so selecting the same file again still triggers onChange
    e.target.value = "";
    if (!file) return;

    const guessed = parseFileNameMeta(file.name);
    const isQrc = /\.qrc$/i.test(file.name);

    try {
      const buf = await file.arrayBuffer();
      const bytes = new Uint8Array(buf);

      // Check if file is binary or `.qrc`: route through Rust local QRC decryptor (supports QMC1+11B+3DES+Zlib, raw 3DES, hex, or plaintext)
      let hasBinary = false;
      for (let i = 0; i < Math.min(bytes.length, 256); i++) {
        const b = bytes[i];
        if (b === 0 || (b < 0x09) || (b > 0x0d && b < 0x20)) {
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
        if (!importTitle) {
          setImportTitle(res.title || guessed.title || "");
        }
        if (!importArtist) {
          setImportArtist(res.artist || guessed.artist || "");
        }
        showToast(fmt(t.toastQrcDecrypted, { count: res.line_count }));
      } else {
        const text = new TextDecoder("utf-8").decode(bytes);
        setImportText(text);
        if (!importTitle && guessed.title) {
          setImportTitle(guessed.title);
        }
        if (!importArtist && guessed.artist) {
          setImportArtist(guessed.artist);
        }
      }
    } catch (err) {
      showToast(fmt(t.toastQrcDecryptFailed, { err: String(err) }));
    }
  };

  const syncAfterEdit = (reloaded: LoadedSong) => {
    if (editingSong) {
      setEditingSong(reloaded);
    }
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
    pendingGlobalOffset ?? getPlayerOffsetFromSettings(settings, activePlayerKey);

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
        await invoke("set_song_offset", {
          offsetMs: toCommit,
          folderPath,
        });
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
      pendingGlobalOffsetRef.current ?? getPlayerOffsetFromSettings(settings, key);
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
        await invoke("set_player_global_offset", {
          playerKey: key,
          offsetMs: toCommit,
        });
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
          onExitViewing={() => setViewMode("edit")}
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
    <div className="app-layout">
      {/* Left Sidebar */}
      <aside className="sidebar">
        <div className="brand-bar">
          <div className="brand-title">
            <span className="brand-dot" />
            <span>LrcStudio</span>
          </div>
          <span className="badge info">Rust + Tauri</span>
        </div>

        {/* Now Playing SMTC Panel */}
        <div className="now-playing">
          <div className="np-header">
            <div className="np-cover">
              {coverSrc && !coverFailed ? (
                <img
                  src={coverSrc}
                  alt=""
                  referrerPolicy="no-referrer"
                  onError={() => setCoverFailed(true)}
                />
              ) : (
                <Music2 size={22} />
              )}
            </div>
            <div className="np-meta">
              <div className="np-title">
                {player?.connected && player.title
                  ? player.title
                  : t.waitingPlayback}
              </div>
              <div className="np-artist">
                {player?.connected && player.artist
                  ? player.artist
                  : t.openPlayerHint}
              </div>
              <div className="np-badges">
                <span className={`badge ${player?.connected ? "ok" : "warn"}`}>
                  {player?.connected
                    ? player.is_playing
                      ? t.statusPlaying
                      : t.statusPaused
                    : t.statusNoSmtc}
                </span>
                {playingSong && (
                  <span
                    className={`badge ${
                      playingSong.meta.lyric_type === "verbatim" ? "ok" : "info"
                    }`}
                  >
                    {playingSong.meta.lyric_type === "verbatim"
                      ? t.lyricTypeVerbatim
                      : playingSong.meta.lyric_type === "line"
                        ? t.lyricTypeLine
                        : t.lyricTypePlain}
                  </span>
                )}
              </div>
            </div>
          </div>

          <div className="progress-row">
            <div className="progress-bar-bg">
              <div
                className="progress-bar-fill"
                style={{ width: `${progressPct}%` }}
              />
            </div>
            <div className="progress-times">
              <span>{formatTimeClock(displayPosMs)}</span>
              <span>
                {player?.duration_ms
                  ? formatTimeClock(player.duration_ms)
                  : "--:--"}
              </span>
            </div>
          </div>

          {playingSong && (
            <div className="offset-row">
              <span className="offset-label-wrap">
                {fmt(t.offsetLabel, {
                  offset:
                    displayedSongOffset >= 0
                      ? `+${displayedSongOffset}`
                      : displayedSongOffset,
                })}
                {pendingSongOffset !== null && (
                  <span className="offset-pending-dot">· {t.offsetPendingHint}</span>
                )}
              </span>
              <div style={{ display: "flex", gap: 4, flexShrink: 0 }}>
                <button
                  className="btn sm"
                  onClick={() => handleOffsetChange(-100)}
                >
                  -100
                </button>
                <button
                  className="btn sm"
                  onClick={() => handleOffsetChange(100)}
                >
                  +100
                </button>
              </div>
            </div>
          )}

          {settings && (
            <div className="offset-row global-offset">
              <span className="offset-label-wrap">
                {fmt(t.playerGlobalOffsetLabel, {
                  player: activePlayerDisplayName,
                  offset:
                    displayedGlobalOffset >= 0
                      ? `+${displayedGlobalOffset}`
                      : displayedGlobalOffset,
                })}
                {pendingGlobalOffset !== null && (
                  <span className="offset-pending-dot">· {t.offsetPendingHint}</span>
                )}
              </span>
              <div style={{ display: "flex", gap: 4, flexShrink: 0 }}>
                <button
                  className="btn sm"
                  onClick={() => handlePlayerGlobalOffsetChange(-100)}
                >
                  -100
                </button>
                <button
                  className="btn sm"
                  onClick={() => handlePlayerGlobalOffsetChange(100)}
                >
                  +100
                </button>
              </div>
            </div>
          )}

          {!player?.connected && (
            <div className="smtc-hint">
              {t.smtcHintPrefix} <b>{t.smtcHintBold}</b> {t.smtcHintSuffix}
            </div>
          )}
        </div>

        {/* Navigation */}
        <div className="nav-tabs">
          <button
            className={`nav-btn ${tab === "lyrics" ? "active" : ""}`}
            onClick={() => setTab("lyrics")}
          >
            <Languages size={14} /> {t.navLyrics}
          </button>
          <button
            className={`nav-btn ${tab === "search" ? "active" : ""}`}
            onClick={() => setTab("search")}
          >
            <Search size={14} /> {t.navSearch}
          </button>
          <button
            className={`nav-btn ${tab === "files" ? "active" : ""}`}
            onClick={() => setTab("files")}
          >
            <FileCode2 size={14} /> {t.navFiles}
          </button>
          <button
            className={`nav-btn ${tab === "settings" ? "active" : ""}`}
            onClick={() => setTab("settings")}
          >
            <Settings size={14} /> {t.navSettings}
          </button>
        </div>

        {/* Local Library */}
        <div className="library-section">
          <div className="section-header">
            <span>{fmt(t.libraryTitle, { count: localSongs.length })}</span>
            <div style={{ display: "flex", gap: 4 }}>
              <button
                type="button"
                className="btn sm"
                disabled={!playingSong}
                title={t.jumpToPlayingTitle}
                onClick={handleJumpToPlayingInLibrary}
              >
                <LocateFixed size={12} />
              </button>
              <button
                type="button"
                className="btn sm"
                title={t.openLyricsRootTitle}
                onClick={() =>
                  settings &&
                  invoke("open_path_in_explorer", { path: settings.lyrics_dir })
                }
              >
                <FolderOpen size={12} />
              </button>
            </div>
          </div>
          <div className="library-list">
            {localSongs.length === 0 ? (
              <div style={{ color: "var(--muted)", fontSize: 12, padding: 8 }}>
                {t.libraryEmpty}
              </div>
            ) : (
              localSongs.map((item) => {
                const isEditingItem = song?.meta.folder_name === item.folder_name;
                const isPlayingItem = playingSong?.meta.folder_name === item.folder_name;
                return (
                  <div
                    key={item.folder_name}
                    ref={isPlayingItem ? playingLibRowRef : null}
                    className={`lib-row ${isEditingItem ? "editing" : ""} ${
                      isPlayingItem && jumpFlash ? "jump-flash" : ""
                    }`}
                  >
                    <button
                      type="button"
                      className="lib-item"
                      title={t.libraryEditTitle}
                      onClick={() =>
                        invoke<LoadedSong>("inspect_local_song", {
                          folderName: item.folder_name,
                        })
                          .then((loaded) => {
                            setEditingSong(
                              playingSong &&
                                loaded.folder_path === playingSong.folder_path
                                ? null
                                : loaded,
                            );
                            if (tab === "search" || tab === "settings") {
                              setTab("lyrics");
                            }
                          })
                          .catch((e) =>
                            showToast(
                              fmt(t.toastLoadSongFailed, { err: String(e) }),
                            ),
                          )
                      }
                    >
                      <div
                        className="lib-item-title"
                        title={
                          item.song_number != null
                            ? `#${String(item.song_number).padStart(5, "0")} ${item.title}`
                            : item.title
                        }
                      >
                        {item.song_number != null && (
                          <span className="lib-num">
                            #{String(item.song_number).padStart(5, "0")}
                          </span>
                        )}
                        {item.title}
                      </div>
                      <div className="lib-item-sub">
                        <span
                          className="lib-item-artist"
                          title={item.artist || t.unknownArtist}
                        >
                          {item.artist || t.unknownArtist}
                        </span>
                        <span className="lib-item-type">
                          {item.lyric_type === "verbatim"
                            ? t.lyricTypeVerbatim
                            : t.lyricTypeLine}
                        </span>
                      </div>
                    </button>
                    <button
                      type="button"
                      className={`lib-play-btn ${isPlayingItem ? "playing" : ""}`}
                      title={
                        isPlayingItem
                          ? t.libraryPlayingTitle
                          : t.libraryPlayTitle
                      }
                      onClick={(e) => {
                        e.stopPropagation();
                        invoke<LoadedSong>("load_local_song", {
                          folderName: item.folder_name,
                        })
                          .then((loaded) => {
                            setEditingSong(null);
                            showToast(
                              fmt(t.toastSwitchedOverlay, {
                                title: loaded.meta.title,
                              }),
                            );
                          })
                          .catch((err) =>
                            showToast(
                              fmt(t.toastLoadSongFailed, { err: String(err) }),
                            ),
                          );
                      }}
                    >
                      <Play
                        size={12}
                        fill={isPlayingItem ? "currentColor" : "none"}
                      />
                    </button>
                  </div>
                );
              })
            )}
          </div>
        </div>
      </aside>

      {/* Main Content Area */}
      <main className="main-area">
        <header className="topbar">
          <div className="topbar-left">
            <span className="topbar-title">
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
            {settings && (
              <button
                className="btn sm primary"
                onClick={() => setViewMode("viewing")}
              >
                <Maximize2 size={12} /> {t.switchToViewingBtn}
              </button>
            )}
            {song && (
              <button
                className="btn sm"
                title={t.openSongFolderTitle}
                onClick={() =>
                  invoke("open_path_in_explorer", { path: song.folder_path })
                }
              >
                <FolderOpen size={13} /> {t.lyricsFolderBtn}
              </button>
            )}
            {settings && (
              <>
                <div className="pill-group" title={t.uiZoomTooltip}>
                  <button
                    className="btn"
                    onClick={() =>
                      setUiScalePct(Math.round((settings.ui_scale || 1) * 100) - 10)
                    }
                  >
                    A-
                  </button>
                  <button
                    className="btn"
                    style={{ minWidth: 42, justifyContent: "center" }}
                    title={t.uiZoomResetTooltip}
                    onClick={() => setUiScalePct(100)}
                  >
                    {Math.round((settings.ui_scale || 1) * 100)}%
                  </button>
                  <button
                    className="btn"
                    onClick={() =>
                      setUiScalePct(Math.round((settings.ui_scale || 1) * 100) + 10)
                    }
                  >
                    A+
                  </button>
                </div>

                <div className="pill-group">
                  <button
                    className={`btn ${settings.overlay.visible ? "primary" : ""}`}
                    title={t.overlayToggleTitle}
                    onClick={() => invoke("toggle_overlay_visible")}
                  >
                    {settings.overlay.visible ? <Eye size={13} /> : <EyeOff size={13} />}
                    {t.overlayBtn}
                  </button>
                  <button
                    className={`btn ${settings.overlay.locked ? "primary" : ""}`}
                    title={t.overlayLockTitle}
                    onClick={() => invoke("toggle_overlay_lock")}
                  >
                    {settings.overlay.locked ? <Lock size={13} /> : <Unlock size={13} />}
                    {settings.overlay.locked ? t.lockedBtn : t.lockBtn}
                  </button>
                </div>
              </>
            )}
          </div>
        </header>

        <div className="content-scroll">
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

          {/* TAB 1: Lyrics & Ruby Inspector */}
          {tab === "lyrics" && (
            <>
              {!song ? (
                <div className="empty-state">
                  <Music2 size={40} opacity={0.5} />
                  <h3>{t.emptyLyricsTitle}</h3>
                  <p style={{ maxWidth: 440, lineHeight: 1.6 }}>
                    {t.emptyLyricsDesc}
                  </p>
                  <div style={{ display: "flex", gap: 8, marginTop: 8 }}>
                    <button
                      className="btn primary"
                      onClick={() => setTab("search")}
                    >
                      <Search size={14} /> {t.manualSearchBtn}
                    </button>
                    <button className="btn" onClick={() => setTab("files")}>
                      <Upload size={14} /> {t.importLocalLrcBtn}
                    </button>
                  </div>
                </div>
              ) : (
                <>
                  <div className="lyric-subbar">
                    <span style={{ color: "var(--muted)", fontSize: 12 }}>
                      {t.lyricSubbarHint}
                    </span>
                    <div className="pill-group">
                      <button
                        className="btn"
                        onClick={() => handleRegenerateRuby(false)}
                      >
                        <Sparkles size={12} /> {t.refreshRubyBtn}
                      </button>
                      <button
                        className="btn"
                        onClick={handleRegenerateRomaji}
                      >
                        <RefreshCw size={12} /> {t.syncRomajiBtn}
                      </button>
                      <button
                        className="btn primary"
                        onClick={handleExportTransTemplate}
                      >
                        <FileCode2 size={12} /> {t.aiTemplateBtn}
                      </button>
                    </div>
                  </div>

                  {song.has_ruby_warnings && (
                    <div className="warning-banner">
                      <span>
                        <AlertTriangle
                          size={14}
                          style={{ verticalAlign: "middle", marginRight: 6 }}
                        />
                        {t.rubyWarningText}
                      </span>
                      <button
                        className="btn sm"
                        onClick={() => handleRegenerateRuby(false)}
                      >
                        {t.regenerateAllRubyBtn}
                      </button>
                    </div>
                  )}

                  <div className="lyric-list">
                    {song.lines.map((line, i) => {
                      const isActive = i === activeIdx;
                      const isMismatch = line.ruby_status.status === "mismatch";
                      const segments = buildRenderSegments(line, true);

                      return (
                        <div
                          key={`${line.index}-${line.start_ms}`}
                          ref={isActive ? activeRowRef : null}
                          className={`lyric-row ${isActive ? "active" : ""} ${
                            isMismatch ? "mismatch" : ""
                          }`}
                        >
                          <div className="lyric-ts">
                            {formatTimeClock(line.start_ms)}
                          </div>
                          <div className="lyric-body">
                            <div className="lyric-orig">
                              {segments.map((seg, si) => {
                                if (seg.kind === "plain") {
                                  return (
                                    <span key={si}>
                                      {seg.chunks.map((c) => c.text).join("")}
                                    </span>
                                  );
                                }
                                return (
                                  <ruby
                                    key={si}
                                    className="studio-ruby"
                                    title={t.clickToEditRubyTitle}
                                    onClick={() =>
                                      setEditingRuby({
                                        lineIndex: line.index,
                                        ruby: seg.ruby,
                                        newReading: seg.reading,
                                        saveGlobal: false,
                                      })
                                    }
                                  >
                                    {seg.ruby.base}
                                    <rt className="studio-rt">
                                      {seg.reading}
                                    </rt>
                                  </ruby>
                                );
                              })}
                            </div>

                            {line.romaji && (
                              <div className="studio-roma">{line.romaji}</div>
                            )}
                            {line.translation && (
                              <div className="studio-trans">
                                {line.translation}
                              </div>
                            )}

                            {line.ruby_status.status === "mismatch" && (
                              <div className="mismatch-detail">
                                <div>
                                  <div>
                                    <b>{t.mismatchIntercepted}</b> — {t.mismatchExpected}
                                    {line.ruby_status.expected}
                                  </div>
                                  <div>
                                    {t.mismatchActual}
                                    {line.ruby_status.actual}
                                  </div>
                                </div>
                                <button
                                  className="btn sm"
                                  onClick={() =>
                                    handleFixMismatchLine(line.index)
                                  }
                                >
                                  {t.fixLineRubyBtn}
                                </button>
                              </div>
                            )}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </>
              )}
            </>
          )}

          {/* TAB 2: Multi-source Search */}
          {tab === "search" && (
            <div className="card">
              <div className="card-title">
                <span>{t.searchCardTitle}</span>
              </div>
              <div className="search-bar">
                <input
                  className="input"
                  placeholder={t.searchPlaceholder}
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  onKeyDown={(e) => e.key === "Enter" && handleSearch()}
                />
                <button
                  className="btn primary"
                  disabled={searching}
                  onClick={handleSearch}
                >
                  <Search size={14} /> {searching ? t.searching : t.search}
                </button>
              </div>

              <div className="candidate-list">
                {candidates.map((c) => {
                  const key = `${c.source}:${c.source_id}`;
                  const isPreviewOpen = expandedPreviewKey === key;
                  const isPreviewLoading = previewLoadingKey === key;
                  const preview = previewCache[key];
                  const issueText =
                    preview?.quality_issue === "unsynced"
                      ? t.previewIssueUnsynced
                      : preview?.quality_issue === "credits_only"
                        ? t.previewIssueCreditsOnly
                        : preview?.quality_issue === "instrumental"
                          ? t.previewIssueInstrumental
                          : preview?.quality_issue === "empty"
                            ? t.previewIssueEmpty
                            : null;

                  return (
                    <div key={key} className="candidate-card">
                      <div className="candidate-item">
                        <div>
                          <div style={{ fontWeight: 700, fontSize: 13 }}>
                            {c.title}{" "}
                            <span
                              style={{
                                color: "var(--muted)",
                                fontWeight: 500,
                                marginLeft: 6,
                              }}
                            >
                              — {c.artist}
                            </span>
                          </div>
                          <div
                            style={{
                              display: "flex",
                              gap: 6,
                              marginTop: 5,
                              alignItems: "center",
                              flexWrap: "wrap",
                            }}
                          >
                            <span
                              className={`badge ${
                                c.source === "qqmusic" ? "ok" : "info"
                              }`}
                            >
                              {c.source === "qqmusic"
                                ? t.sourceQQ
                                : c.source === "netease"
                                  ? t.sourceNetEase
                                  : t.sourceLrclib}
                            </span>
                            {c.has_verbatim_hint && (
                              <span className="badge ok">
                                {t.verbatimCapableBadge}
                              </span>
                            )}
                            {c.album && (
                              <span style={{ fontSize: 11, color: "var(--muted)" }}>
                                {t.albumPrefix}
                                {c.album}
                              </span>
                            )}
                            {c.duration_ms > 0 && (
                              <span style={{ fontSize: 11, color: "var(--muted)" }}>
                                {formatTimeClock(c.duration_ms)}
                              </span>
                            )}
                          </div>
                        </div>
                        <div style={{ display: "flex", gap: 6, flexShrink: 0 }}>
                          <button
                            type="button"
                            className={`btn ${isPreviewOpen ? "primary" : ""}`}
                            disabled={isPreviewLoading}
                            onClick={() => handleTogglePreview(c)}
                          >
                            <Eye size={13} />{" "}
                            {isPreviewLoading
                              ? t.previewLoading
                              : isPreviewOpen
                                ? t.hidePreviewBtn
                                : t.previewBtn}
                          </button>
                          <button
                            type="button"
                            className="btn primary"
                            disabled={applyingId === key}
                            onClick={() => handleApplyCandidate(c)}
                          >
                            {applyingId === key ? t.fetchingBtn : t.applyAndSaveBtn}
                          </button>
                        </div>
                      </div>

                      {isPreviewOpen && (
                        <div className="preview-panel">
                          {isPreviewLoading ? (
                            <div style={{ fontSize: 12, color: "var(--muted)" }}>
                              {t.previewLoading}
                            </div>
                          ) : preview ? (
                            <>
                              <div className="preview-meta-bar">
                                <span className="badge info">{preview.source}</span>
                                <span
                                  className={`badge ${
                                    preview.lyric_type === "verbatim"
                                      ? "ok"
                                      : preview.lyric_type === "plain"
                                        ? "warn"
                                        : "info"
                                  }`}
                                >
                                  {preview.lyric_type === "verbatim"
                                    ? t.lyricTypeVerbatim
                                    : preview.lyric_type === "line"
                                      ? t.lyricTypeLine
                                      : t.lyricTypePlain}
                                </span>
                                <span>
                                  {fmt(t.previewLineCount, {
                                    count: preview.line_count,
                                  })}
                                </span>
                                {preview.has_translation && (
                                  <span className="badge ok">{t.previewHasTrans}</span>
                                )}
                                {issueText && (
                                  <span className="badge err">
                                    <AlertTriangle size={11} /> {issueText}
                                  </span>
                                )}
                              </div>
                              {preview.lines.length === 0 ? (
                                <div style={{ fontSize: 12, color: "var(--muted)" }}>
                                  {t.previewNoLines}
                                </div>
                              ) : (
                                <div className="preview-lines">
                                  {preview.lines.map((pl, idx) => (
                                    <div key={idx} className="preview-line">
                                      <span className="preview-ts">
                                        {formatTimeClock(pl.start_ms)}
                                      </span>
                                      <div>
                                        <div>{pl.text}</div>
                                        {pl.translation && (
                                          <div className="preview-trans">
                                            {pl.translation}
                                          </div>
                                        )}
                                      </div>
                                    </div>
                                  ))}
                                </div>
                              )}
                            </>
                          ) : null}
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            </div>
          )}

          {/* TAB 3: Local File Editor & Manual LRC Import */}
          {tab === "files" && (
            <>
              {song && (
                <div className="card">
                  <div className="card-title">
                    <span>
                      {fmt(t.filesCardTitle, {
                        folder: `${song.meta.folder_name} · ${song.meta.title}`,
                      })}
                    </span>
                    <div style={{ display: "flex", gap: 6 }}>
                      <button
                        className="btn sm"
                        onClick={handleExportTransTemplate}
                      >
                        {t.generateAiTemplateBtn}
                      </button>
                      <button
                        className="btn sm"
                        onClick={() =>
                          invoke("open_path_in_explorer", {
                            path: song.folder_path,
                          })
                        }
                      >
                        <FolderOpen size={12} /> {t.openFolderBtn}
                      </button>
                    </div>
                  </div>

                  <div className="file-tabs">
                    {(
                      [
                        ["lyric", t.fileTabLyric],
                        ["trans", t.fileTabTrans],
                        ["ruby", t.fileTabRuby],
                        ["roma", t.fileTabRoma],
                      ] as [RawFileKind, string][]
                    ).map(([kind, label]) => (
                      <button
                        key={kind}
                        className={`btn sm ${rawKind === kind ? "primary" : ""}`}
                        onClick={() => setRawKind(kind)}
                      >
                        {label}
                      </button>
                    ))}
                  </div>

                  <textarea
                    className="textarea"
                    rows={12}
                    value={rawContent}
                    onChange={(e) => setRawContent(e.target.value)}
                    placeholder={t.rawTextareaPlaceholder}
                  />

                  <div
                    style={{
                      display: "flex",
                      justifyContent: "space-between",
                      alignItems: "center",
                      marginTop: 10,
                    }}
                  >
                    <span style={{ fontSize: 11, color: "var(--muted)" }}>
                      {rawKind === "ruby"
                        ? t.rawHintRuby
                        : rawKind === "trans"
                          ? t.rawHintTrans
                          : t.rawHintDefault}
                    </span>
                    <div style={{ display: "flex", gap: 8, flexShrink: 0 }}>
                      <button className="btn" onClick={handleCopyRawContent}>
                        {t.copyAllBtn}
                      </button>
                      <button className="btn primary" onClick={handleSaveRawFile}>
                        {t.saveAndReloadBtn}
                      </button>
                    </div>
                  </div>
                </div>
              )}

              <div className="card">
                <div className="card-title">
                  <span>{t.importCardTitle}</span>
                  <label className="btn sm" style={{ cursor: "pointer" }}>
                    <Upload size={12} /> {t.pickLocalFileBtn}
                    <input
                      type="file"
                      accept=".lrc,.qrc,.txt"
                      style={{ display: "none" }}
                      onChange={handleFileUpload}
                    />
                  </label>
                </div>

                <div className="settings-grid" style={{ marginBottom: 10 }}>
                  <div className="field">
                    <label>{t.importTitleLabel}</label>
                    <input
                      className="input"
                      value={importTitle}
                      onChange={(e) => setImportTitle(e.target.value)}
                      placeholder={player?.title || t.importTitlePlaceholder}
                    />
                  </div>
                  <div className="field">
                    <label>{t.importArtistLabel}</label>
                    <input
                      className="input"
                      value={importArtist}
                      onChange={(e) => setImportArtist(e.target.value)}
                      placeholder={player?.artist || t.importArtistPlaceholder}
                    />
                  </div>
                </div>

                <textarea
                  className="textarea"
                  rows={8}
                  value={importText}
                  onChange={(e) => setImportText(e.target.value)}
                  placeholder={t.importTextareaPlaceholder}
                />
                <div
                  style={{
                    display: "flex",
                    justifyContent: "flex-end",
                    marginTop: 10,
                  }}
                >
                  <button className="btn primary" onClick={handleImportLrc}>
                    <Upload size={14} /> {t.importAndSaveBtn}
                  </button>
                </div>
              </div>
            </>
          )}

          {/* TAB 4: Overlay & App Settings */}
          {tab === "settings" && settings && (
            <div className="settings-wrap">
              {/* Live Typography Preview Stage */}
              <div
                className="font-preview-box"
                style={{
                  filter: `drop-shadow(0 0 2px ${settings.overlay.stroke_color}) drop-shadow(0 2px 5px ${settings.overlay.stroke_color})`,
                }}
              >
                <span className="preview-tag">{t.previewTag}</span>
                <div
                  style={{
                    fontSize: `${Math.min(settings.overlay.font_size, 44)}px`,
                    fontFamily: formatCssFontFamily(settings.overlay.font_family),
                    color: settings.overlay.active_color,
                    fontWeight: 700,
                    lineHeight: 1.5,
                    display: "inline-block",
                    marginTop: 8,
                    rubyPosition: "over",
                  }}
                >
                  <ruby style={{ rubyPosition: "over", rubyAlign: "center" }}>
                    沈
                    {settings.overlay.show_ruby && (
                      <rt
                        style={{
                          fontSize: `${settings.overlay.ruby_font_size}px`,
                          fontFamily: formatCssFontFamily(settings.overlay.ruby_font_family),
                          color: settings.overlay.active_color,
                          lineHeight: 1.1,
                        }}
                      >
                        しず
                      </rt>
                    )}
                  </ruby>
                  <span>むように</span>
                  <ruby style={{ rubyPosition: "over", rubyAlign: "center" }}>
                    溶
                    {settings.overlay.show_ruby && (
                      <rt
                        style={{
                          fontSize: `${settings.overlay.ruby_font_size}px`,
                          fontFamily: formatCssFontFamily(settings.overlay.ruby_font_family),
                          color: settings.overlay.active_color,
                          lineHeight: 1.1,
                        }}
                      >
                        と
                      </rt>
                    )}
                  </ruby>
                  <span>けてゆくように</span>
                </div>
                {settings.overlay.show_romaji && (
                  <div
                    style={{
                      fontSize: `${settings.overlay.romaji_font_size}px`,
                      fontFamily: formatCssFontFamily(settings.overlay.romaji_font_family),
                      color: "rgba(226,232,240,0.92)",
                    }}
                  >
                    shizumu you ni tokete yuku you ni
                  </div>
                )}
                {settings.overlay.show_translation && (
                  <div
                    style={{
                      fontSize: `${settings.overlay.translation_font_size}px`,
                      fontFamily: formatCssFontFamily(settings.overlay.translation_font_family),
                      color: "rgba(248,250,252,0.94)",
                    }}
                  >
                    {t.previewTransSample}
                  </div>
                )}
              </div>

              {/* Section 1: Overlay Content & Position */}
              <section className="settings-card">
                <div className="settings-card-head">
                  <h3>{t.secOverlayTitle}</h3>
                  <span>{t.secOverlaySub}</span>
                </div>

                <div className="toggle-grid">
                  <div className="toggle-card">
                    <div className="toggle-card-text">
                      <span className="toggle-card-title">{t.toggleRubyTitle}</span>
                      <span className="toggle-card-desc">{t.toggleRubyDesc}</span>
                    </div>
                    <ToggleSwitch
                      checked={settings.overlay.show_ruby}
                      onChange={(v) =>
                        saveSettings({
                          ...settings,
                          overlay: { ...settings.overlay, show_ruby: v },
                        })
                      }
                    />
                  </div>
                  <div className="toggle-card">
                    <div className="toggle-card-text">
                      <span className="toggle-card-title">{t.toggleRomajiTitle}</span>
                      <span className="toggle-card-desc">{t.toggleRomajiDesc}</span>
                    </div>
                    <ToggleSwitch
                      checked={settings.overlay.show_romaji}
                      onChange={(v) =>
                        saveSettings({
                          ...settings,
                          overlay: { ...settings.overlay, show_romaji: v },
                        })
                      }
                    />
                  </div>
                  <div className="toggle-card">
                    <div className="toggle-card-text">
                      <span className="toggle-card-title">{t.toggleTransTitle}</span>
                      <span className="toggle-card-desc">{t.toggleTransDesc}</span>
                    </div>
                    <ToggleSwitch
                      checked={settings.overlay.show_translation}
                      onChange={(v) =>
                        saveSettings({
                          ...settings,
                          overlay: { ...settings.overlay, show_translation: v },
                        })
                      }
                    />
                  </div>
                  <div className="toggle-card">
                    <div className="toggle-card-text">
                      <span className="toggle-card-title">{t.toggleDualTitle}</span>
                      <span className="toggle-card-desc">{t.toggleDualDesc}</span>
                    </div>
                    <ToggleSwitch
                      checked={settings.overlay.dual_line}
                      onChange={(v) =>
                        saveSettings({
                          ...settings,
                          overlay: { ...settings.overlay, dual_line: v },
                        })
                      }
                    />
                  </div>
                </div>

                <div className="setting-rows">
                  <div className="setting-row">
                    <div className="setting-row-info">
                      <span className="setting-row-title">{t.posModeTitle}</span>
                      <span className="setting-row-desc">{t.posModeDesc}</span>
                    </div>
                    <div className="segmented">
                      {(
                        [
                          ["bottom_center", t.posBottomCenter],
                          ["top_center", t.posTopCenter],
                          ["custom", t.posCustom],
                        ] as const
                      ).map(([mode, label]) => (
                        <button
                          key={mode}
                          type="button"
                          className={`seg-btn ${
                            (settings.overlay.position_mode || "custom") === mode
                              ? "active"
                              : ""
                          }`}
                          onClick={() =>
                            saveSettings({
                              ...settings,
                              overlay: { ...settings.overlay, position_mode: mode },
                            })
                          }
                        >
                          {label}
                        </button>
                      ))}
                    </div>
                  </div>

                  {settings.overlay.position_mode !== "custom" && (
                    <div className="setting-row">
                      <div className="setting-row-info">
                        <span className="setting-row-title">{t.edgeMarginTitle}</span>
                        <span className="setting-row-desc">{t.edgeMarginDesc}</span>
                      </div>
                      <div className="setting-row-ctrl">
                        <FontSizeControl
                          inline
                          min={0}
                          max={200}
                          inputTitle={fmt(t.sizeInputTitle, { min: 0, max: 200 })}
                          value={settings.overlay.bottom_margin ?? 8}
                          onCommit={(v) =>
                            saveSettings({
                              ...settings,
                              overlay: { ...settings.overlay, bottom_margin: v },
                            })
                          }
                        />
                      </div>
                    </div>
                  )}
                </div>
              </section>

              {/* Section 2: Unified Typography Table */}
              <section className="settings-card">
                <div className="settings-card-head">
                  <h3>{t.secTypoTitle}</h3>
                  <span>{t.secTypoSub}</span>
                </div>

                <div className="typo-list">
                  <div className="typo-row">
                    <span className="typo-label">{t.typoMain}</span>
                    <FontPicker
                      value={settings.overlay.font_family}
                      fonts={systemFonts}
                      t={t}
                      onChange={(v) =>
                        saveSettings({
                          ...settings,
                          overlay: { ...settings.overlay, font_family: v },
                        })
                      }
                    />
                    <FontSizeControl
                      inline
                      min={16}
                      max={96}
                      inputTitle={fmt(t.sizeInputTitle, { min: 16, max: 96 })}
                      value={settings.overlay.font_size}
                      onCommit={(v) =>
                        saveSettings({
                          ...settings,
                          overlay: { ...settings.overlay, font_size: v },
                        })
                      }
                    />
                  </div>

                  <div className="typo-row">
                    <span className="typo-label">{t.typoRuby}</span>
                    <FontPicker
                      value={settings.overlay.ruby_font_family}
                      fonts={systemFonts}
                      t={t}
                      onChange={(v) =>
                        saveSettings({
                          ...settings,
                          overlay: { ...settings.overlay, ruby_font_family: v },
                        })
                      }
                    />
                    <FontSizeControl
                      inline
                      min={8}
                      max={40}
                      inputTitle={fmt(t.sizeInputTitle, { min: 8, max: 40 })}
                      value={settings.overlay.ruby_font_size}
                      onCommit={(v) =>
                        saveSettings({
                          ...settings,
                          overlay: { ...settings.overlay, ruby_font_size: v },
                        })
                      }
                    />
                  </div>

                  <div className="typo-row">
                    <span className="typo-label">{t.typoRomaji}</span>
                    <FontPicker
                      value={settings.overlay.romaji_font_family}
                      fonts={systemFonts}
                      t={t}
                      onChange={(v) =>
                        saveSettings({
                          ...settings,
                          overlay: { ...settings.overlay, romaji_font_family: v },
                        })
                      }
                    />
                    <FontSizeControl
                      inline
                      min={10}
                      max={48}
                      inputTitle={fmt(t.sizeInputTitle, { min: 10, max: 48 })}
                      value={settings.overlay.romaji_font_size}
                      onCommit={(v) =>
                        saveSettings({
                          ...settings,
                          overlay: { ...settings.overlay, romaji_font_size: v },
                        })
                      }
                    />
                  </div>

                  <div className="typo-row">
                    <span className="typo-label">{t.typoTrans}</span>
                    <FontPicker
                      value={settings.overlay.translation_font_family}
                      fonts={systemFonts}
                      t={t}
                      onChange={(v) =>
                        saveSettings({
                          ...settings,
                          overlay: {
                            ...settings.overlay,
                            translation_font_family: v,
                          },
                        })
                      }
                    />
                    <FontSizeControl
                      inline
                      min={10}
                      max={52}
                      inputTitle={fmt(t.sizeInputTitle, { min: 10, max: 52 })}
                      value={settings.overlay.translation_font_size}
                      onCommit={(v) =>
                        saveSettings({
                          ...settings,
                          overlay: {
                            ...settings.overlay,
                            translation_font_size: v,
                            sub_font_size: v,
                          },
                        })
                      }
                    />
                  </div>

                  <div className="typo-row">
                    <span className="typo-label">{t.typoNext}</span>
                    <span className="typo-muted-note">{t.followMainFont}</span>
                    <FontSizeControl
                      inline
                      min={12}
                      max={64}
                      inputTitle={fmt(t.sizeInputTitle, { min: 12, max: 64 })}
                      value={settings.overlay.next_line_font_size}
                      onCommit={(v) =>
                        saveSettings({
                          ...settings,
                          overlay: { ...settings.overlay, next_line_font_size: v },
                        })
                      }
                    />
                  </div>
                </div>
              </section>

              {/* Section 3: Color & Backdrop */}
              <section className="settings-card">
                <div className="settings-card-head">
                  <h3>{t.secColorTitle}</h3>
                  <span>{t.secColorSub}</span>
                </div>

                <div className="color-grid">
                  <label className="color-swatch-card">
                    <span
                      className="color-swatch-dot"
                      style={{ background: settings.overlay.active_color }}
                    />
                    <div className="color-swatch-meta">
                      <span className="color-swatch-name">{t.colorActive}</span>
                      <span className="color-swatch-hex">
                        {settings.overlay.active_color}
                      </span>
                    </div>
                    <input
                      type="color"
                      value={settings.overlay.active_color}
                      onChange={(e) =>
                        saveSettings({
                          ...settings,
                          overlay: { ...settings.overlay, active_color: e.target.value },
                        })
                      }
                    />
                  </label>

                  <label className="color-swatch-card">
                    <span
                      className="color-swatch-dot"
                      style={{ background: settings.overlay.inactive_color }}
                    />
                    <div className="color-swatch-meta">
                      <span className="color-swatch-name">{t.colorInactive}</span>
                      <span className="color-swatch-hex">
                        {settings.overlay.inactive_color}
                      </span>
                    </div>
                    <input
                      type="color"
                      value={settings.overlay.inactive_color}
                      onChange={(e) =>
                        saveSettings({
                          ...settings,
                          overlay: { ...settings.overlay, inactive_color: e.target.value },
                        })
                      }
                    />
                  </label>

                  <label className="color-swatch-card">
                    <span
                      className="color-swatch-dot"
                      style={{ background: settings.overlay.stroke_color }}
                    />
                    <div className="color-swatch-meta">
                      <span className="color-swatch-name">{t.colorStroke}</span>
                      <span className="color-swatch-hex">
                        {settings.overlay.stroke_color}
                      </span>
                    </div>
                    <input
                      type="color"
                      value={settings.overlay.stroke_color}
                      onChange={(e) =>
                        saveSettings({
                          ...settings,
                          overlay: { ...settings.overlay, stroke_color: e.target.value },
                        })
                      }
                    />
                  </label>
                </div>

                <div className="setting-rows">
                  <div className="setting-row">
                    <div className="setting-row-info">
                      <span className="setting-row-title">{t.bgOpacityTitle}</span>
                      <span className="setting-row-desc">{t.bgOpacityDesc}</span>
                    </div>
                    <div className="setting-row-ctrl">
                      <FontSizeControl
                        inline
                        min={0}
                        max={85}
                        unit="%"
                        inputTitle={fmt(t.sizeInputTitle, { min: 0, max: 85 })}
                        value={Math.round(settings.overlay.bg_opacity * 100)}
                        onCommit={(pct) =>
                          saveSettings({
                            ...settings,
                            overlay: { ...settings.overlay, bg_opacity: pct / 100 },
                          })
                        }
                      />
                    </div>
                  </div>
                </div>
              </section>

              {/* Section 4: App Interface, Playback & Storage */}
              <section className="settings-card">
                <div className="settings-card-head">
                  <h3>{t.secAppTitle}</h3>
                  <span>{t.secAppSub}</span>
                </div>

                <div className="setting-rows">
                  <div className="setting-row">
                    <div className="setting-row-info">
                      <span className="setting-row-title">{t.languageTitle}</span>
                      <span className="setting-row-desc">{t.languageDesc}</span>
                    </div>
                    <div className="segmented">
                      {(
                        [
                          { id: "auto", label: t.languageAuto },
                          { id: "zh-Hans", label: "简体中文" },
                          { id: "zh-Hant", label: "繁體中文" },
                          { id: "ja", label: "日本語" },
                          { id: "en", label: "English" },
                        ] as const
                      ).map((opt) => (
                        <button
                          key={opt.id}
                          type="button"
                          className={`seg-btn ${
                            (settings.language || "auto") === opt.id ? "active" : ""
                          }`}
                          onClick={() =>
                            saveSettings({ ...settings, language: opt.id })
                          }
                        >
                          {opt.label}
                        </button>
                      ))}
                    </div>
                  </div>

                  <div className="setting-row">
                    <div className="setting-row-info">
                      <span className="setting-row-title">{t.uiScaleTitle}</span>
                      <span className="setting-row-desc">{t.uiScaleDesc}</span>
                    </div>
                    <div className="setting-row-ctrl">
                      <FontSizeControl
                        inline
                        min={85}
                        max={180}
                        unit="%"
                        inputTitle={fmt(t.sizeInputTitle, { min: 85, max: 180 })}
                        value={Math.round((settings.ui_scale || 1) * 100)}
                        onCommit={(pct) => setUiScalePct(pct)}
                      />
                    </div>
                  </div>

                  <div className="setting-row">
                    <div className="setting-row-info">
                      <span className="setting-row-title">{t.uiFontTitle}</span>
                      <span className="setting-row-desc">{t.uiFontDesc}</span>
                    </div>
                    <div className="setting-row-ctrl">
                      <FontPicker
                        value={settings.ui_font_family || "Microsoft YaHei UI"}
                        fonts={systemFonts}
                        t={t}
                        onChange={(v) =>
                          saveSettings({ ...settings, ui_font_family: v })
                        }
                      />
                    </div>
                  </div>

                  <div className="setting-row">
                    <div className="setting-row-info">
                      <span className="setting-row-title">{t.closeActionTitle}</span>
                      <span className="setting-row-desc">{t.closeActionDesc}</span>
                    </div>
                    <div className="segmented">
                      <button
                        type="button"
                        className={`seg-btn ${
                          (settings.close_action || "tray") === "tray" ? "active" : ""
                        }`}
                        onClick={() =>
                          saveSettings({ ...settings, close_action: "tray" })
                        }
                      >
                        {t.closeActionTray}
                      </button>
                      <button
                        type="button"
                        className={`seg-btn ${
                          settings.close_action === "exit" ? "active" : ""
                        }`}
                        onClick={() =>
                          saveSettings({ ...settings, close_action: "exit" })
                        }
                      >
                        {t.closeActionExit}
                      </button>
                    </div>
                  </div>

                  <div className="setting-row">
                    <div className="setting-row-info">
                      <span className="setting-row-title">{t.smtcTargetTitle}</span>
                      <span className="setting-row-desc">{t.smtcTargetDesc}</span>
                    </div>
                    <div className="segmented">
                      {(
                        [
                          { id: "auto", label: t.smtcAuto },
                          { id: "qqmusic", label: t.smtcQQ },
                          { id: "cloudmusic", label: t.smtcNetEase },
                          { id: "applemusic", label: t.smtcApple },
                        ] as const
                      ).map((opt) => (
                        <button
                          key={opt.id}
                          type="button"
                          className={`seg-btn ${
                            (settings.preferred_player || "auto") === opt.id ? "active" : ""
                          }`}
                          onClick={() =>
                            saveSettings({ ...settings, preferred_player: opt.id })
                          }
                        >
                          {opt.label}
                        </button>
                      ))}
                    </div>
                  </div>

                  <div className="setting-row">
                    <div className="setting-row-info">
                      <span className="setting-row-title">{t.lyricSourceTitle}</span>
                      <span className="setting-row-desc">{t.lyricSourceDesc}</span>
                    </div>
                    <div className="segmented">
                      <button
                        type="button"
                        className={`seg-btn ${
                          (settings.preferred_lyric_source || "netease") === "netease"
                            ? "active"
                            : ""
                        }`}
                        onClick={() =>
                          saveSettings({ ...settings, preferred_lyric_source: "netease" })
                        }
                      >
                        {t.lyricSourceNetEase}
                      </button>
                      <button
                        type="button"
                        className={`seg-btn ${
                          settings.preferred_lyric_source === "qqmusic" ? "active" : ""
                        }`}
                        onClick={() =>
                          saveSettings({ ...settings, preferred_lyric_source: "qqmusic" })
                        }
                      >
                        {t.lyricSourceQQ}
                      </button>
                    </div>
                  </div>

                  <div className="setting-row">
                    <div className="setting-row-info">
                      <span className="setting-row-title">{t.globalOffsetTitle}</span>
                      <span className="setting-row-desc">{t.globalOffsetDesc}</span>
                    </div>
                    <div className="size-input-wrap">
                      <input
                        type="number"
                        className="size-num-input"
                        style={{ width: 84 }}
                        step={50}
                        value={settings.global_offset_ms}
                        onChange={(e) =>
                          saveSettings({
                            ...settings,
                            global_offset_ms: Number(e.target.value) || 0,
                          })
                        }
                      />
                      <span className="size-unit">ms</span>
                    </div>
                  </div>

                  <div className="setting-row">
                    <div className="setting-row-info">
                      <span className="setting-row-title">{t.autoRubyTitle}</span>
                      <span className="setting-row-desc">{t.autoRubyDesc}</span>
                    </div>
                    <ToggleSwitch
                      checked={settings.auto_generate_ruby}
                      onChange={(v) =>
                        saveSettings({ ...settings, auto_generate_ruby: v })
                      }
                    />
                  </div>

                  <div className="setting-row">
                    <div className="setting-row-info">
                      <span className="setting-row-title">{t.autoRomajiTitle}</span>
                      <span className="setting-row-desc">{t.autoRomajiDesc}</span>
                    </div>
                    <ToggleSwitch
                      checked={settings.auto_generate_romaji}
                      onChange={(v) =>
                        saveSettings({ ...settings, auto_generate_romaji: v })
                      }
                    />
                  </div>

                  <div className="setting-row" style={{ flexDirection: "column", alignItems: "stretch", gap: 8 }}>
                    <div className="setting-row-info">
                      <span className="setting-row-title">{t.lyricsDirTitle}</span>
                      <span className="setting-row-desc">{t.lyricsDirDesc}</span>
                    </div>
                    <div style={{ display: "flex", gap: 8 }}>
                      <input
                        className="input"
                        value={settings.lyrics_dir}
                        onChange={(e) =>
                          saveSettings({ ...settings, lyrics_dir: e.target.value })
                        }
                      />
                      <button
                        className="btn"
                        style={{ flexShrink: 0 }}
                        onClick={() =>
                          invoke("open_path_in_explorer", { path: settings.lyrics_dir })
                        }
                      >
                        {t.openDirBtn}
                      </button>
                      <button
                        className="btn"
                        style={{ flexShrink: 0 }}
                        title={t.searchLogTitle}
                        onClick={() =>
                          invoke<string>("open_search_log")
                            .then((p) => showToast(fmt(t.toastOpenedLog, { path: p })))
                            .catch((e) =>
                              showToast(fmt(t.toastOpenLogFailed, { err: String(e) })),
                            )
                        }
                      >
                        {t.searchLogBtn}
                      </button>
                    </div>
                  </div>
                </div>
              </section>

              <div className="settings-footnote">
                <span>
                  {t.footnoteShortcutPrefix}
                  <code>Ctrl + Shift + L</code>
                  {t.footnoteShortcutSuffix}
                </span>
                <span>
                  {t.footnoteSmtcPrefix}
                  {player?.smtc_sessions?.length
                    ? player.smtc_sessions.join(" · ")
                    : t.footnoteNoSmtc}
                </span>
              </div>
            </div>
          )}
        </div>
      </main>

      {/* Visual Ruby Edit Modal */}
      {editingRuby && (
        <div
          className="modal-backdrop"
          onClick={() => setEditingRuby(null)}
        >
          <div className="modal" onClick={(e) => e.stopPropagation()}>
            <h3 style={{ fontSize: 15 }}>{t.rubyModalTitle}</h3>
            <div style={{ fontSize: 13, color: "var(--muted)" }}>
              {t.rubyModalBase}
              <strong style={{ color: "var(--text)", fontSize: 18 }}>
                {editingRuby.ruby.base}
              </strong>
              <span style={{ marginLeft: 8 }}>
                {fmt(t.rubyModalRange, {
                  start: editingRuby.ruby.char_start,
                  end: editingRuby.ruby.char_end,
                })}
              </span>
            </div>
            <div className="field">
              <label>{t.rubyModalInputLabel}</label>
              <input
                className="input"
                autoFocus
                value={editingRuby.newReading}
                onChange={(e) =>
                  setEditingRuby({ ...editingRuby, newReading: e.target.value })
                }
                onKeyDown={(e) => e.key === "Enter" && handleSaveRubyModal()}
              />
            </div>
            <label style={{ display: "flex", alignItems: "center", gap: 8, fontSize: 12 }}>
              <input
                type="checkbox"
                checked={editingRuby.saveGlobal}
                onChange={(e) =>
                  setEditingRuby({ ...editingRuby, saveGlobal: e.target.checked })
                }
              />
              {t.rubyModalGlobalCheck} (<code>custom_readings.toml</code>)
            </label>
            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
              <button className="btn" onClick={() => setEditingRuby(null)}>
                {t.cancel}
              </button>
              <button className="btn primary" onClick={handleSaveRubyModal}>
                {t.rubyModalSave}
              </button>
            </div>
          </div>
        </div>
      )}

      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}
