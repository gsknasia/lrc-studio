import React, { useEffect, useMemo, useRef, useState } from "react";
import { ChevronLeft, ChevronRight, Eye, EyeOff, Music2, X } from "lucide-react";

import "./viewing.css";

import type { Messages } from "../shared/i18n";
import {
  buildRenderSegments,
  computeSweepProgress,
  findActiveLineIndex,
  formatCssFontFamily,
  formatTimeClock,
  type TimedCharChunk,
} from "../shared/lyricRender";
import type {
  AppSettings,
  LoadedSong,
  OverlaySettings,
  PlayerSnapshot,
} from "../shared/types";

export interface LiveClockRef {
  basePosMs: number;
  basePerfMs: number;
  isPlaying: boolean;
  effectiveOffsetMs: number;
  durationMs: number;
}

interface ViewingModeProps {
  song: LoadedSong | null;
  player: PlayerSnapshot | null;
  settings: AppSettings;
  coverSrc: string;
  coverFailed: boolean;
  onCoverError: () => void;
  clockRef: React.MutableRefObject<LiveClockRef>;
  t: Messages;
  exiting?: boolean;
  onExitViewing: () => void;
  onPatchOverlay: (patch: Partial<OverlaySettings>) => void;
  onToggleOverlayVisible: () => void;
}

interface LineSpring {
  y: number;
  vy: number;
  scale: number;
  vScale: number;
  opacity: number;
  vOpacity: number;
  blur: number;
  vBlur: number;
}

interface SweepUnit {
  kind: "char" | "space" | "ruby";
  text: string;
  reading?: string;
  startMs: number;
  endMs: number;
  isVerbatim: boolean;
}

const LATIN_WORD_RE = /[A-Za-z0-9'’\-]/;

function splitPlainChunk(chunk: TimedCharChunk): SweepUnit[] {
  const chars = Array.from(chunk.text);
  const total = Math.max(1, chars.length);
  const dur = Math.max(1, chunk.endMs - chunk.startMs);
  const units: SweepUnit[] = [];

  let i = 0;
  while (i < chars.length) {
    const ch = chars[i];
    if (ch === " " || ch === "\u3000") {
      units.push({
        kind: "space",
        text: " ",
        startMs: chunk.startMs + (i / total) * dur,
        endMs: chunk.startMs + ((i + 1) / total) * dur,
        isVerbatim: chunk.isVerbatim,
      });
      i++;
      continue;
    }
    let j = i + 1;
    if (LATIN_WORD_RE.test(ch)) {
      while (j < chars.length && LATIN_WORD_RE.test(chars[j])) j++;
    }
    units.push({
      kind: "char",
      text: chars.slice(i, j).join(""),
      startMs: chunk.startMs + (i / total) * dur,
      endMs: chunk.startMs + (j / total) * dur,
      isVerbatim: chunk.isVerbatim,
    });
    i = j;
  }
  return units;
}

function stepSpring(
  val: number,
  vel: number,
  target: number,
  stiffness: number,
  damping: number,
  dt: number,
): [number, number] {
  const force = (target - val) * stiffness - vel * damping;
  const nextVel = vel + force * dt;
  const nextVal = val + nextVel * dt;
  return [nextVal, nextVel];
}

function applySweepVars(el: HTMLElement, pct: number) {
  if (pct <= 0.01) {
    el.style.setProperty("--ps", "0%");
    el.style.setProperty("--pe", "0%");
  } else if (pct >= 99.99) {
    el.style.setProperty("--ps", "100%");
    el.style.setProperty("--pe", "100%");
  } else {
    const ps = Math.max(0, pct - 4.5);
    const pe = Math.min(100, pct + 1.2);
    el.style.setProperty("--ps", `${ps.toFixed(1)}%`);
    el.style.setProperty("--pe", `${pe.toFixed(1)}%`);
  }
}

export const ViewingMode: React.FC<ViewingModeProps> = ({
  song,
  player,
  settings,
  coverSrc,
  coverFailed,
  onCoverError,
  clockRef,
  t,
  exiting = false,
  onExitViewing,
  onPatchOverlay,
  onToggleOverlayVisible,
}) => {
  const overlay = settings.overlay;
  const lines = song?.lines ?? [];

  const shellRef = useRef<HTMLDivElement | null>(null);
  const viewportRef = useRef<HTMLDivElement | null>(null);
  const lineRefs = useRef<(HTMLDivElement | null)[]>([]);
  const springsRef = useRef<LineSpring[]>([]);
  const initializedRef = useRef<boolean>(false);
  const activeIdxRef = useRef<number>(-1);
  const jumpDeltaRef = useRef<number>(1);
  const switchAtRef = useRef<number>(performance.now());
  const hoveredIdxRef = useRef<number>(-1);
  const peekIdxRef = useRef<{ idx: number; until: number } | null>(null);

  // Direct DOM refs for progress bar & clock so 120fps loop causes ZERO React re-renders!
  const dProgFillRef = useRef<HTMLDivElement | null>(null);
  const dCurTimeRef = useRef<HTMLSpanElement | null>(null);
  const dRemTimeRef = useRef<HTMLSpanElement | null>(null);

  const [controlsOpen, setControlsOpen] = useState(false);
  const [blurEnabled, setBlurEnabled] = useState(true);
  const [mainScale, setMainScale] = useState<number>(() => {
    try {
      const saved = Number(window.localStorage.getItem("lrcstudio_vm_main_scale"));
      if (Number.isFinite(saved) && saved >= 0.7 && saved <= 1.6) {
        return saved;
      }
    } catch {
      // ignore storage access errors
    }
    return 1.0;
  });

  const nudgeMainScale = (delta: number) => {
    setMainScale((prev) => {
      const next = Math.max(0.7, Math.min(1.6, Number((prev + delta).toFixed(2))));
      try {
        window.localStorage.setItem("lrcstudio_vm_main_scale", String(next));
      } catch {
        // ignore
      }
      return next;
    });
  };

  // Support Ctrl + Wheel inside Viewing Mode to smoothly scale main lyrics
  useEffect(() => {
    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      e.stopPropagation();
      nudgeMainScale(e.deltaY < 0 ? 0.05 : -0.05);
    };
    window.addEventListener("wheel", onWheel, { passive: false, capture: true });
    return () => {
      window.removeEventListener("wheel", onWheel, { capture: true });
    };
  }, []);
  const blurEnabledRef = useRef(true);
  useEffect(() => {
    blurEnabledRef.current = blurEnabled;
  }, [blurEnabled]);

  const [viewingTransSize, setViewingTransSize] = useState<number>(() => {
    try {
      const saved = Number(window.localStorage.getItem("lrcstudio_vm_trans_size"));
      if (Number.isFinite(saved) && saved >= 12 && saved <= 44) {
        return saved;
      }
    } catch {
      // ignore storage access errors
    }
    return overlay.translation_font_size ?? overlay.sub_font_size ?? 18;
  });

  const nudgeViewingTransSize = (delta: number) => {
    setViewingTransSize((prev) => {
      const next = Math.max(12, Math.min(44, prev + delta));
      try {
        window.localStorage.setItem("lrcstudio_vm_trans_size", String(next));
      } catch {
        // ignore
      }
      return next;
    });
  };

  const romaSize = overlay.romaji_font_size ?? 14;
  const mainFont = formatCssFontFamily(overlay.font_family);
  const rubyFont = formatCssFontFamily(overlay.ruby_font_family || overlay.font_family);
  const romaFont = formatCssFontFamily(overlay.romaji_font_family || overlay.font_family);
  const transFont = formatCssFontFamily(overlay.translation_font_family || overlay.font_family);

  // Precompute atomic per-character & <ruby> sweep units per lyric line
  const renderedLines = useMemo(() => {
    return lines.map((line) => {
      const segs = buildRenderSegments(line, overlay.show_ruby);
      const units: SweepUnit[] = [];
      for (const seg of segs) {
        if (seg.kind === "plain") {
          for (const ch of seg.chunks) {
            units.push(...splitPlainChunk(ch));
          }
        } else {
          units.push({
            kind: "ruby",
            text: seg.ruby.base,
            reading: seg.reading,
            startMs: seg.startMs,
            endMs: seg.endMs,
            isVerbatim: seg.isVerbatim,
          });
        }
      }
      return { line, units };
    });
  }, [lines, overlay.show_ruby]);

  // Reset springs cleanly whenever song or line count changes (first frame snaps to exact active position!)
  useEffect(() => {
    lineRefs.current = lineRefs.current.slice(0, renderedLines.length);
    springsRef.current = renderedLines.map((_, idx) => ({
      y: idx * 92 + 120,
      vy: 0,
      scale: idx === 0 ? 1.06 : 0.94,
      vScale: 0,
      opacity: idx === 0 ? 1 : 0.34,
      vOpacity: 0,
      blur: idx === 0 ? 0 : 1.5,
      vBlur: 0,
    }));
    initializedRef.current = false;
    activeIdxRef.current = -1;
    jumpDeltaRef.current = 1;
    switchAtRef.current = performance.now();
    peekIdxRef.current = null;
  }, [song?.folder_path, renderedLines.length]);

  // Native 120fps / display-refresh-rate spring & karaoke sweep loop (dt-independent)
  useEffect(() => {
    let rafId = 0;
    let lastNow = performance.now();
    let lastTimeTextSec = -1;

    const tick = (now: number) => {
      const rawDt = (now - lastNow) / 1000;
      lastNow = now;
      const dt = Math.min(Math.max(rawDt, 0.001), 0.032);

      const c = clockRef.current;
      let rawPos = c.basePosMs;
      if (c.isPlaying) {
        rawPos += now - c.basePerfMs;
        if (c.durationMs > 0 && rawPos > c.durationMs) {
          rawPos = c.durationMs;
        }
      }
      const posMs = Math.max(0, rawPos + c.effectiveOffsetMs);

      // Update progress bar & timers without React state churn
      const dur = c.durationMs;
      const pct = dur > 0 ? Math.min(100, (rawPos / dur) * 100) : 0;
      if (dProgFillRef.current) dProgFillRef.current.style.width = `${pct.toFixed(2)}%`;

      const secNow = Math.floor(rawPos / 1000);
      if (secNow !== lastTimeTextSec) {
        lastTimeTextSec = secNow;
        const curStr = formatTimeClock(rawPos);
        const remStr = dur > 0 ? `-${formatTimeClock(Math.max(0, dur - rawPos))}` : "--:--";
        if (dCurTimeRef.current) dCurTimeRef.current.textContent = curStr;
        if (dRemTimeRef.current) dRemTimeRef.current.textContent = remStr;
      }

      const vp = viewportRef.current;
      const count = lines.length;
      if (vp && count > 0) {
        const realActive = Math.max(0, findActiveLineIndex(lines, posMs));
        let focusIdx = realActive;
        if (peekIdxRef.current) {
          if (now < peekIdxRef.current.until) {
            focusIdx = peekIdxRef.current.idx;
          } else {
            peekIdxRef.current = null;
          }
        }

        if (focusIdx !== activeIdxRef.current) {
          jumpDeltaRef.current =
            activeIdxRef.current < 0 ? 999 : Math.abs(focusIdx - activeIdxRef.current);
          activeIdxRef.current = focusIdx;
          switchAtRef.current = now;
        }

        const vpH = vp.clientHeight || 540;
        const shellW = shellRef.current?.clientWidth || window.innerWidth;
        const shellH = shellRef.current?.clientHeight || window.innerHeight;
        const gap = Math.round(Math.max(18, Math.min(34, vpH * 0.036)));
        const heights: number[] = new Array(count);
        const cumY: number[] = new Array(count);
        let acc = 0;
        for (let i = 0; i < count; i++) {
          const el = lineRefs.current[i];
          const h = el ? el.offsetHeight : 76;
          heights[i] = h;
          cumY[i] = acc;
          acc += h + gap;
        }

        // Adaptive vertical anchor (landscape):
        // - Compact landscape (~1024x700) -> upper-middle (~36%)
        // - Large / maximized window (>=1280x820) -> centered (~48%)
        const wFactor = Math.max(0, Math.min(1, (shellW - 1040) / 260));
        const hFactor = Math.max(0, Math.min(1, (shellH - 700) / 140));
        const largeFactor = Math.min(wFactor, hFactor);
        const anchorRatio = 0.36 + (0.48 - 0.36) * largeFactor;
        const anchorY = vpH * anchorRatio - (heights[focusIdx] || 76) * 0.5;
        const baseShift = anchorY - (cumY[focusIdx] || 0);
        const elapsedSinceSwitch = now - switchAtRef.current;
        const useBlur = blurEnabledRef.current;
        const hovered = hoveredIdxRef.current;
        const isFirstFrame = !initializedRef.current;
        // Disable staggered wave on large seeks (>2 lines) so lines glide in formation without crossing
        const allowStagger = !isFirstFrame && jumpDeltaRef.current <= 2;

        // 1. Advance all springs
        for (let i = 0; i < count; i++) {
          const sp = springsRef.current[i];
          if (!sp) continue;

          const dist = Math.abs(i - focusIdx);
          const isFocus = i === focusIdx;
          const isHover = i === hovered;

          const targetY = cumY[i] + baseShift;
          const targetScale = isFocus ? 1.06 : isHover ? 0.99 : 0.93;
          const targetOpacity = isFocus
            ? 1.0
            : isHover
              ? 0.9
              : Math.max(0.2, 0.54 - dist * 0.085);
          const targetBlur =
            !useBlur || isFocus || isHover
              ? 0
              : Math.min(4.6, dist === 1 ? 1.6 : dist === 2 ? 3.0 : 4.4);

          if (isFirstFrame) {
            // Snap cleanly on initial frame so entering Viewing Mode mid-song NEVER causes a line pileup!
            sp.y = targetY;
            sp.vy = 0;
            sp.scale = targetScale;
            sp.vScale = 0;
            sp.opacity = targetOpacity;
            sp.vOpacity = 0;
            sp.blur = targetBlur;
            sp.vBlur = 0;
          } else {
            const staggerMs = allowStagger ? Math.min(dist, 5) * 24 : 0;
            if (elapsedSinceSwitch >= staggerMs) {
              [sp.y, sp.vy] = stepSpring(sp.y, sp.vy, targetY, 175, 25, dt);
            }
            [sp.scale, sp.vScale] = stepSpring(sp.scale, sp.vScale, targetScale, 210, 26, dt);
            [sp.opacity, sp.vOpacity] = stepSpring(sp.opacity, sp.vOpacity, targetOpacity, 185, 26, dt);
            [sp.blur, sp.vBlur] = stepSpring(sp.blur, sp.vBlur, targetBlur, 175, 26, dt);
          }
        }

        // 2. Enforce strict non-overlap floor so adjacent lyric lines can NEVER physically collide or overlap
        if (!isFirstFrame) {
          const minGap = gap * 0.78;
          for (let i = 1; i < count; i++) {
            const prevSp = springsRef.current[i - 1];
            const curSp = springsRef.current[i];
            if (!prevSp || !curSp) continue;
            const minAllowedY = prevSp.y + heights[i - 1] + minGap;
            if (curSp.y < minAllowedY) {
              curSp.y = minAllowedY;
              if (curSp.vy < prevSp.vy) curSp.vy = prevSp.vy;
            }
          }
        }
        initializedRef.current = true;

        // 3. Commit transforms & verbatim karaoke sweep to DOM
        for (let i = 0; i < count; i++) {
          const el = lineRefs.current[i];
          const sp = springsRef.current[i];
          if (!el || !sp) continue;

          const isRealActive = i === realActive;
          const isFocus = i === focusIdx;
          el.classList.toggle("is-active", isFocus);
          el.style.transform = `translate3d(0, ${sp.y.toFixed(2)}px, 0) scale(${sp.scale.toFixed(4)})`;
          el.style.opacity = sp.opacity.toFixed(3);
          el.style.filter = sp.blur > 0.08 ? `blur(${sp.blur.toFixed(2)}px)` : "none";

          const sweepEls = el.querySelectorAll<HTMLElement>("[data-sw-s]");
          if (sweepEls.length > 0) {
            for (let k = 0; k < sweepEls.length; k++) {
              const sw = sweepEls[k];
              const ws = Number(sw.dataset.swS);
              const we = Number(sw.dataset.swE);
              const isV = sw.dataset.swV === "1";
              let prog = 0;
              if (isRealActive) {
                prog = isV ? computeSweepProgress(ws, we, posMs) : 1;
              } else if (i < realActive) {
                prog = 1;
              }
              applySweepVars(sw, prog * 100);
            }
          }
        }
      }

      rafId = requestAnimationFrame(tick);
    };

    rafId = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(rafId);
  }, [lines, clockRef]);

  const titleText =
    song?.meta.title || (player?.connected && player.title ? player.title : t.waitingPlayback);
  const artistText =
    song?.meta.artist || (player?.connected && player.artist ? player.artist : t.openPlayerHint);

  const controlButtons = (
    <>
      <button
        type="button"
        className={`vm-glass-btn ${overlay.show_ruby ? "active" : ""}`}
        onClick={() => onPatchOverlay({ show_ruby: !overlay.show_ruby })}
      >
        {t.overlayRuby}
      </button>
      <button
        type="button"
        className={`vm-glass-btn ${overlay.show_romaji ? "active" : ""}`}
        onClick={() => onPatchOverlay({ show_romaji: !overlay.show_romaji })}
      >
        {t.overlayRomaji}
      </button>
      <button
        type="button"
        className={`vm-glass-btn ${overlay.show_translation ? "active" : ""}`}
        onClick={() => onPatchOverlay({ show_translation: !overlay.show_translation })}
      >
        {t.overlayTrans}
      </button>
      <div className="vm-size-pill" title={t.viewingMainSizeTitle}>
        <button type="button" className="vm-size-btn" onClick={() => nudgeMainScale(-0.1)}>
          {t.viewingMainLabel}-
        </button>
        <button
          type="button"
          className="vm-size-val vm-size-reset"
          title={t.uiZoomResetTooltip}
          onClick={() => {
            setMainScale(1.0);
            try {
              window.localStorage.setItem("lrcstudio_vm_main_scale", "1");
            } catch {
              // ignore
            }
          }}
        >
          {Math.round(mainScale * 100)}%
        </button>
        <button type="button" className="vm-size-btn" onClick={() => nudgeMainScale(0.1)}>
          {t.viewingMainLabel}+
        </button>
      </div>
      <div className="vm-size-pill" title={t.viewingTransSizeTitle}>
        <button type="button" className="vm-size-btn" onClick={() => nudgeViewingTransSize(-2)}>
          {t.overlayTrans}-
        </button>
        <button
          type="button"
          className="vm-size-val vm-size-reset"
          title={t.uiZoomResetTooltip}
          onClick={() => {
            setViewingTransSize(18);
            try {
              window.localStorage.setItem("lrcstudio_vm_trans_size", "18");
            } catch {
              // ignore
            }
          }}
        >
          {viewingTransSize}
        </button>
        <button type="button" className="vm-size-btn" onClick={() => nudgeViewingTransSize(2)}>
          {t.overlayTrans}+
        </button>
      </div>
      <button
        type="button"
        className={`vm-glass-btn ${blurEnabled ? "active" : ""}`}
        onClick={() => setBlurEnabled((v) => !v)}
      >
        {t.viewingBlurBtn}
      </button>
      <button
        type="button"
        className={`vm-glass-btn ${overlay.visible ? "active" : ""}`}
        title={t.overlayToggleTitle}
        onClick={onToggleOverlayVisible}
      >
        {overlay.visible ? <Eye size={13} /> : <EyeOff size={13} />}
      </button>
    </>
  );

  return (
    <div
      ref={shellRef}
      className={`vm-shell ${exiting ? "vm-exiting" : ""}`}
      style={{ "--vm-main-scale": mainScale } as React.CSSProperties}
    >
      {/* Dynamic Ambient Blurred Album Art Backdrop */}
      <div className="vm-backdrop" aria-hidden="true">
        {coverSrc && !coverFailed ? (
          <>
            <img
              src={coverSrc}
              alt=""
              referrerPolicy="no-referrer"
              className="vm-bg-img vm-bg-a"
              onError={onCoverError}
            />
            <img
              src={coverSrc}
              alt=""
              referrerPolicy="no-referrer"
              className="vm-bg-img vm-bg-b"
              onError={onCoverError}
            />
          </>
        ) : (
          <div className="vm-bg-fallback" />
        )}
        <div className="vm-bg-scrim" />
      </div>

      {/* Collapsible Top-Right Bar (Wide / Landscape Mode): [<] expands controls, [x] exits */}
      <div className={`vm-corner-bar ${controlsOpen ? "open" : ""}`}>
        <div className={`vm-corner-drawer ${controlsOpen ? "open" : ""}`}>
          {controlButtons}
        </div>
        <button
          type="button"
          className={`vm-icon-btn ${controlsOpen ? "active" : ""}`}
          title={controlsOpen ? t.hidePreviewBtn : t.navSettings}
          onClick={() => setControlsOpen((v) => !v)}
        >
          {controlsOpen ? <ChevronRight size={15} /> : <ChevronLeft size={15} />}
        </button>
        <button
          type="button"
          className="vm-icon-btn close"
          title={t.switchToEditBtn}
          onClick={onExitViewing}
        >
          <X size={15} />
        </button>
      </div>

      {/* Landscape Viewing Grid */}
      <div className="vm-grid">
        {/* Left Artwork & Progress Column */}
        <div className="vm-left-col">
          <div className={`vm-cover-lg ${player && !player.is_playing ? "paused" : ""}`}>
            {coverSrc && !coverFailed ? (
              <img
                src={coverSrc}
                alt=""
                referrerPolicy="no-referrer"
                onError={onCoverError}
              />
            ) : (
              <div className="vm-cover-placeholder">
                <Music2 size={56} opacity={0.45} />
              </div>
            )}
          </div>

          <div className="vm-desktop-meta">
            <div className="vm-title-lg" title={titleText}>
              {titleText}
            </div>
            <div className="vm-artist-lg" title={artistText}>
              {artistText}
            </div>
            <div className="vm-progress-wrap">
              <div className="vm-prog-track">
                <div ref={dProgFillRef} className="vm-prog-fill" />
              </div>
              <div className="vm-prog-times">
                <span ref={dCurTimeRef}>00:00</span>
                <span className="vm-play-pill">
                  {player?.connected
                    ? player.is_playing
                      ? t.statusPlaying
                      : t.statusPaused
                    : t.statusNoSmtc}
                </span>
                <span ref={dRemTimeRef}>--:--</span>
              </div>
            </div>
          </div>
        </div>

        {/* Apple Music 120fps Spring-Physics Lyric Stream */}
        <div ref={viewportRef} className="vm-lyric-viewport">
          {renderedLines.length === 0 ? (
            <div className="vm-empty">
              <Music2 size={42} opacity={0.45} />
              <div>{t.emptyLyricsTitle}</div>
            </div>
          ) : (
            renderedLines.map(({ line, units }, idx) => (
              <div
                key={`${line.index}-${line.start_ms}`}
                ref={(el) => {
                  lineRefs.current[idx] = el;
                }}
                className="vm-line"
                onMouseEnter={() => {
                  hoveredIdxRef.current = idx;
                }}
                onMouseLeave={() => {
                  if (hoveredIdxRef.current === idx) hoveredIdxRef.current = -1;
                }}
                onClick={() => {
                  peekIdxRef.current = { idx, until: performance.now() + 2600 };
                  switchAtRef.current = performance.now();
                }}
              >
                <div className="vm-main" style={{ fontFamily: mainFont }}>
                  {units.map((u, ui) => {
                    if (u.kind === "space") {
                      return (
                        <span key={ui} className="vm-space">
                          {" "}
                        </span>
                      );
                    }
                    if (u.kind === "ruby") {
                      return (
                        <span key={ui} className="vm-unit">
                          <ruby>
                            <span
                              className="vm-sweep"
                              data-sw-s={u.startMs}
                              data-sw-e={u.endMs}
                              data-sw-v={u.isVerbatim ? "1" : "0"}
                            >
                              {u.text}
                            </span>
                            <rt style={{ fontFamily: rubyFont }}>
                              <span
                                className="vm-rt-sweep"
                                data-sw-s={u.startMs}
                                data-sw-e={u.endMs}
                                data-sw-v={u.isVerbatim ? "1" : "0"}
                              >
                                {u.reading}
                              </span>
                            </rt>
                          </ruby>
                        </span>
                      );
                    }
                    return (
                      <span
                        key={ui}
                        className="vm-unit vm-sweep"
                        data-sw-s={u.startMs}
                        data-sw-e={u.endMs}
                        data-sw-v={u.isVerbatim ? "1" : "0"}
                      >
                        {u.text}
                      </span>
                    );
                  })}
                </div>

                {overlay.show_romaji && line.romaji && (
                  <div
                    className="vm-roma"
                    style={
                      {
                        "--vm-roma-base": `${romaSize}px`,
                        fontFamily: romaFont,
                      } as React.CSSProperties
                    }
                  >
                    {line.romaji}
                  </div>
                )}

                {overlay.show_translation && line.translation && (
                  <div
                    className="vm-trans"
                    style={
                      {
                        "--vm-trans-base": `${viewingTransSize}px`,
                        fontFamily: transFont,
                      } as React.CSSProperties
                    }
                  >
                    {line.translation}
                  </div>
                )}
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
