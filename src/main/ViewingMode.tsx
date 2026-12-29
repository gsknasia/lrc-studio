import { showCoverInfo } from "./hooks/coverSelection";
import { playbackPosition } from "../shared/player";
import React, { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Music2 } from "lucide-react";

import "./viewing.css";

import type { Messages } from "../shared/i18n";
import {
  buildRenderSegments,
  computeSweepProgress,
  findActiveLineIndex,
  formatCssFontFamily,
  formatTimeClock,
} from "../shared/lyricRender";
import type {
  AppSettings,
  LoadedSong,
  PlayerSnapshot,
} from "../shared/types";
import {
  applySweepVars,
  splitPlainChunk,
  stepSpring,
  type LineSpring,
  type LiveClockRef,
  type SweepUnit,
} from "./viewing/springEngine";
import {
  useAmbientBackdrop,
  type BackdropMotion,
} from "./viewing/useAmbientBackdrop";
import { matchesPlayingTrack } from "./utils/playerHelpers";
import { useSeek } from "./viewing/useSeek";
import { lyricPosition } from "./viewing/seek";
import { PlaybackControls } from "./viewing/PlaybackControls";
import { ViewingControls } from "./viewing/ViewingControls";

export type { LiveClockRef };

interface ViewingModeProps {
  song: LoadedSong | null;
  player: PlayerSnapshot | null;
  settings: AppSettings;
  coverSrc: string;
  coverNote?: string;
  coverFailed: boolean;
  onCoverError: () => void;
  clockRef: React.MutableRefObject<LiveClockRef>;
  wakeRef?: React.MutableRefObject<(() => void) | null>;
  t: Messages;
  exiting?: boolean;
  showToast: (message: string) => void;
  onExitViewing: () => void;
  onToggleOverlayVisible: () => void;
}

function readBoolPref(key: string, fallback: boolean): boolean {
  try {
    const saved = window.localStorage.getItem(key);
    if (saved === "1" || saved === "true") return true;
    if (saved === "0" || saved === "false") return false;
  } catch {
    // ignore storage access errors
  }
  return fallback;
}

function writeBoolPref(key: string, val: boolean) {
  try {
    window.localStorage.setItem(key, val ? "1" : "0");
  } catch {
    // ignore storage access errors
  }
}

const EMPTY_LINES: LoadedSong["lines"] = [];

export const ViewingMode: React.FC<ViewingModeProps> = ({
  song,
  player,
  settings,
  coverSrc,
  coverNote,
  coverFailed,
  onCoverError,
  clockRef,
  wakeRef,
  t,
  exiting = false,
  showToast,
  onExitViewing,
  onToggleOverlayVisible,
}) => {
  const overlay = settings.overlay;
  const [viewingShowLyrics, setViewingShowLyrics] = useState<boolean>(() =>
    readBoolPref("lrcstudio_vm_show_lyrics", true),
  );
  const activeSong =
    viewingShowLyrics && song && !song.meta.no_lyrics && song.lines.length
      ? song
      : null;
  const [outgoing, setOutgoing] = useState(activeSong);
  // Keep the last positioned rows mounted, frozen, only for the exit transition.
  useEffect(() => {
    if (activeSong) {
      setOutgoing(activeSong);
      return;
    }
    const timer = window.setTimeout(() => setOutgoing(null), 200);
    return () => window.clearTimeout(timer);
  }, [activeSong]);
  const displayed = activeSong ?? outgoing;
  const lines = displayed?.lines ?? EMPTY_LINES;
  const isNoLyrics =
    !activeSong && Boolean(!viewingShowLyrics || song?.meta.no_lyrics || player?.connected);
  const fading = !activeSong && !!outgoing;

  const shellRef = useRef<HTMLDivElement | null>(null);
  const viewportRef = useRef<HTMLDivElement | null>(null);
  const bgCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const lineRefs = useRef<(HTMLDivElement | null)[]>([]);
  const springsRef = useRef<LineSpring[]>([]);
  const initializedRef = useRef<boolean>(false);
  const activeIdxRef = useRef<number>(-2);
  const jumpDeltaRef = useRef<number>(1);
  const switchAtRef = useRef<number>(performance.now());
  const hoveredIdxRef = useRef<number>(-1);
  const peekIdxRef = useRef<{ idx: number; until: number } | null>(null);
  const localWakeRef = useRef<(() => void) | null>(null);

  // Cached layout measurements (updated by ResizeObserver / prop changes — ZERO forced layout in rAF!)
  const layoutRef = useRef<{
    vpH: number;
    shellW: number;
    shellH: number;
    gap: number;
    heights: number[];
    cumY: number[];
    dirty: boolean;
  }>({
    vpH: 540,
    shellW: 1280,
    shellH: 800,
    gap: 24,
    heights: [],
    cumY: [],
    dirty: true,
  });

  const sweepElsRef = useRef<
    Array<Array<{ el: HTMLElement; s: number; e: number; v: boolean }>>
  >([]);
  const sweepStatusRef = useRef<Int8Array>(new Int8Array(0));
  const visibleMaskRef = useRef<Uint8Array>(new Uint8Array(0));

  const fpsLimitRef = useRef<number>(settings.animation_fps_limit ?? 120);
  useEffect(() => {
    fpsLimitRef.current = settings.animation_fps_limit ?? 120;
  }, [settings.animation_fps_limit]);

  const [backdropMotion, setBackdropMotion] = useState<BackdropMotion>(() => {
    try {
      const saved = window.localStorage.getItem("lrcstudio_vm_bg_motion");
      if (saved === "calm" || saved === "lively" || saved === "reactive") {
        return saved;
      }
    } catch {
      // ignore storage access errors
    }
    return "lively";
  });
  const backdropMotionRef = useRef<BackdropMotion>(backdropMotion);
  useEffect(() => {
    backdropMotionRef.current = backdropMotion;
    localWakeRef.current?.();
  }, [backdropMotion]);
  const cycleBackdropMotion = () => {
    setBackdropMotion((prev) => {
      const next: BackdropMotion =
        prev === "lively" ? "reactive" : prev === "reactive" ? "calm" : "lively";
      try {
        window.localStorage.setItem("lrcstudio_vm_bg_motion", next);
      } catch {
        // ignore
      }
      return next;
    });
  };

  const { bgReady, renderBackdropFrame } = useAmbientBackdrop(
    bgCanvasRef,
    coverSrc,
    coverFailed,
    backdropMotion,
  );
  const renderBackdropRef = useRef(renderBackdropFrame);
  renderBackdropRef.current = renderBackdropFrame;
  const bgEnergyRef = useRef<number>(0.25);
  const lastEnergyLineRef = useRef<number>(-1);
  const [coverPair, setCoverPair] = useState<{ cur: string; prev: string }>({
    cur: coverSrc,
    prev: "",
  });
  if (coverSrc !== coverPair.cur) {
    setCoverPair({
      cur: coverSrc,
      prev: coverSrc && coverPair.cur ? coverPair.cur : "",
    });
  }
  useEffect(() => {
    if (!coverPair.prev) return;
    const timer = window.setTimeout(
      () => setCoverPair((p) => (p === coverPair ? { ...p, prev: "" } : p)),
      400,
    );
    return () => window.clearTimeout(timer);
  }, [coverPair]);

  // Direct DOM refs for progress bar & clock so animation loop causes ZERO React re-renders!
  const seek = useSeek(player, clockRef, localWakeRef, () => showToast(t.transportFailed));
  const { preview, slider } = seek;
  const canSeekLine = seek.enabled && activeSong && activeSong.meta.lyric_type !== "plain"
    && matchesPlayingTrack(player, activeSong.meta);
  const dProgFillRef = useRef<HTMLDivElement | null>(null);
  const dCurTimeRef = useRef<HTMLSpanElement | null>(null);
  const dRemTimeRef = useRef<HTMLSpanElement | null>(null);

  const [controlsOpen, setControlsOpen] = useState(false);

  // Viewing Mode's own visibility toggles — completely decoupled from Desktop Overlay settings
  const [viewingShowRuby, setViewingShowRuby] = useState<boolean>(() =>
    readBoolPref("lrcstudio_vm_show_ruby", overlay.show_ruby),
  );
  const [viewingShowRomaji, setViewingShowRomaji] = useState<boolean>(() =>
    readBoolPref("lrcstudio_vm_show_romaji", overlay.show_romaji),
  );
  const [viewingShowTranslation, setViewingShowTranslation] = useState<boolean>(
    () => readBoolPref("lrcstudio_vm_show_translation", overlay.show_translation),
  );
  const [blurEnabled, setBlurEnabled] = useState<boolean>(() =>
    readBoolPref("lrcstudio_vm_blur", true),
  );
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

  useEffect(() => {
    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      e.stopPropagation();
      nudgeMainScale(e.deltaY < 0 ? 0.05 : -0.05);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onExitViewing();
      }
    };
    window.addEventListener("wheel", onWheel, { passive: false, capture: true });
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("wheel", onWheel, { capture: true });
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [onExitViewing]);

  const blurEnabledRef = useRef(blurEnabled);
  useEffect(() => {
    blurEnabledRef.current = blurEnabled;
    localWakeRef.current?.();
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
      const segs = buildRenderSegments(line, viewingShowRuby);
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
  }, [lines, viewingShowRuby]);

  // Suppress the first paint until the active row, positions and sweeps agree.
  useLayoutEffect(() => {
    if (viewportRef.current) delete viewportRef.current.dataset.ready;
    hoveredIdxRef.current = -1;
    const n = renderedLines.length;
    lineRefs.current = lineRefs.current.slice(0, n);
    springsRef.current = renderedLines.map((_, idx) => ({
      y: idx * 92 + 120,
      vy: 0,
      scale: 0.93,
      vScale: 0,
      opacity: 0.34,
      vOpacity: 0,
      blur: 1.6,
      vBlur: 0,
    }));
    initializedRef.current = false;
    activeIdxRef.current = -2;
    jumpDeltaRef.current = 1;
    switchAtRef.current = performance.now();
    peekIdxRef.current = null;
    layoutRef.current.dirty = true;
    visibleMaskRef.current = new Uint8Array(n);
    sweepStatusRef.current = new Int8Array(n).fill(-2);
    localWakeRef.current?.();
  }, [displayed?.folder_path, renderedLines.length]);

  // Pre-cache sweep child elements ONCE per renderedLines mount
  useLayoutEffect(() => {
    const n = renderedLines.length;
    const all: Array<Array<{ el: HTMLElement; s: number; e: number; v: boolean }>> =
      new Array(n);
    for (let i = 0; i < n; i++) {
      const el = lineRefs.current[i];
      if (!el) {
        all[i] = [];
        continue;
      }
      const nodes = el.querySelectorAll<HTMLElement>("[data-sw-s]");
      const arr = new Array<{ el: HTMLElement; s: number; e: number; v: boolean }>(
        nodes.length,
      );
      for (let k = 0; k < nodes.length; k++) {
        const sw = nodes[k];
        arr[k] = {
          el: sw,
          s: Number(sw.dataset.swS),
          e: Number(sw.dataset.swE),
          v: sw.dataset.swV === "1",
        };
      }
      all[i] = arr;
    }
    sweepElsRef.current = all;
    sweepStatusRef.current = new Int8Array(n).fill(-2);
    layoutRef.current.dirty = true;
    localWakeRef.current?.();
  }, [renderedLines]);

  // Mark layout dirty whenever window size or typography/visibility toggles change
  useEffect(() => {
    layoutRef.current.dirty = true;
    localWakeRef.current?.();
    const ro = new ResizeObserver(() => {
      const shell = shellRef.current;
      if (!shell?.clientWidth || !shell.clientHeight) return;
      const layout = layoutRef.current;
      if (layout.shellW !== shell.clientWidth || layout.shellH !== shell.clientHeight) {
        initializedRef.current = false;
      }
      layout.dirty = true;
      localWakeRef.current?.();
    });
    if (shellRef.current) ro.observe(shellRef.current);
    if (viewportRef.current) ro.observe(viewportRef.current);
    return () => ro.disconnect();
  }, [
    renderedLines,
    mainScale,
    viewingTransSize,
    romaSize,
    viewingShowRomaji,
    viewingShowTranslation,
    viewingShowRuby,
  ]);

  // Event-driven, FPS-capped spring & karaoke sweep loop (stops rAF completely when paused & settled or hidden!)
  useLayoutEffect(() => {
    let rafId = 0;
    let lastDrawNow = 0;
    let lastTimeTextSec = -1;
    let lastBackdrop = -Infinity;
    let lastProgress = -1;
    const updateSweep = (index: number, status: number, position: number) => {
      const items = sweepElsRef.current[index];
      if (!items?.length) return;
      if (status !== 0 && sweepStatusRef.current[index] === status) return;
      sweepStatusRef.current[index] = status;
      for (const sw of items) {
        const progress = status === 0 && sw.v
          ? computeSweepProgress(sw.s, sw.e, position)
          : status < 0 ? 0 : 1;
        applySweepVars(sw.el, progress * 100);
      }
    };
    let lastRealActive = -2;
    let lastHover = -2;
    let lastBlurFlag = blurEnabledRef.current;
    let idleSettled = false;

    const stopLoop = () => {
      if (rafId) {
        cancelAnimationFrame(rafId);
        rafId = 0;
      }
    };

    const measureLayout = (vp: HTMLDivElement, count: number) => {
      const lay = layoutRef.current;
      const vpH = vp.clientHeight || 540;
      const shellW = shellRef.current?.clientWidth || window.innerWidth;
      const shellH = shellRef.current?.clientHeight || window.innerHeight;
      const gap = Math.round(Math.max(18, Math.min(34, vpH * 0.036)));
      const heights = new Array<number>(count);
      const cumY = new Array<number>(count);
      let acc = 0;
      for (let i = 0; i < count; i++) {
        const el = lineRefs.current[i];
        const h = el ? el.offsetHeight : 76;
        heights[i] = h;
        cumY[i] = acc;
        acc += h + gap;
      }
      lay.vpH = vpH;
      lay.shellW = shellW;
      lay.shellH = shellH;
      lay.gap = gap;
      lay.heights = heights;
      lay.cumY = cumY;
      lay.dirty = false;
    };

    const tick = (now: number) => {
      rafId = 0;
      if (document.hidden) {
        return;
      }
      if (layoutRef.current.dirty && !shellRef.current?.clientHeight) return;
      const limit = fpsLimitRef.current;
      if (limit > 0 && lastDrawNow > 0) {
        const minInterval = 1000 / limit;
        if (now - lastDrawNow < minInterval - 0.5) {
          rafId = requestAnimationFrame(tick);
          return;
        }
      }
      const rawDt = lastDrawNow > 0 ? (now - lastDrawNow) / 1000 : 1 / 60;
      lastDrawNow = now;
      const dt = Math.min(Math.max(rawDt, 0.001), 0.05);

      const c = clockRef.current;
      const rawPos = playbackPosition(c, now);
      const posMs = Math.max(0, rawPos + c.effectiveOffsetMs);

      // Update ambient liquid mesh backdrop & progress bar even in no-lyrics / empty mode
      if (c.isPlaying && bgCanvasRef.current && now - lastBackdrop >= 1000 / 30 - 0.5) {
        lastBackdrop = now;
        const motion = backdropMotionRef.current;
        if (motion === "calm") {
          const phase = (now * 0.00022) % (Math.PI * 2);
          const dx = Math.sin(phase) * 3.5;
          const dy = Math.cos(phase * 0.8) * 3.0;
          const sc = 1.14 + Math.sin(phase * 0.5) * 0.04;
          bgCanvasRef.current.style.transform = `translate3d(${dx.toFixed(2)}%, ${dy.toFixed(2)}%, 0) scale(${sc.toFixed(4)})`;
        } else {
          let energy = bgEnergyRef.current;
          if (motion === "reactive") {
            // Musical pulse: harmonic beat swell + live lyric phrase/cadence surges
            const tSec = posMs / 1000;
            const beatWave =
              0.35 +
              0.28 * Math.sin(tSec * 2.15) +
              0.18 * Math.sin(tSec * 4.3 + 0.9);
            const activeLineNow =
              lines.length > 0 ? findActiveLineIndex(lines, posMs) : -1;
            if (activeLineNow >= 0 && activeLineNow !== lastEnergyLineRef.current) {
              lastEnergyLineRef.current = activeLineNow;
              const wordBoost = Math.min(0.45, (lines[activeLineNow]?.words.length ?? 0) * 0.03);
              energy = Math.min(1.0, Math.max(energy, 0.72 + wordBoost));
            }
            energy = energy * 0.9 + Math.max(0.15, beatWave) * 0.1;
            bgEnergyRef.current = energy;
          } else {
            energy = 0.35;
          }
          renderBackdropRef.current(now, motion, energy);
          const breath =
            motion === "reactive"
              ? 1.08 + energy * 0.07
              : 1.08 + Math.sin(now * 0.00045) * 0.03;
          bgCanvasRef.current.style.transform = `translate3d(0, 0, 0) scale(${breath.toFixed(4)})`;
        }
      }

      const dur = c.durationMs;
      const progressPos = preview.current ?? rawPos;
      const pct = dur > 0 ? Math.min(100, (progressPos / dur) * 100) : 0;
      const progress = Math.round(pct * 100);
      if (dProgFillRef.current && lastProgress !== progress) {
        lastProgress = progress;
        dProgFillRef.current.style.width = progress / 100 + "%";
      }

      const secNow = Math.floor(progressPos / 1000);
      if (secNow !== lastTimeTextSec) {
        lastTimeTextSec = secNow;
        const curStr = formatTimeClock(progressPos);
        slider.current?.setAttribute("aria-valuenow", String(Math.round(Math.min(dur, progressPos))));
        slider.current?.setAttribute("aria-valuetext", curStr);
        const remStr = dur > 0 ? `-${formatTimeClock(Math.max(0, dur - progressPos))}` : "--:--";
        if (dCurTimeRef.current) dCurTimeRef.current.textContent = curStr;
        if (dRemTimeRef.current) dRemTimeRef.current.textContent = remStr;
      }

      const vp = viewportRef.current;
      const count = lines.length;
      if (vp && count > 0 && !fading) {
        const realActive = findActiveLineIndex(lines, posMs);
        let focusIdx = realActive;
        let hasActivePeek = false;
        if (peekIdxRef.current) {
          if (now < peekIdxRef.current.until) {
            focusIdx = peekIdxRef.current.idx;
            hasActivePeek = true;
          } else {
            peekIdxRef.current = null;
          }
        }

        const useBlur = blurEnabledRef.current;
        const hovered = hoveredIdxRef.current;
        const lay = layoutRef.current;
        const layoutWasDirty = lay.dirty || lay.heights.length !== count;

        const stateChanged =
          !initializedRef.current ||
          layoutWasDirty ||
          focusIdx !== activeIdxRef.current ||
          realActive !== lastRealActive ||
          hovered !== lastHover ||
          useBlur !== lastBlurFlag;

        // Settled rows need no spring integration or style writes. Still refresh
        // the active sweep on a paused seek within the same line.
        if (idleSettled && !stateChanged && !hasActivePeek) {
          if (realActive >= 0) updateSweep(realActive, 0, posMs);
          if (c.isPlaying) rafId = requestAnimationFrame(tick);
          return;
        }

        if (layoutWasDirty) {
          measureLayout(vp, count);
        }

        if (focusIdx !== activeIdxRef.current) {
          jumpDeltaRef.current =
            activeIdxRef.current < -1 ? 999 : Math.abs(focusIdx - activeIdxRef.current);
          activeIdxRef.current = focusIdx;
          switchAtRef.current = now;
        }
        lastRealActive = realActive;
        lastHover = hovered;
        lastBlurFlag = useBlur;

        const { vpH, shellW, shellH, gap, heights, cumY } = lay;

        const wFactor = Math.max(0, Math.min(1, (shellW - 1040) / 260));
        const hFactor = Math.max(0, Math.min(1, (shellH - 700) / 140));
        const largeFactor = Math.min(wFactor, hFactor);
        const anchorRatio = 0.36 + (0.48 - 0.36) * largeFactor;
        const focusH = focusIdx >= 0 ? heights[focusIdx] || 76 : heights[0] || 76;
        const anchorY = vpH * anchorRatio - focusH * 0.5;
        const baseShift =
          focusIdx >= 0 ? anchorY - (cumY[focusIdx] || 0) : anchorY + focusH + gap;
        const elapsedSinceSwitch = now - switchAtRef.current;
        const isFirstFrame = !initializedRef.current;
        const allowStagger = !isFirstFrame && jumpDeltaRef.current <= 2;

        const visStart = Math.max(0, focusIdx - 5);
        const visEnd = Math.min(count - 1, focusIdx + 6);
        let allVisibleSettled = true;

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

          if (isFirstFrame || i < visStart - 1 || i > visEnd + 1) {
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
            } else {
              allVisibleSettled = false;
            }
            [sp.scale, sp.vScale] = stepSpring(sp.scale, sp.vScale, targetScale, 210, 26, dt);
            [sp.opacity, sp.vOpacity] = stepSpring(
              sp.opacity,
              sp.vOpacity,
              targetOpacity,
              185,
              26,
              dt,
            );
            [sp.blur, sp.vBlur] = stepSpring(sp.blur, sp.vBlur, targetBlur, 175, 26, dt);

            if (
              Math.abs(sp.y - targetY) > 0.15 ||
              Math.abs(sp.vy) > 0.25 ||
              Math.abs(sp.scale - targetScale) > 0.001 ||
              Math.abs(sp.opacity - targetOpacity) > 0.003 ||
              Math.abs(sp.blur - targetBlur) > 0.04
            ) {
              allVisibleSettled = false;
            }
          }
        }

        if (!isFirstFrame) {
          const minGap = gap * 0.78;
          const startClamp = Math.max(1, visStart);
          const endClamp = Math.min(count - 1, visEnd + 1);
          for (let i = startClamp; i <= endClamp; i++) {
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
        idleSettled = allVisibleSettled;

        const visMask = visibleMaskRef.current;

        for (let i = 0; i < count; i++) {
          const el = lineRefs.current[i];
          const sp = springsRef.current[i];
          if (!el || !sp) continue;

          const inWindow = i >= visStart && i <= visEnd;
          if (!inWindow) {
            if (visMask[i] !== 0 || isFirstFrame || layoutWasDirty) {
              visMask[i] = 0;
              el.classList.remove("is-visible", "is-active");
              el.style.visibility = "hidden";
              el.style.transform = "none";
              el.style.filter = "none";
            }
            continue;
          }

          if (visMask[i] !== 1 || layoutWasDirty) {
            visMask[i] = 1;
            el.style.visibility = "visible";
            el.classList.add("is-visible");
          }

          const isRealActive = realActive >= 0 && i === realActive;
          const isFocus = focusIdx >= 0 && i === focusIdx;
          el.classList.toggle("is-active", isFocus);
          el.style.transform = `translate3d(0, ${sp.y.toFixed(2)}px, 0) scale(${sp.scale.toFixed(4)})`;
          el.style.opacity = sp.opacity.toFixed(3);
          el.style.filter = sp.blur > 0.08 ? `blur(${sp.blur.toFixed(2)}px)` : "none";

          updateSweep(i, isRealActive ? 0 : i < realActive ? 1 : -1, posMs);
        }

        if (isFirstFrame) vp.dataset.ready = "true";
        if (c.isPlaying || hasActivePeek || !idleSettled) {
          rafId = requestAnimationFrame(tick);
        }
      } else if (c.isPlaying) {
        rafId = requestAnimationFrame(tick);
      }
    };

    const ensureLoop = () => {
      if (document.hidden) {
        stopLoop();
        return;
      }
      if (!rafId) {
        lastDrawNow = 0;
        rafId = requestAnimationFrame(tick);
      }
    };

    localWakeRef.current = ensureLoop;
    if (wakeRef) wakeRef.current = ensureLoop;

    const onVisibilityChange = () => {
      if (document.hidden) {
        stopLoop();
      } else {
        layoutRef.current.dirty = true;
        initializedRef.current = false;
        ensureLoop();
      }
    };
    document.addEventListener("visibilitychange", onVisibilityChange);
    ensureLoop();

    return () => {
      stopLoop();
      localWakeRef.current = null;
      if (wakeRef && wakeRef.current === ensureLoop) {
        wakeRef.current = null;
      }
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [lines, fading, clockRef, wakeRef, preview, slider, player?.duration_ms]);

  const titleText =
    song?.meta.title || (player?.connected && player.title ? player.title : t.waitingPlayback);
  const artistText =
    song?.meta.artist || (player?.connected && player.artist ? player.artist : t.openPlayerHint);

  return (
    <div
      ref={shellRef}
      className={`vm-shell ${exiting ? "vm-exiting" : ""}`}
      style={{ "--vm-main-scale": mainScale } as React.CSSProperties}
    >
      {/* Dynamic Ambient Blurred Album Art Backdrop (Pre-baked 256x256 Canvas) */}
      <div className="vm-backdrop" aria-hidden="true">
        <div className="vm-bg-fallback" />
        <canvas
          ref={bgCanvasRef}
          width={256}
          height={256}
          className="vm-bg-canvas"
          style={{ opacity: bgReady ? 1 : 0 }}
        />
        <div className="vm-bg-scrim" />
      </div>

      <ViewingControls
        controlsOpen={controlsOpen}
        onToggleControlsOpen={() => setControlsOpen((v) => !v)}
        viewingShowLyrics={viewingShowLyrics}
        onToggleLyrics={() =>
          setViewingShowLyrics((v) => {
            const next = !v;
            writeBoolPref("lrcstudio_vm_show_lyrics", next);
            return next;
          })
        }
        viewingShowRuby={viewingShowRuby}
        onToggleRuby={() =>
          setViewingShowRuby((v) => {
            const next = !v;
            writeBoolPref("lrcstudio_vm_show_ruby", next);
            return next;
          })
        }
        viewingShowRomaji={viewingShowRomaji}
        onToggleRomaji={() =>
          setViewingShowRomaji((v) => {
            const next = !v;
            writeBoolPref("lrcstudio_vm_show_romaji", next);
            return next;
          })
        }
        viewingShowTranslation={viewingShowTranslation}
        onToggleTranslation={() =>
          setViewingShowTranslation((v) => {
            const next = !v;
            writeBoolPref("lrcstudio_vm_show_translation", next);
            return next;
          })
        }
        mainScale={mainScale}
        onNudgeMainScale={nudgeMainScale}
        onResetMainScale={() => {
          setMainScale(1.0);
          try {
            window.localStorage.setItem("lrcstudio_vm_main_scale", "1");
          } catch {
            // ignore
          }
        }}
        viewingTransSize={viewingTransSize}
        onNudgeViewingTransSize={nudgeViewingTransSize}
        onResetViewingTransSize={() => {
          setViewingTransSize(18);
          try {
            window.localStorage.setItem("lrcstudio_vm_trans_size", "18");
          } catch {
            // ignore
          }
        }}
        blurEnabled={blurEnabled}
        onToggleBlur={() =>
          setBlurEnabled((v) => {
            const next = !v;
            writeBoolPref("lrcstudio_vm_blur", next);
            return next;
          })
        }
        backdropMotion={backdropMotion}
        onCycleBackdropMotion={cycleBackdropMotion}
        overlayVisible={overlay.visible}
        onToggleOverlayVisible={onToggleOverlayVisible}
        onExitViewing={onExitViewing}
        t={t}
      />

      {/* Landscape Viewing Grid (centers cover + metadata horizontally when marked as no-lyrics) */}
      <div className={`vm-grid${isNoLyrics ? " vm-no-lyrics" : ""}`}>
        <div className="vm-left-col">
          <div className={`vm-cover-lg ${player && !player.is_playing ? "paused" : ""}`}>
            {coverPair.cur && !coverFailed ? (
              <>
                {coverPair.prev && (
                  <img
                    src={coverPair.prev}
                    alt=""
                    aria-hidden="true"
                    className="vm-cover-img vm-cover-prev"
                    referrerPolicy="no-referrer"
                  />
                )}
                <img
                  key={coverPair.cur}
                  src={coverPair.cur}
                  alt={t.albumCover}
                  className={`vm-cover-img${coverPair.prev ? " vm-cover-enter" : ""}`}
                  referrerPolicy="no-referrer"
                  onLoad={event => showCoverInfo(event, coverNote)}
                  onMouseEnter={event => showCoverInfo(event, coverNote)}
                  onError={onCoverError}
                />
              </>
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
              <div
                ref={slider}
                className="vm-seek"
                role={seek.enabled ? "slider" : "progressbar"}
                tabIndex={seek.enabled ? 0 : undefined}
                aria-label={t.transportSeek}
                aria-valuemin={0}
                aria-valuemax={player?.duration_ms || 0}
                {...seek.handlers}
              >
                <div className="vm-prog-track">
                  <div ref={dProgFillRef} className="vm-prog-fill" />
                </div>
              </div>
              <div className="vm-prog-times">
                <span ref={dCurTimeRef}>00:00</span>
                {!player?.connected && <span className="vm-play-pill">{t.statusNoSmtc}</span>}
                <span ref={dRemTimeRef}>--:--</span>
              </div>
            </div>
            <PlaybackControls player={player} t={t} showToast={showToast} />
          </div>
        </div>

        {/* Apple Music 120fps Spring-Physics Lyric Stream (hidden when marked as no-lyrics) */}
        <div
          ref={viewportRef}
          className="vm-lyric-viewport"
          aria-hidden={isNoLyrics || fading}
          data-empty={!lines.length || undefined}
        >
          {renderedLines.length === 0 ? (
            !isNoLyrics && <div className="vm-empty">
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
                  localWakeRef.current?.();
                }}
                onMouseLeave={() => {
                  if (hoveredIdxRef.current === idx) {
                    hoveredIdxRef.current = -1;
                    localWakeRef.current?.();
                  }
                }}
                onClick={() => {
                  if (canSeekLine && player) {
                    peekIdxRef.current = null;
                    void seek.commit(lyricPosition(
                      line.start_ms, clockRef.current.effectiveOffsetMs, player.duration_ms,
                    ));
                    return;
                  }
                  peekIdxRef.current = { idx, until: performance.now() + 2600 };
                  switchAtRef.current = performance.now();
                  localWakeRef.current?.();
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

                {viewingShowRomaji && line.romaji && (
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

                {viewingShowTranslation && line.translation && (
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
