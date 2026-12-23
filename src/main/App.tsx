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
  Lock,
  Music2,
  RefreshCw,
  Search,
  Settings,
  Sparkles,
  Unlock,
  Upload,
} from "lucide-react";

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
  PlayerSnapshot,
  PlayerTickPayload,
  RubySpan,
  SearchCandidate,
  SongMeta,
} from "../shared/types";

type TabId = "lyrics" | "search" | "files" | "settings";
type RawFileKind = "lyric" | "trans" | "ruby" | "roma";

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
  onCommit: (next: number) => void;
}

function FontSizeControl({
  label,
  value,
  min,
  max,
  unit = "px",
  inline = false,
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
        title={`输入 ${min}~${max} 后按回车确认`}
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
  onChange: (next: string) => void;
}

function FontPicker({ label, value, fonts, onChange }: FontPickerProps) {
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
            placeholder={`搜索本机 ${fonts.length} 款字体（如：萝莉、雅黑、Gothic），回车也可直接套用...`}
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
                直接应用自定义字体名：{query}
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
                      夜に駆ける 歌词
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
  const [tab, setTab] = useState<TabId>("lyrics");
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [player, setPlayer] = useState<PlayerSnapshot | null>(null);
  const [song, setSong] = useState<LoadedSong | null>(null);
  const [localSongs, setLocalSongs] = useState<SongMeta[]>([]);
  const [fetchStatus, setFetchStatus] = useState("idle");
  const [displayPosMs, setDisplayPosMs] = useState(0);
  const [toast, setToast] = useState<string | null>(null);

  // Search tab state
  const [searchQuery, setSearchQuery] = useState("");
  const [searching, setSearching] = useState(false);
  const [candidates, setCandidates] = useState<SearchCandidate[]>([]);
  const [applyingId, setApplyingId] = useState<string | null>(null);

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

  const coverSrc = player?.thumbnail_data_url || song?.meta.cover_url || "";
  useEffect(() => {
    setCoverFailed(false);
  }, [coverSrc]);

  const activeRowRef = useRef<HTMLDivElement | null>(null);
  const toastTimer = useRef<number | null>(null);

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
        setSong(init.current_song);
        setLocalSongs(init.local_songs);
        setFetchStatus(init.fetch_status);
        const effOff =
          init.settings.global_offset_ms + (init.current_song?.meta.offset_ms ?? 0);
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
      setSong(ev.payload);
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
      uStatus.then((f) => f());
      uSettings.then((f) => f());
      uLib.then((f) => f());
    };
  }, []);

  // Apply custom UI font dynamically to main window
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
    invoke<string>("read_raw_companion_file", { fileKind: rawKind })
      .then((text) => setRawContent(text))
      .catch(() => setRawContent(""));
  }, [tab, rawKind, song?.meta.folder_name, song?.meta.updated_at]);

  const activeIdx = useMemo(
    () => findActiveLineIndex(song?.lines ?? [], displayPosMs),
    [song, displayPosMs],
  );

  // Gently keep active line visible in lyrics view
  useEffect(() => {
    if (tab === "lyrics" && activeRowRef.current) {
      activeRowRef.current.scrollIntoView({
        behavior: "smooth",
        block: "center",
      });
    }
  }, [activeIdx, tab]);

  const saveSettings = async (next: AppSettings) => {
    setSettings(next);
    try {
      await invoke("update_settings", { newSettings: next });
    } catch (e) {
      showToast(`保存设置失败: ${e}`);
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
    try {
      const res = await invoke<SearchCandidate[]>("search_lyrics_online", {
        query: searchQuery.trim(),
      });
      setCandidates(res);
      if (res.length === 0) showToast("未搜索到相关歌曲，可尝试简化关键词");
    } catch (e) {
      showToast(`搜索失败: ${e}`);
    } finally {
      setSearching(false);
    }
  };

  const handleApplyCandidate = async (cand: SearchCandidate) => {
    setApplyingId(`${cand.source}:${cand.source_id}`);
    try {
      await invoke("apply_search_candidate", {
        candidate: cand,
        bindToCurrentTrack: Boolean(player?.connected && player?.title),
      });
      showToast(`已切换并保存歌词 (${cand.source})`);
      setTab("lyrics");
    } catch (e) {
      showToast(`拉取歌词失败: ${e}`);
    } finally {
      setApplyingId(null);
    }
  };

  const handleImportLrc = async () => {
    if (!importText.trim()) {
      showToast("请先粘贴 LRC / QRC 歌词内容或选择本地文件");
      return;
    }
    const title = importTitle.trim() || player?.title || "手动导入歌曲";
    const artist = importArtist.trim() || player?.artist || "";
    try {
      await invoke("import_local_lrc", {
        rawContent: importText,
        title,
        artist,
      });
      setImportText("");
      showToast("已导入并保存到本地歌词库");
      setTab("lyrics");
    } catch (e) {
      showToast(`导入失败: ${e}`);
    }
  };

  const handleFileUpload = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      if (typeof reader.result === "string") {
        setImportText(reader.result);
        if (!importTitle) {
          setImportTitle(file.name.replace(/\.(lrc|qrc|txt)$/i, ""));
        }
      }
    };
    reader.readAsText(file, "utf-8");
  };

  const handleSaveRawFile = async () => {
    try {
      await invoke("save_raw_companion_file", {
        fileKind: rawKind,
        content: rawContent,
      });
      showToast(`已保存 ${rawKind}.lrc 并严格校验热重载`);
    } catch (e) {
      showToast(`保存失败: ${e}`);
    }
  };

  const handleRegenerateRuby = async (forceJapanese: boolean) => {
    try {
      await invoke("regenerate_ruby", { forceJapanese });
      showToast("已重新生成日语汉字注音 (ruby.lrc)");
    } catch (e) {
      showToast(`生成注音失败: ${e}`);
    }
  };

  const handleRegenerateRomaji = async () => {
    try {
      await invoke("regenerate_romaji");
      showToast("已基于当前注音重新生成音译 (roma.lrc)");
    } catch (e) {
      showToast(`生成音译失败: ${e}`);
    }
  };

  const handleFixMismatchLine = async (lineIndex: number) => {
    try {
      await invoke("regenerate_single_line_ruby", { lineIndex });
      showToast(`已修复第 ${lineIndex + 1} 行注音对齐`);
    } catch (e) {
      showToast(`修复失败: ${e}`);
    }
  };

  const handleSaveRubyModal = async () => {
    if (!editingRuby) return;
    try {
      await invoke("update_ruby_span", {
        lineIndex: editingRuby.lineIndex,
        charStart: editingRuby.ruby.char_start,
        charEnd: editingRuby.ruby.char_end,
        newReading: editingRuby.newReading.trim(),
        saveToGlobalDict: editingRuby.saveGlobal,
      });
      setEditingRuby(null);
      showToast("已更新注音并写入 ruby.lrc");
    } catch (e) {
      showToast(`更新注音失败: ${e}`);
    }
  };

  const handleExportTransTemplate = async () => {
    try {
      const res = await invoke<{ path: string; content: string }>(
        "export_translation_template",
      );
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
          ? "已生成 AI 翻译模板 (trans.lrc) 并复制到剪贴板，可直接粘贴给 AI！"
          : `已生成 AI 翻译模板: ${res.path}`,
      );
    } catch (e) {
      showToast(`生成失败: ${e}`);
    }
  };

  const handleCopyRawContent = async () => {
    if (!rawContent.trim()) {
      showToast("当前文件为空，无法复制");
      return;
    }
    try {
      await navigator.clipboard.writeText(rawContent);
      showToast(`已复制 ${rawKind}.lrc 全部内容到剪贴板`);
    } catch (e) {
      showToast(`复制失败: ${e}`);
    }
  };

  const handleOffsetChange = async (delta: number) => {
    if (!song) return;
    try {
      await invoke("set_song_offset", { offsetMs: song.meta.offset_ms + delta });
    } catch (e) {
      showToast(`调整偏移失败: ${e}`);
    }
  };

  const progressPct =
    player && player.duration_ms > 0
      ? Math.min(100, (displayPosMs / player.duration_ms) * 100)
      : 0;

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
                  : "等待播放音乐..."}
              </div>
              <div className="np-artist">
                {player?.connected && player.artist
                  ? player.artist
                  : "请打开 QQ 音乐播放歌曲"}
              </div>
              <div className="np-badges">
                <span className={`badge ${player?.connected ? "ok" : "warn"}`}>
                  {player?.connected
                    ? player.is_playing
                      ? "● 播放中"
                      : "❚❚ 已暂停"
                    : "未检测到 SMTC"}
                </span>
                {song && (
                  <span
                    className={`badge ${
                      song.meta.lyric_type === "verbatim" ? "ok" : "info"
                    }`}
                  >
                    {song.meta.lyric_type === "verbatim"
                      ? "逐字"
                      : song.meta.lyric_type === "line"
                        ? "逐行"
                        : "纯文本"}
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

          {song && (
            <div className="offset-row">
              <span>时间轴偏移: {song.meta.offset_ms >= 0 ? `+${song.meta.offset_ms}` : song.meta.offset_ms}ms</span>
              <div style={{ display: "flex", gap: 4 }}>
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

          {!player?.connected && (
            <div className="smtc-hint">
              若 QQ 音乐正在播放却未连接，请确认在 QQ 音乐「设置 → 常规设置」中开启了
              <b>“显示系统媒体传输控件 (SMTC)”</b>，或在设置中切换监听模式。
            </div>
          )}
        </div>

        {/* Navigation */}
        <div className="nav-tabs">
          <button
            className={`nav-btn ${tab === "lyrics" ? "active" : ""}`}
            onClick={() => setTab("lyrics")}
          >
            <Languages size={14} /> 歌词注音
          </button>
          <button
            className={`nav-btn ${tab === "search" ? "active" : ""}`}
            onClick={() => setTab("search")}
          >
            <Search size={14} /> 搜词换源
          </button>
          <button
            className={`nav-btn ${tab === "files" ? "active" : ""}`}
            onClick={() => setTab("files")}
          >
            <FileCode2 size={14} /> 文件导入
          </button>
          <button
            className={`nav-btn ${tab === "settings" ? "active" : ""}`}
            onClick={() => setTab("settings")}
          >
            <Settings size={14} /> 桌面设置
          </button>
        </div>

        {/* Local Library */}
        <div className="library-section">
          <div className="section-header">
            <span>本地已保存歌词 ({localSongs.length})</span>
            <button
              className="btn sm"
              title="打开本地歌词根目录"
              onClick={() =>
                settings &&
                invoke("open_path_in_explorer", { path: settings.lyrics_dir })
              }
            >
              <FolderOpen size={12} />
            </button>
          </div>
          <div className="library-list">
            {localSongs.length === 0 ? (
              <div style={{ color: "var(--muted)", fontSize: 12, padding: 8 }}>
                暂无本地缓存，播放歌曲或手动导入后将自动保存到本地。
              </div>
            ) : (
              localSongs.map((item) => (
                <button
                  key={item.folder_name}
                  className={`lib-item ${
                    song?.meta.folder_name === item.folder_name ? "active" : ""
                  }`}
                  onClick={() =>
                    invoke("load_local_song", { folderName: item.folder_name })
                      .then(() => setTab("lyrics"))
                      .catch((e) => showToast(`加载失败: ${e}`))
                  }
                >
                  <div className="lib-item-title">{item.title}</div>
                  <div className="lib-item-sub">
                    <span>{item.artist || "未知歌手"}</span>
                    <span>
                      {item.lyric_type === "verbatim" ? "逐字" : "逐行"}
                    </span>
                  </div>
                </button>
              ))
            )}
          </div>
        </div>
      </aside>

      {/* Main Content Area */}
      <main className="main-area">
        <header className="topbar">
          <div className="topbar-left">
            <span className="topbar-title">
              {song ? song.meta.title : "未加载歌词"}
            </span>
            {song && <span className="badge info">{song.meta.source}</span>}
            {song?.has_ruby_warnings && (
              <span className="badge err">
                <AlertTriangle size={11} /> 注音待校准
              </span>
            )}
            {fetchStatus === "loading" && (
              <span className="badge warn">匹配中...</span>
            )}
          </div>

          <div className="topbar-actions">
            {song && (
              <button
                className="btn sm"
                title="打开本曲本地文件夹（方便拖给 AI 翻译或修改）"
                onClick={() =>
                  invoke("open_path_in_explorer", { path: song.folder_path })
                }
              >
                <FolderOpen size={13} /> 歌词目录
              </button>
            )}
            {settings && (
              <>
                <div
                  className="pill-group"
                  title="缩放主界面（支持 Ctrl+滚轮 或 Ctrl+± / Ctrl+0）"
                >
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
                    title="点击重置 100%"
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
                    title="显示 / 隐藏桌面歌词"
                    onClick={() => invoke("toggle_overlay_visible")}
                  >
                    {settings.overlay.visible ? <Eye size={13} /> : <EyeOff size={13} />}
                    桌面歌词
                  </button>
                  <button
                    className={`btn ${settings.overlay.locked ? "primary" : ""}`}
                    title="锁定 / 解锁鼠标穿透 (Ctrl+Shift+L)"
                    onClick={() => invoke("toggle_overlay_lock")}
                  >
                    {settings.overlay.locked ? <Lock size={13} /> : <Unlock size={13} />}
                    {settings.overlay.locked ? "已锁定" : "穿透锁定"}
                  </button>
                </div>
              </>
            )}
          </div>
        </header>

        <div className="content-scroll">
          {/* TAB 1: Lyrics & Ruby Inspector */}
          {tab === "lyrics" && (
            <>
              {!song ? (
                <div className="empty-state">
                  <Music2 size={40} opacity={0.5} />
                  <h3>等待加载歌词</h3>
                  <p style={{ maxWidth: 440, lineHeight: 1.6 }}>
                    在 QQ 音乐、网易云音乐、Apple Music 等播放器播放歌曲后将自动优先匹配本地歌词库，其次抓取逐字歌词并保存到本地（支持 Apple Music 非原曲地区英文/音译歌名自动反查）。
                    你也可以前往「搜词换源」手动搜索，或在「文件导入」中粘贴自定义 LRC。
                  </p>
                  <div style={{ display: "flex", gap: 8, marginTop: 8 }}>
                    <button
                      className="btn primary"
                      onClick={() => setTab("search")}
                    >
                      <Search size={14} /> 手动搜索歌词
                    </button>
                    <button className="btn" onClick={() => setTab("files")}>
                      <Upload size={14} /> 导入本地 LRC
                    </button>
                  </div>
                </div>
              ) : (
                <>
                  <div className="lyric-subbar">
                    <span style={{ color: "var(--muted)", fontSize: 12 }}>
                      点任意汉字词可微调注音 · 外部保存 <code>.lrc</code> 自动热重载
                    </span>
                    <div className="pill-group">
                      <button
                        className="btn"
                        onClick={() => handleRegenerateRuby(true)}
                      >
                        <Sparkles size={12} /> 刷新注音
                      </button>
                      <button
                        className="btn"
                        onClick={handleRegenerateRomaji}
                      >
                        <RefreshCw size={12} /> 同步音译
                      </button>
                      <button
                        className="btn primary"
                        onClick={handleExportTransTemplate}
                      >
                        <FileCode2 size={12} /> AI 翻译模板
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
                        检测到 <code>ruby.lrc</code>{" "}
                        中部分行的原文字符与 <code>lyric.lrc</code>{" "}
                        不完全一致。为防止标错字符，已自动拦截失配行，请点击下方单行修复或重新生成注音。
                      </span>
                      <button
                        className="btn sm"
                        onClick={() => handleRegenerateRuby(true)}
                      >
                        全部重新生成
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
                                    title="点击修改该词读音"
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
                                    <b>防错标已拦截</b> — 期望原文：
                                    {line.ruby_status.expected}
                                  </div>
                                  <div>
                                    实际 ruby.lrc：{line.ruby_status.actual}
                                  </div>
                                </div>
                                <button
                                  className="btn sm"
                                  onClick={() =>
                                    handleFixMismatchLine(line.index)
                                  }
                                >
                                  重新生成此行注音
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
                <span>多源在线歌词搜索（QQ 音乐 QRC 逐字 / 网易云 YRC / LRCLIB）</span>
              </div>
              <div className="search-bar">
                <input
                  className="input"
                  placeholder="输入歌名 + 歌手，如：夜に駆ける YOASOBI"
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  onKeyDown={(e) => e.key === "Enter" && handleSearch()}
                />
                <button
                  className="btn primary"
                  disabled={searching}
                  onClick={handleSearch}
                >
                  <Search size={14} /> {searching ? "搜索中..." : "搜索"}
                </button>
              </div>

              <div className="candidate-list">
                {candidates.map((c) => {
                  const key = `${c.source}:${c.source_id}`;
                  return (
                    <div key={key} className="candidate-item">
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
                          }}
                        >
                          <span
                            className={`badge ${
                              c.source === "qqmusic" ? "ok" : "info"
                            }`}
                          >
                            {c.source === "qqmusic"
                              ? "QQ 音乐"
                              : c.source === "netease"
                                ? "网易云"
                                : "LRCLIB"}
                          </span>
                          {c.has_verbatim_hint && (
                            <span className="badge ok">支持逐字</span>
                          )}
                          {c.album && (
                            <span style={{ fontSize: 11, color: "var(--muted)" }}>
                              专辑：{c.album}
                            </span>
                          )}
                          {c.duration_ms > 0 && (
                            <span style={{ fontSize: 11, color: "var(--muted)" }}>
                              {formatTimeClock(c.duration_ms)}
                            </span>
                          )}
                        </div>
                      </div>
                      <button
                        className="btn primary"
                        disabled={applyingId === key}
                        onClick={() => handleApplyCandidate(c)}
                      >
                        {applyingId === key ? "拉取中..." : "选用并保存到本地"}
                      </button>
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
                    <span>本地歌词与伴随文件直编（{song.meta.folder_name}）</span>
                    <div style={{ display: "flex", gap: 6 }}>
                      <button
                        className="btn sm"
                        onClick={handleExportTransTemplate}
                      >
                        生成 AI 翻译模板
                      </button>
                      <button
                        className="btn sm"
                        onClick={() =>
                          invoke("open_path_in_explorer", {
                            path: song.folder_path,
                          })
                        }
                      >
                        <FolderOpen size={12} /> 打开文件夹
                      </button>
                    </div>
                  </div>

                  <div className="file-tabs">
                    {(
                      [
                        ["lyric", "lyric.lrc (原文/逐字)"],
                        ["trans", "trans.lrc (翻译 · AI友好)"],
                        ["ruby", "ruby.lrc (汉字注音 · 严格校验)"],
                        ["roma", "roma.lrc (音译/罗马音)"],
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
                    placeholder="该伴随文件暂未创建，输入内容并点击保存即可生成..."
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
                        ? "格式：{汉字|读音}。保存后将逐字符校验，若原文字符不匹配会自动拦截不错标。"
                        : rawKind === "trans"
                          ? "纯净逐行时间戳，推荐直接把本文件发给 AI 翻译后粘贴回这里或直接覆盖原文件。"
                          : "修改并保存后会立即刷新主界面与桌面歌词。"}
                    </span>
                    <div style={{ display: "flex", gap: 8, flexShrink: 0 }}>
                      <button className="btn" onClick={handleCopyRawContent}>
                        复制全文
                      </button>
                      <button className="btn primary" onClick={handleSaveRawFile}>
                        保存并热重载
                      </button>
                    </div>
                  </div>
                </div>
              )}

              <div className="card">
                <div className="card-title">
                  <span>手动添加 / 导入本地 LRC 或 QRC 歌词</span>
                  <label className="btn sm" style={{ cursor: "pointer" }}>
                    <Upload size={12} /> 选择本地文件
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
                    <label>歌曲名（默认绑定当前播放歌曲）</label>
                    <input
                      className="input"
                      value={importTitle}
                      onChange={(e) => setImportTitle(e.target.value)}
                      placeholder={player?.title || "输入歌曲名"}
                    />
                  </div>
                  <div className="field">
                    <label>歌手</label>
                    <input
                      className="input"
                      value={importArtist}
                      onChange={(e) => setImportArtist(e.target.value)}
                      placeholder={player?.artist || "输入歌手名"}
                    />
                  </div>
                </div>

                <textarea
                  className="textarea"
                  rows={8}
                  value={importText}
                  onChange={(e) => setImportText(e.target.value)}
                  placeholder="直接粘贴标准 LRC、Enhanced LRC（逐字）或明文 QRC 歌词..."
                />
                <div
                  style={{
                    display: "flex",
                    justifyContent: "flex-end",
                    marginTop: 10,
                  }}
                >
                  <button className="btn primary" onClick={handleImportLrc}>
                    <Upload size={14} /> 导入并保存到本地库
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
                <span className="preview-tag">桌面歌词实时预览</span>
                <div
                  style={{
                    fontSize: `${Math.min(settings.overlay.font_size, 44)}px`,
                    fontFamily: formatCssFontFamily(settings.overlay.font_family),
                    color: settings.overlay.active_color,
                    fontWeight: 700,
                    lineHeight: 1.25,
                    display: "inline-flex",
                    alignItems: "flex-end",
                    flexWrap: "wrap",
                    justifyContent: "center",
                    marginTop: 6,
                  }}
                >
                  <span className="studio-ruby" style={{ cursor: "default", lineHeight: 1.25 }}>
                    <span style={{ lineHeight: 1.25 }}>沈</span>
                    {settings.overlay.show_ruby && (
                      <span
                        style={{
                          fontSize: `${settings.overlay.ruby_font_size}px`,
                          fontFamily: formatCssFontFamily(settings.overlay.ruby_font_family),
                          color: settings.overlay.active_color,
                          lineHeight: 1.1,
                          marginBottom: 1,
                        }}
                      >
                        しず
                      </span>
                    )}
                  </span>
                  <span style={{ lineHeight: 1.25 }}>むように</span>
                  <span className="studio-ruby" style={{ cursor: "default", lineHeight: 1.25 }}>
                    <span style={{ lineHeight: 1.25 }}>溶</span>
                    {settings.overlay.show_ruby && (
                      <span
                        style={{
                          fontSize: `${settings.overlay.ruby_font_size}px`,
                          fontFamily: formatCssFontFamily(settings.overlay.ruby_font_family),
                          color: settings.overlay.active_color,
                          lineHeight: 1.1,
                          marginBottom: 1,
                        }}
                      >
                        と
                      </span>
                    )}
                  </span>
                  <span style={{ lineHeight: 1.25 }}>けてゆくように</span>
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
                    像是沉溺溶化一般
                  </div>
                )}
              </div>

              {/* Section 1: Overlay Content & Position */}
              <section className="settings-card">
                <div className="settings-card-head">
                  <h3>桌面歌词显示与定位</h3>
                  <span>自定义展示层级与屏幕停靠位置</span>
                </div>

                <div className="toggle-grid">
                  <div className="toggle-card">
                    <div className="toggle-card-text">
                      <span className="toggle-card-title">日语汉字注音 (Ruby)</span>
                      <span className="toggle-card-desc">在汉字上方精准显示假名读音</span>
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
                      <span className="toggle-card-title">音译 / 罗马音</span>
                      <span className="toggle-card-desc">显示官方音译或自动罗马音行</span>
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
                      <span className="toggle-card-title">中文翻译</span>
                      <span className="toggle-card-desc">优先读取本地 trans.lrc 翻译</span>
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
                      <span className="toggle-card-title">双行预览</span>
                      <span className="toggle-card-desc">下方柔暗显示即将唱到的下一句</span>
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
                      <span className="setting-row-title">窗口定位模式</span>
                      <span className="setting-row-desc">
                        吸底模式自动避开任务栏并随高分屏缩放居中
                      </span>
                    </div>
                    <div className="segmented">
                      {(
                        [
                          ["bottom_center", "任务栏上方"],
                          ["top_center", "屏幕中上方"],
                          ["custom", "自由拖动"],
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
                        <span className="setting-row-title">距边缘间距</span>
                        <span className="setting-row-desc">
                          调节歌词条距离任务栏或屏幕顶部的垂直留白
                        </span>
                      </div>
                      <div className="setting-row-ctrl">
                        <FontSizeControl
                          inline
                          min={0}
                          max={200}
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
                  <h3>字体与字号排版</h3>
                  <span>每层独立选择本机字体与字号（输入框支持回车确认）</span>
                </div>

                <div className="typo-list">
                  <div className="typo-row">
                    <span className="typo-label">主歌词</span>
                    <FontPicker
                      value={settings.overlay.font_family}
                      fonts={systemFonts}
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
                    <span className="typo-label">日语注音</span>
                    <FontPicker
                      value={settings.overlay.ruby_font_family}
                      fonts={systemFonts}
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
                    <span className="typo-label">音译罗马音</span>
                    <FontPicker
                      value={settings.overlay.romaji_font_family}
                      fonts={systemFonts}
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
                    <span className="typo-label">中文翻译</span>
                    <FontPicker
                      value={settings.overlay.translation_font_family}
                      fonts={systemFonts}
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
                    <span className="typo-label">下一句预览</span>
                    <span className="typo-muted-note">跟随主歌词字体</span>
                    <FontSizeControl
                      inline
                      min={12}
                      max={64}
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
                  <h3>色彩与质感</h3>
                  <span>点击色卡即可调色</span>
                </div>

                <div className="color-grid">
                  <label className="color-swatch-card">
                    <span
                      className="color-swatch-dot"
                      style={{ background: settings.overlay.active_color }}
                    />
                    <div className="color-swatch-meta">
                      <span className="color-swatch-name">逐字高亮色</span>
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
                      <span className="color-swatch-name">未唱歌词色</span>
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
                      <span className="color-swatch-name">描边 / 阴影色</span>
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
                      <span className="setting-row-title">解锁态底板透明度</span>
                      <span className="setting-row-desc">
                        锁定穿透后底板会自动全透明，仅保留纯文字
                      </span>
                    </div>
                    <div className="setting-row-ctrl">
                      <FontSizeControl
                        inline
                        min={0}
                        max={85}
                        unit="%"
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
                  <h3>主界面与系统行为</h3>
                  <span>界面缩放、播放器捕获与本地歌词库</span>
                </div>

                <div className="setting-rows">
                  <div className="setting-row">
                    <div className="setting-row-info">
                      <span className="setting-row-title">主界面整体缩放</span>
                      <span className="setting-row-desc">
                        支持 Ctrl + 滚轮、Ctrl + ± / 0 快速调整
                      </span>
                    </div>
                    <div className="setting-row-ctrl">
                      <FontSizeControl
                        inline
                        min={85}
                        max={180}
                        unit="%"
                        value={Math.round((settings.ui_scale || 1) * 100)}
                        onCommit={(pct) => setUiScalePct(pct)}
                      />
                    </div>
                  </div>

                  <div className="setting-row">
                    <div className="setting-row-info">
                      <span className="setting-row-title">主界面字体</span>
                      <span className="setting-row-desc">
                        自定义应用主窗口全局显示字体
                      </span>
                    </div>
                    <div className="setting-row-ctrl">
                      <FontPicker
                        value={settings.ui_font_family || "Microsoft YaHei UI"}
                        fonts={systemFonts}
                        onChange={(v) =>
                          saveSettings({ ...settings, ui_font_family: v })
                        }
                      />
                    </div>
                  </div>

                  <div className="setting-row">
                    <div className="setting-row-info">
                      <span className="setting-row-title">关闭主面板时</span>
                      <span className="setting-row-desc">
                        最小化到托盘后桌面歌词继续运行，点击右下角系统托盘图标可重新打开主界面
                      </span>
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
                        最小化到托盘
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
                        退出程序
                      </button>
                    </div>
                  </div>

                  <div className="setting-row">
                    <div className="setting-row-info">
                      <span className="setting-row-title">SMTC 捕获目标</span>
                      <span className="setting-row-desc">
                        自动识别优先监听音乐播放器（QQ / 网易云 / Apple Music），避免被浏览器抢占；Apple Music 跨区英文/音译歌名自动反查原名
                      </span>
                    </div>
                    <div className="segmented">
                      {(
                        [
                          { id: "auto", label: "自动识别" },
                          { id: "qqmusic", label: "QQ 音乐" },
                          { id: "cloudmusic", label: "网易云" },
                          { id: "applemusic", label: "Apple Music" },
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
                      <span className="setting-row-title">歌词优先源</span>
                      <span className="setting-row-desc">
                        默认优先使用网易云音乐歌词与翻译；若无有效时间轴则自动由 QQ 音乐补位
                      </span>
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
                        网易云音乐 (推荐)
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
                        QQ 音乐
                      </button>
                    </div>
                  </div>

                  <div className="setting-row">
                    <div className="setting-row-info">
                      <span className="setting-row-title">全局时间轴偏移</span>
                      <span className="setting-row-desc">
                        正值提前、负值延后，叠加于每首歌独立偏移之上
                      </span>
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
                      <span className="setting-row-title">新歌自动生成日语汉字注音</span>
                      <span className="setting-row-desc">
                        仅对含日语假名的歌曲自动生成 ruby.lrc
                      </span>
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
                      <span className="setting-row-title">自动补全罗马音音译</span>
                      <span className="setting-row-desc">
                        无官方音译时基于注音自动生成 roma.lrc
                      </span>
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
                      <span className="setting-row-title">本地歌词保存目录</span>
                      <span className="setting-row-desc">
                        所有下载与修改后的 lyric / trans / ruby / roma 文件均保存在此目录
                      </span>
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
                        打开目录
                      </button>
                      <button
                        className="btn"
                        style={{ flexShrink: 0 }}
                        title="打开搜索匹配诊断日志 data/logs/search.log"
                        onClick={() =>
                          invoke<string>("open_search_log")
                            .then((p) => showToast(`已打开日志目录 (${p})`))
                            .catch((e) => showToast(`打开日志失败: ${e}`))
                        }
                      >
                        搜索日志
                      </button>
                    </div>
                  </div>
                </div>
              </section>

              <div className="settings-footnote">
                <span>
                  全局快捷键：<code>Ctrl + Shift + L</code> 锁定 / 解锁桌面歌词穿透
                </span>
                <span>
                  SMTC 会话：
                  {player?.smtc_sessions?.length
                    ? player.smtc_sessions.join(" · ")
                    : "暂无活跃会话"}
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
            <h3 style={{ fontSize: 15 }}>微调汉字注音</h3>
            <div style={{ fontSize: 13, color: "var(--muted)" }}>
              原词：<strong style={{ color: "var(--text)", fontSize: 18 }}>{editingRuby.ruby.base}</strong>
              <span style={{ marginLeft: 8 }}>
                (字符范围 [{editingRuby.ruby.char_start}, {editingRuby.ruby.char_end}])
              </span>
            </div>
            <div className="field">
              <label>假名读音（留空则移除该词注音）</label>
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
              同时加入全局自定义词典 (<code>custom_readings.toml</code>)
            </label>
            <div style={{ display: "flex", justifyContent: "flex-end", gap: 8 }}>
              <button className="btn" onClick={() => setEditingRuby(null)}>
                取消
              </button>
              <button className="btn primary" onClick={handleSaveRubyModal}>
                保存到 ruby.lrc
              </button>
            </div>
          </div>
        </div>
      )}

      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}
