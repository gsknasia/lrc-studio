import { playbackPosition, detectPlayerKeyClient, getPlayerOffsetFromSettings } from "../shared/player";
import React, { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { GripHorizontal, Lock, Minus, Plus, SlidersHorizontal } from "lucide-react";

import { useOffsetWriter, useQueuedSettings } from "../shared/useQueuedWrites";
import { fmt, getMessages } from "../shared/i18n";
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

import type { LiveClockRef as ClockRef } from "../shared/player";

// React owns the lyric tree, but the sweep value has exactly one owner:
// the committed DOM. Never mix style props with per-frame writes.
interface SweepElement {
  el: HTMLElement;
  interval: { start: number; end: number } | null;
}

interface CommittedSweep {
  song: LoadedSong | null;
  activeIdx: number;
  elements: SweepElement[];
}

function paintSweep(elements: SweepElement[], idx: number, pos: number) {
  for (const { el, interval } of elements) {
    const progress = idx < 0 ? 0 : !interval ? 1
      : interval.end <= interval.start ? Number(pos >= interval.start)
      : computeSweepProgress(interval.start, interval.end, pos);
    const pct = (progress * 100).toFixed(2) + "%";
    if (el.style.getPropertyValue("--sweep") !== pct) el.style.setProperty("--sweep", pct);
  }
}

export default function OverlayApp() {
  const [failure, setFailure] = useState("");
  useEffect(() => {
    if (!failure) return;
    const timer = window.setTimeout(() => setFailure(""), 4000);
    return () => window.clearTimeout(timer);
  }, [failure]);
  const messagesRef = useRef(getMessages(undefined).t);
  const { settings, setSettings, saveSettings } = useQueuedSettings(err =>
    setFailure(fmt(messagesRef.current.toastSaveSettingsFailed, { err: String(err) })));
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
  messagesRef.current = t;

  useEffect(() => {
    document.documentElement.lang = locale;
  }, [locale]);

  const fpsLimitRef = useRef<number>(120);
  const overlayVisibleRef = useRef<boolean>(true);
  const wakeLoopRef = useRef<(() => void) | null>(null);
  const sweepStageRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    fpsLimitRef.current = settings?.animation_fps_limit ?? 120;
    overlayVisibleRef.current = settings?.overlay.visible ?? true;
    wakeLoopRef.current?.();
  }, [settings?.animation_fps_limit, settings?.overlay.visible]);

  const songRef = useRef<LoadedSong | null>(null);
  const songRevisionRef = useRef(0);
  const committedSweepRef = useRef<CommittedSweep | null>(null);
  useLayoutEffect(() => {
    songRef.current = song;
  }, [song]);

  useEffect(() => {
    let mounted = true;
    let lastTick: PlayerTickPayload | undefined;
    let seenSong = false, seenSettings = false;
    let rafId = 0;
    let lineTimer: number | undefined;
    let lastDrawNow = 0;

    const stopLoop = () => {
      window.clearTimeout(lineTimer);
      lineTimer = undefined;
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
      const pos = playbackPosition(c, now);
      const nextDisplay = Math.round(pos + c.effectiveOffsetMs);
      const curSong = songRef.current;
      if (!curSong || curSong.meta.no_lyrics || !curSong.lines.length) return;
      const idxNow = findActiveLineIndex(curSong.lines, nextDisplay);
      const committed = committedSweepRef.current;
      if (!committed || committed.song !== curSong || committed.activeIdx !== idxNow) {
        // The layout effect paints and restarts the loop after the new
        // line has committed. Updating here would target the old nodes.
        setDisplayPosMs(nextDisplay);
        return;
      }

      paintSweep(committed.elements, idxNow, nextDisplay);
      if (!c.isPlaying || (c.durationMs > 0 && pos >= c.durationMs)) return;

      // Rendered intervals, not the raw words, are authoritative.
      // A ruby may span a gap between words; uncovered characters inherit
      // the line timing and a zero-length word is rendered for at least 1ms.
      let active = false;
      let wakeAt = curSong.lines[idxNow + 1]?.start_ms ?? Infinity;
      if (idxNow >= 0) {
        for (const { interval } of committed.elements) {
          if (!interval) continue;
          const { start, end } = interval;
          if (nextDisplay >= start && nextDisplay < end) active = true;
          else if (start > nextDisplay) wakeAt = Math.min(wakeAt, start);
        }
      }
      if (active) {
        rafId = requestAnimationFrame(loop);
      } else if (Number.isFinite(wakeAt)) {
        lineTimer = window.setTimeout(ensureLoop, Math.min(60_000, Math.max(1, wakeAt - nextDisplay)));
      }
    };

    const ensureLoop = () => {
      if (!mounted) return;
      if (songRef.current?.meta.no_lyrics) return stopLoop();
      window.clearTimeout(lineTimer);
      lineTimer = undefined;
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

    const initialize = () => invoke<OverlayInitialStatePayload>("get_overlay_initial_state")
      .then((init) => {
        if (!mounted) return;
        if (!seenSettings) setSettings(init.settings);
        if (!seenSong && (!lastTick || (lastTick.connected === init.connected &&
            lastTick.app_id === init.app_id && lastTick.title === init.title && lastTick.artist === init.artist &&
            lastTick.album === init.album))) {
          songRevisionRef.current += 1;
          setSong(init.current_song);
        }
        if (lastTick) return;
        setConnected(init.connected);
        setTrackHint(
          init.title
            ? `${init.title}${init.artist ? ` - ${init.artist}` : ""}`
            : "",
        );
        const effOff =
          getPlayerOffsetFromSettings(init.settings, detectPlayerKeyClient(init.app_id)) +
          (init.current_song?.meta.offset_ms ?? 0);
        clockRef.current = {
          basePosMs: init.position_ms,
          basePerfMs: performance.now(),
          isPlaying: init.is_playing,
          effectiveOffsetMs: effOff,
          durationMs: init.duration_ms,
        };
        setDisplayPosMs(init.position_ms + effOff);
        ensureLoop();
      })
      .catch(error => { if (mounted) setFailure(String(error)); });

    let lastConnected: boolean | null = null;
    let lastHint: string | null = null;
    const unlistenTick = listen<PlayerTickPayload>("player-tick", (ev) => {
      if (!mounted) return;
      const p = lastTick = ev.payload;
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
      if (!mounted) return;
      seenSong = true;
      songRevisionRef.current += 1;
      setSong(ev.payload);
      ensureLoop();
    });

    const unlistenSettings = listen<AppSettings>("settings-updated", (ev) => {
      if (!mounted) return;
      seenSettings = true;
      setSettings(ev.payload);
      ensureLoop();
    });

    const subscriptions = [unlistenTick, unlistenSong, unlistenSettings];
    void Promise.allSettled(subscriptions).then(results => {
      if (!mounted) return;
      for (const result of results) {
        if (result.status === "rejected") setFailure(String(result.reason));
      }
      return initialize();
    });

    return () => {
      mounted = false;
      wakeLoopRef.current = null;
      stopLoop();
      document.removeEventListener("visibilitychange", onVisibilityChange);
      for (const sub of subscriptions) void sub.then(stop => stop()).catch(console.error);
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

  useLayoutEffect(() => {
    const elements = Array.from(
      sweepStageRef.current?.querySelectorAll<HTMLElement>("[data-sweep]") ?? [],
      el => ({
        el,
        interval: el.hasAttribute("data-sweep-start") && el.hasAttribute("data-sweep-end")
          ? { start: Number(el.dataset.sweepStart), end: Number(el.dataset.sweepEnd) }
          : null,
      }),
    );
    committedSweepRef.current = { song, activeIdx, elements };
    const c = clockRef.current;
    const pos = Math.round(playbackPosition(c, performance.now()) + c.effectiveOffsetMs);
    const currentIdx = findActiveLineIndex(lines, pos);
    if (currentIdx !== activeIdx) {
      // Song changes can commit before the next animation frame. Snap
      // synchronously to the correct line before the browser paints it.
      setDisplayPosMs(pos);
      return;
    }
    paintSweep(elements, activeIdx, pos);
    wakeLoopRef.current?.();
  }, [song, activeIdx, currentLine, segments]);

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

  const patchOverlay = (patch: Partial<OverlaySettings>) => {
    if (settings) saveSettings({ ...settings, overlay: { ...settings.overlay, ...patch } });
  };

  const writer = useOffsetWriter(song?.folder_path ?? "", false, err =>
    setFailure(fmt(t.toastOffsetFailed, { err: String(err) })), undefined, saved =>
      setSong(current => current?.folder_path === saved.folder_path
        ? { ...current, meta: { ...current.meta, offset_ms: saved.meta.offset_ms } } : current),
    () => songRevisionRef.current);
  const nudgeOffset = (delta: number) => {
    if (song) writer.add(song.folder_path, song.meta.offset_ms, delta);
  };

  const handleToggleLock = async () => {
    await invoke("toggle_overlay_lock").catch(error => setFailure(String(error)));
  };

  const handleShowMain = async () => {
    await invoke("show_main_window").catch(error => setFailure(String(error)));
  };

  const isPinned =
    overlay.position_mode === "bottom_center" ||
    overlay.position_mode === "top_center";

  const handleStartDrag = () => {
    if (!overlay.locked && !isPinned) {
      getCurrentWindow().startDragging().catch(error => setFailure(String(error)));
    }
  };

  const renderChunk = (chunk: TimedCharChunk, key: string) => (
    <span
      key={key}
      className="karaoke-chunk"
      data-sweep=""
      data-sweep-start={chunk.isVerbatim ? chunk.startMs : undefined}
      data-sweep-end={chunk.isVerbatim ? chunk.endMs : undefined}
      style={{
        backgroundImage: `linear-gradient(90deg, ${overlay.active_color} var(--sweep, 0%), ${overlay.inactive_color} var(--sweep, 0%))`,
      }}
    >
      {chunk.text}
    </span>
  );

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
        if (e.button === 0 && !overlay.locked && (e.target as HTMLElement).closest(".overlay-toolbar") === null) {
          handleStartDrag();
        }
      }}
    >
      {failure && <div role="alert" style={{ background: "#18181b", color: "white", padding: 4 }}>{failure}</div>}
      {!overlay.locked && (
        <div className="overlay-toolbar">
          {!isPinned ? (
            <span className="tb-drag" onMouseDown={e => { if (e.button === 0) handleStartDrag(); }}>
              <GripHorizontal size={13} /> {t.overlayDrag}
            </span>
          ) : overlay.position_mode === "top_center" ? (
            <button
              className="tb-btn active"
              title={t.overlayUnpinTitle}
              onClick={() => patchOverlay({ position_mode: "custom" })}
            >
              {t.overlayPinnedTop}
            </button>
          ) : null}
          <button
            className={`tb-btn ${overlay.position_mode === "bottom_center" ? "active" : ""}`}
            title={t.overlayPinBottomTitle}
            aria-pressed={overlay.position_mode === "bottom_center"}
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
            aria-pressed={overlay.show_ruby}
            onClick={() => patchOverlay({ show_ruby: !overlay.show_ruby })}
          >
            {t.overlayRuby}
          </button>
          <button
            className={`tb-btn ${overlay.show_romaji ? "active" : ""}`}
            aria-pressed={overlay.show_romaji}
            onClick={() => patchOverlay({ show_romaji: !overlay.show_romaji })}
          >
            {t.overlayRomaji}
          </button>
          <button
            className={`tb-btn ${overlay.show_translation ? "active" : ""}`}
            aria-pressed={overlay.show_translation}
            onClick={() =>
              patchOverlay({ show_translation: !overlay.show_translation })
            }
          >
            {t.overlayTrans}
          </button>
          <button
            className={`tb-btn ${overlay.dual_line ? "active" : ""}`}
            aria-pressed={overlay.dual_line}
            onClick={() => patchOverlay({ dual_line: !overlay.dual_line })}
          >
            {t.overlayDual}
          </button>
          <span className="tb-sep" />
          <button
            className="tb-btn"
            title={t.overlayShrinkFontTitle}
            aria-label={t.overlayShrinkFontTitle}
            onClick={() =>
              patchOverlay({ font_size: Math.max(16, overlay.font_size - 2) })
            }
          >
            <Minus size={12} />
          </button>
          <button
            className="tb-btn"
            title={t.overlayGrowFontTitle}
            aria-label={t.overlayGrowFontTitle}
            onClick={() =>
              patchOverlay({ font_size: Math.min(96, overlay.font_size + 2) })
            }
          >
            <Plus size={12} />
          </button>
          <span className="tb-sep" />
          <button className="tb-btn" title={t.overlayOpenMainTitle} aria-label={t.overlayOpenMainTitle} onClick={handleShowMain}>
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
              ref={sweepStageRef}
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
                        renderChunk(c, `p-${idx}-${ci}`),
                      )}
                    </React.Fragment>
                  );
                }

                return (
                  <span key={`r-${idx}`} className="lyric-ruby">
                    <span className="lyric-ruby-base">
                      {seg.chunks.map((c, ci) =>
                        renderChunk(c, `r-${idx}-${ci}`),
                      )}
                    </span>
                    <span
                      className="lyric-rt karaoke-chunk"
                      data-sweep=""
                      data-sweep-start={seg.isVerbatim ? seg.startMs : undefined}
                      data-sweep-end={seg.isVerbatim ? seg.endMs : undefined}
                      style={{
                        fontSize: `${overlay.ruby_font_size}px`,
                        fontFamily: formatCssFontFamily(
                          overlay.ruby_font_family || overlay.font_family,
                        ),
                        backgroundImage: `linear-gradient(90deg, ${overlay.active_color} var(--sweep, 0%), ${overlay.inactive_color} var(--sweep, 0%))`,
                      } as React.CSSProperties}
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
