import React, { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { GripHorizontal, Lock, Minus, Plus, SlidersHorizontal } from "lucide-react";

import { getMessages } from "../shared/i18n";
import {
  buildRenderSegments,
  computeSweepProgress,
  findActiveLineIndex,
  formatCssFontFamily,
  type TimedCharChunk,
} from "../shared/lyricRender";
import type {
  AppSettings,
  LoadedSong,
  OverlayInitialStatePayload,
  OverlaySettings,
  PlayerTickPayload,
} from "../shared/types";

const DEFAULT_OVERLAY: OverlaySettings = {
  visible: true,
  locked: false,
  font_size: 32,
  ruby_font_size: 13,
  sub_font_size: 17,
  romaji_font_size: 14,
  translation_font_size: 17,
  next_line_font_size: 20,
  show_ruby: true,
  show_romaji: false,
  show_translation: true,
  dual_line: false,
  active_color: "#38f9d7",
  inactive_color: "#f1f5f9",
  stroke_color: "#090d16",
  bg_opacity: 0.28,
  font_family: "'Yu Gothic UI', 'Hiragino Sans', 'Microsoft YaHei UI', sans-serif",
  ruby_font_family: "'Yu Gothic UI', 'Hiragino Sans', 'Meiryo', sans-serif",
  romaji_font_family: "'Segoe UI', 'Inter', 'Helvetica Neue', sans-serif",
  translation_font_family: "'Microsoft YaHei UI', 'PingFang SC', 'Noto Sans SC', sans-serif",
  position_mode: "custom",
  bottom_margin: 14,
};

interface ClockRef {
  basePosMs: number;
  basePerfMs: number;
  isPlaying: boolean;
  effectiveOffsetMs: number;
  durationMs: number;
}

function detectOverlayPlayerKey(appId: string | undefined | null): string {
  const lower = (appId || "").toLowerCase();
  if (lower.includes("qqmusic")) return "qqmusic";
  if (lower.includes("cloudmusic") || lower.includes("netease")) return "cloudmusic";
  if (lower.includes("applemusic") || lower.includes("appleinc.applemusic") || lower.includes("itunes")) {
    return "applemusic";
  }
  return "other";
}

function getOverlayGlobalOffset(settings: AppSettings, appId: string): number {
  const key = detectOverlayPlayerKey(appId);
  const po = settings.player_offsets;
  if (po) {
    if (key === "qqmusic") return po.qqmusic ?? 0;
    if (key === "cloudmusic") return po.cloudmusic ?? 0;
    if (key === "applemusic") return po.applemusic ?? 0;
    if ((po.other ?? 0) !== 0) return po.other;
  }
  return settings.global_offset_ms ?? 0;
}

export default function OverlayApp() {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [song, setSong] = useState<LoadedSong | null>(null);
  const [connected, setConnected] = useState(false);
  const [trackHint, setTrackHint] = useState("");
  const [displayPosMs, setDisplayPosMs] = useState(0);

  const clockRef = useRef<ClockRef>({
    basePosMs: 0,
    basePerfMs: performance.now(),
    isPlaying: false,
    effectiveOffsetMs: 0,
    durationMs: 0,
  });

  const overlay = settings?.overlay ?? DEFAULT_OVERLAY;
  const { locale, t } = useMemo(
    () => getMessages(settings?.language),
    [settings?.language],
  );

  useEffect(() => {
    document.documentElement.lang = locale;
  }, [locale]);

  const fpsLimitRef = useRef<number>(120);
  const overlayVisibleRef = useRef<boolean>(true);
  const wakeLoopRef = useRef<(() => void) | null>(null);
  useEffect(() => {
    fpsLimitRef.current = settings?.animation_fps_limit ?? 120;
    overlayVisibleRef.current = settings?.overlay.visible ?? true;
    wakeLoopRef.current?.();
  }, [settings?.animation_fps_limit, settings?.overlay.visible]);

  const songRef = useRef<LoadedSong | null>(null);
  const songSyncVerRef = useRef<number>(0);
  useEffect(() => {
    songRef.current = song;
    songSyncVerRef.current += 1;
    wakeLoopRef.current?.();
  }, [song]);

  useEffect(() => {
    let mounted = true;
    let rafId = 0;
    let lastDrawNow = 0;
    let lastEmittedPos = -1;
    let lastEmittedLineIdx = -2;
    let lastSeenSongVer = -1;

    const stopLoop = () => {
      if (rafId) {
        cancelAnimationFrame(rafId);
        rafId = 0;
      }
    };

    const loop = (now: number) => {
      rafId = 0;
      if (document.hidden || !overlayVisibleRef.current) {
        return;
      }
      const limit = fpsLimitRef.current;
      if (limit > 0 && lastDrawNow > 0) {
        const minInterval = 1000 / limit;
        if (now - lastDrawNow < minInterval - 0.5) {
          rafId = requestAnimationFrame(loop);
          return;
        }
      }
      lastDrawNow = now;

      const c = clockRef.current;
      let pos = c.basePosMs;
      if (c.isPlaying) {
        pos += now - c.basePerfMs;
        if (c.durationMs > 0 && pos > c.durationMs) {
          pos = c.durationMs;
        }
      }
      const nextDisplay = Math.max(0, Math.round(pos + c.effectiveOffsetMs));
      const curSong = songRef.current;
      const songChanged = songSyncVerRef.current !== lastSeenSongVer;
      if (songChanged) {
        lastSeenSongVer = songSyncVerRef.current;
        lastEmittedPos = -1;
        lastEmittedLineIdx = -2;
      }

      const isVerbatim = curSong?.meta.lyric_type === "verbatim";
      if (!isVerbatim) {
        // Line-level songs have NO per-character karaoke sweep — only re-render when the active line changes!
        const idxNow = findActiveLineIndex(curSong?.lines ?? [], nextDisplay);
        if (idxNow !== lastEmittedLineIdx || lastEmittedPos < 0) {
          lastEmittedLineIdx = idxNow;
          lastEmittedPos = nextDisplay;
          setDisplayPosMs(nextDisplay);
        }
      } else if (nextDisplay !== lastEmittedPos) {
        lastEmittedPos = nextDisplay;
        setDisplayPosMs(nextDisplay);
      }

      // Event-driven rAF: stop spinning completely when paused so V8/Chromium can GC & idle!
      if (c.isPlaying && !document.hidden && overlayVisibleRef.current) {
        rafId = requestAnimationFrame(loop);
      }
    };

    const ensureLoop = () => {
      if (!mounted) return;
      if (document.hidden || !overlayVisibleRef.current) {
        stopLoop();
        return;
      }
      if (!rafId) {
        lastDrawNow = 0;
        rafId = requestAnimationFrame(loop);
      }
    };
    wakeLoopRef.current = ensureLoop;

    const onVisibilityChange = () => {
      if (document.hidden) {
        stopLoop();
      } else {
        ensureLoop();
      }
    };
    document.addEventListener("visibilitychange", onVisibilityChange);

    invoke<OverlayInitialStatePayload>("get_overlay_initial_state")
      .then((init) => {
        if (!mounted) return;
        setSettings(init.settings);
        setSong(init.current_song);
        setConnected(init.connected);
        setTrackHint(
          init.title
            ? `${init.title}${init.artist ? ` - ${init.artist}` : ""}`
            : "",
        );
        const effOff =
          getOverlayGlobalOffset(init.settings, init.app_id) +
          (init.current_song?.meta.offset_ms ?? 0);
        clockRef.current = {
          basePosMs: init.position_ms,
          basePerfMs: performance.now(),
          isPlaying: init.is_playing,
          effectiveOffsetMs: effOff,
          durationMs: init.duration_ms,
        };
        setDisplayPosMs(Math.max(0, init.position_ms + effOff));
        ensureLoop();
      })
      .catch(() => {});

    let lastConnected: boolean | null = null;
    let lastHint: string | null = null;
    const unlistenTick = listen<PlayerTickPayload>("player-tick", (ev) => {
      const p = ev.payload;
      if (p.connected !== lastConnected) {
        lastConnected = p.connected;
        setConnected(p.connected);
      }
      const nextHint = p.title ? `${p.title}${p.artist ? ` - ${p.artist}` : ""}` : "";
      if (nextHint !== lastHint) {
        lastHint = nextHint;
        setTrackHint(nextHint);
      }
      clockRef.current = {
        basePosMs: p.position_ms,
        basePerfMs: performance.now(),
        isPlaying: p.is_playing,
        effectiveOffsetMs: p.effective_offset_ms,
        durationMs: p.duration_ms,
      };
      ensureLoop();
    });

    const unlistenSong = listen<LoadedSong | null>("song-loaded", (ev) => {
      setSong(ev.payload);
      ensureLoop();
    });

    const unlistenSettings = listen<AppSettings>("settings-updated", (ev) => {
      setSettings(ev.payload);
      ensureLoop();
    });

    return () => {
      mounted = false;
      wakeLoopRef.current = null;
      stopLoop();
      document.removeEventListener("visibilitychange", onVisibilityChange);
      unlistenTick.then((f) => f());
      unlistenSong.then((f) => f());
      unlistenSettings.then((f) => f());
    };
  }, []);

  const lines = song?.lines ?? [];
  const activeIdx = useMemo(
    () => findActiveLineIndex(lines, displayPosMs),
    [lines, displayPosMs],
  );
  const currentLine = activeIdx >= 0 ? lines[activeIdx] : lines[0] ?? null;
  const nextLine =
    activeIdx >= 0 && activeIdx + 1 < lines.length ? lines[activeIdx + 1] : null;

  const segments = useMemo(() => {
    if (!currentLine) return [];
    return buildRenderSegments(currentLine, overlay.show_ruby);
  }, [currentLine, overlay.show_ruby]);

  const songTrackFlags = useMemo(() => {
    let hasRuby = false;
    let hasRomaji = false;
    let hasTranslation = false;
    for (const l of lines) {
      if (!hasRuby && l.ruby_status.status === "verified" && l.rubies.length > 0) {
        hasRuby = true;
      }
      if (!hasRomaji && Boolean(l.romaji?.trim())) {
        hasRomaji = true;
      }
      if (!hasTranslation && Boolean(l.translation?.trim())) {
        hasTranslation = true;
      }
      if (hasRuby && hasRomaji && hasTranslation) break;
    }
    return { hasRuby, hasRomaji, hasTranslation };
  }, [lines]);

  const isTopPinned = overlay.position_mode === "top_center";
  const reserveRubySlot = overlay.show_ruby && songTrackFlags.hasRuby;
  const mainLinePx = Math.round(overlay.font_size * 1.25);
  const rubyLinePx = Math.round(overlay.ruby_font_size * 1.18);
  const romaSize = overlay.romaji_font_size ?? Math.max(12, overlay.sub_font_size - 2);
  const transSize = overlay.translation_font_size ?? overlay.sub_font_size;
  const nextSize = overlay.next_line_font_size ?? Math.max(16, Math.round(overlay.font_size * 0.62));
  const romaLinePx = Math.round(romaSize * 1.32);
  const transLinePx = Math.round(transSize * 1.32);
  const nextLinePx = Math.round(nextSize * 1.32);

  const shadowFilter = `drop-shadow(0 0 2px ${overlay.stroke_color}) drop-shadow(0 2px 5px ${overlay.stroke_color})`;

  const patchOverlay = async (patch: Partial<OverlaySettings>) => {
    if (!settings) return;
    const updated: AppSettings = {
      ...settings,
      overlay: { ...settings.overlay, ...patch },
    };
    setSettings(updated);
    await invoke("update_settings", { newSettings: updated }).catch(() => {});
  };

  const pendingOffsetRef = useRef<number | null>(null);
  const offsetTimerRef = useRef<number | null>(null);

  useEffect(() => {
    if (offsetTimerRef.current) {
      window.clearTimeout(offsetTimerRef.current);
      offsetTimerRef.current = null;
    }
    pendingOffsetRef.current = null;
  }, [song?.folder_path]);

  const nudgeOffset = (delta: number) => {
    if (!song) return;
    const base = pendingOffsetRef.current ?? song.meta.offset_ms;
    const next = base + delta;
    pendingOffsetRef.current = next;
    const folderPath = song.folder_path;

    if (offsetTimerRef.current) {
      window.clearTimeout(offsetTimerRef.current);
    }
    offsetTimerRef.current = window.setTimeout(() => {
      const toCommit = pendingOffsetRef.current;
      offsetTimerRef.current = null;
      if (toCommit === null) return;
      invoke("set_song_offset", {
        offsetMs: toCommit,
        folderPath,
      })
        .catch(() => {})
        .finally(() => {
          if (pendingOffsetRef.current === toCommit) {
            pendingOffsetRef.current = null;
          }
        });
    }, 400);
  };

  const handleToggleLock = async () => {
    await invoke("toggle_overlay_lock").catch(() => {});
  };

  const handleShowMain = async () => {
    await invoke("show_main_window").catch(() => {});
  };

  const isPinned =
    overlay.position_mode === "bottom_center" ||
    overlay.position_mode === "top_center";

  const handleStartDrag = () => {
    if (!overlay.locked && !isPinned) {
      getCurrentWindow().startDragging().catch(() => {});
    }
  };

  const renderChunk = (chunk: TimedCharChunk, key: string, forceFull: boolean) => {
    const prog = forceFull
      ? 1
      : chunk.isVerbatim
        ? computeSweepProgress(chunk.startMs, chunk.endMs, displayPosMs)
        : activeIdx >= 0
          ? 1
          : 0;
    const pct = (prog * 100).toFixed(2);
    return (
      <span
        key={key}
        className="karaoke-chunk"
        style={{
          backgroundImage: `linear-gradient(90deg, ${overlay.active_color} ${pct}%, ${overlay.inactive_color} ${pct}%)`,
        }}
      >
        {chunk.text}
      </span>
    );
  };

  return (
    <div
      className={`overlay-shell ${overlay.locked ? "locked" : "unlocked"}${
        isTopPinned ? " pos-top" : ""
      }`}
      style={{
        fontFamily: formatCssFontFamily(overlay.font_family),
        backgroundColor: overlay.locked
          ? "transparent"
          : `rgba(10, 14, 24, ${overlay.bg_opacity})`,
      }}
      onMouseDown={(e) => {
        if (!overlay.locked && (e.target as HTMLElement).closest(".overlay-toolbar") === null) {
          handleStartDrag();
        }
      }}
    >
      {!overlay.locked && (
        <div className="overlay-toolbar">
          {!isPinned ? (
            <span className="tb-drag" data-tauri-drag-region>
              <GripHorizontal size={13} /> {t.overlayDrag}
            </span>
          ) : (
            <button
              className="tb-btn active"
              title={t.overlayUnpinTitle}
              onClick={() => patchOverlay({ position_mode: "custom" })}
            >
              {overlay.position_mode === "bottom_center"
                ? t.overlayPinnedBottom
                : t.overlayPinnedTop}
            </button>
          )}
          <button
            className={`tb-btn ${overlay.position_mode === "bottom_center" ? "active" : ""}`}
            title={t.overlayPinBottomTitle}
            onClick={() =>
              patchOverlay({
                position_mode:
                  overlay.position_mode === "bottom_center"
                    ? "custom"
                    : "bottom_center",
              })
            }
          >
            {t.overlayPinBottom}
          </button>
          <span className="tb-sep" />
          <button
            className="tb-btn"
            title={t.overlayAdvance100Title}
            onClick={() => nudgeOffset(100)}
          >
            +0.1s
          </button>
          <button
            className="tb-btn"
            title={t.overlayDelay100Title}
            onClick={() => nudgeOffset(-100)}
          >
            -0.1s
          </button>
          <span className="tb-sep" />
          <button
            className={`tb-btn ${overlay.show_ruby ? "active" : ""}`}
            onClick={() => patchOverlay({ show_ruby: !overlay.show_ruby })}
          >
            {t.overlayRuby}
          </button>
          <button
            className={`tb-btn ${overlay.show_romaji ? "active" : ""}`}
            onClick={() => patchOverlay({ show_romaji: !overlay.show_romaji })}
          >
            {t.overlayRomaji}
          </button>
          <button
            className={`tb-btn ${overlay.show_translation ? "active" : ""}`}
            onClick={() =>
              patchOverlay({ show_translation: !overlay.show_translation })
            }
          >
            {t.overlayTrans}
          </button>
          <button
            className={`tb-btn ${overlay.dual_line ? "active" : ""}`}
            onClick={() => patchOverlay({ dual_line: !overlay.dual_line })}
          >
            {t.overlayDual}
          </button>
          <span className="tb-sep" />
          <button
            className="tb-btn"
            title={t.overlayShrinkFontTitle}
            onClick={() =>
              patchOverlay({ font_size: Math.max(18, overlay.font_size - 2) })
            }
          >
            <Minus size={12} />
          </button>
          <button
            className="tb-btn"
            title={t.overlayGrowFontTitle}
            onClick={() =>
              patchOverlay({ font_size: Math.min(64, overlay.font_size + 2) })
            }
          >
            <Plus size={12} />
          </button>
          <span className="tb-sep" />
          <button className="tb-btn" title={t.overlayOpenMainTitle} onClick={handleShowMain}>
            <SlidersHorizontal size={12} />
          </button>
          <button
            className="tb-btn lock-btn"
            title={t.overlayToolbarLockTitle}
            onClick={handleToggleLock}
          >
            <Lock size={11} /> {t.overlayLock}
          </button>
        </div>
      )}

      <div className="lyric-stage" style={{ filter: shadowFilter }}>
        {song?.meta.no_lyrics ? null : currentLine ? (
          <>
            <div
              className="lyric-main-line"
              style={
                {
                  fontSize: `${overlay.font_size}px`,
                  fontFamily: formatCssFontFamily(overlay.font_family),
                  "--ov-main-lh": `${mainLinePx}px`,
                  "--ov-ruby-lh": `${rubyLinePx}px`,
                } as React.CSSProperties
              }
            >
              {reserveRubySlot && (
                <span
                  className="lyric-ruby lyric-ruby-strut"
                  aria-hidden="true"
                  style={{ height: `${mainLinePx + rubyLinePx + 1}px` }}
                />
              )}
              {segments.length === 0 && !reserveRubySlot && (
                <span
                  className="karaoke-chunk lyric-slot-empty"
                  aria-hidden="true"
                  style={{ height: `${mainLinePx}px`, lineHeight: `${mainLinePx}px` }}
                >
                  {"\u00A0"}
                </span>
              )}
              {segments.map((seg, idx) => {
                if (seg.kind === "plain") {
                  return (
                    <React.Fragment key={`p-${idx}`}>
                      {seg.chunks.map((c, ci) =>
                        renderChunk(c, `p-${idx}-${ci}`, false),
                      )}
                    </React.Fragment>
                  );
                }

                const rtProg = seg.isVerbatim
                  ? computeSweepProgress(seg.startMs, seg.endMs, displayPosMs)
                  : activeIdx >= 0
                    ? 1
                    : 0;
                const rtPct = (rtProg * 100).toFixed(2);
                return (
                  <span key={`r-${idx}`} className="lyric-ruby">
                    <span className="lyric-ruby-base">
                      {seg.chunks.map((c, ci) =>
                        renderChunk(c, `r-${idx}-${ci}`, false),
                      )}
                    </span>
                    <span
                      className="lyric-rt karaoke-chunk"
                      style={{
                        fontSize: `${overlay.ruby_font_size}px`,
                        fontFamily: formatCssFontFamily(
                          overlay.ruby_font_family || overlay.font_family,
                        ),
                        backgroundImage: `linear-gradient(90deg, ${overlay.active_color} ${rtPct}%, ${overlay.inactive_color} ${rtPct}%)`,
                      }}
                    >
                      {seg.reading}
                    </span>
                  </span>
                );
              })}
            </div>

            {overlay.show_romaji &&
              (currentLine.romaji || songTrackFlags.hasRomaji) && (
                <div
                  className={`lyric-sub-line lyric-roma-line${
                    currentLine.romaji ? "" : " lyric-slot-empty"
                  }`}
                  aria-hidden={!currentLine.romaji || undefined}
                  style={{
                    fontSize: `${romaSize}px`,
                    lineHeight: `${romaLinePx}px`,
                    height: `${romaLinePx}px`,
                    fontFamily: formatCssFontFamily(
                      overlay.romaji_font_family || overlay.font_family,
                    ),
                  }}
                >
                  {currentLine.romaji || "\u00A0"}
                </div>
              )}

            {overlay.show_translation &&
              (currentLine.translation || songTrackFlags.hasTranslation) && (
                <div
                  className={`lyric-sub-line lyric-trans-line${
                    currentLine.translation ? "" : " lyric-slot-empty"
                  }`}
                  aria-hidden={!currentLine.translation || undefined}
                  style={{
                    fontSize: `${transSize}px`,
                    lineHeight: `${transLinePx}px`,
                    height: `${transLinePx}px`,
                    fontFamily: formatCssFontFamily(
                      overlay.translation_font_family || overlay.font_family,
                    ),
                  }}
                >
                  {currentLine.translation || "\u00A0"}
                </div>
              )}

            {overlay.dual_line && (nextLine || lines.length > 1) && (
              <div
                className={`lyric-next-line${nextLine ? "" : " lyric-slot-empty"}`}
                aria-hidden={!nextLine || undefined}
                style={{
                  fontSize: `${nextSize}px`,
                  lineHeight: `${nextLinePx}px`,
                  height: `${nextLinePx}px`,
                  fontFamily: formatCssFontFamily(overlay.font_family),
                  color: overlay.inactive_color,
                }}
              >
                {nextLine?.text || "\u00A0"}
              </div>
            )}
          </>
        ) : !overlay.locked ? (
          <div className="lyric-idle">
            {connected && trackHint
              ? `♪ ${trackHint}${t.overlayNoLyricsSuffix}`
              : t.overlayIdleWaiting}
          </div>
        ) : null}
      </div>
    </div>
  );
}
