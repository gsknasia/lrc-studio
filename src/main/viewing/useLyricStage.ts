import { useEffect, useLayoutEffect, useRef, type MutableRefObject, type RefObject } from "react";

import {
  computeSweepProgress,
  findActiveLineIndex,
  formatTimeClock,
} from "../../shared/lyricRender";
import { playbackPosition } from "../../shared/player";
import type { LyricLine } from "../../shared/types";
import {
  applySweepVars,
  stepSpring,
  type LineSpring,
  type LiveClockRef,
  type SweepUnit,
} from "./springEngine";
import type { BackdropMotion } from "./useAmbientBackdrop";

export interface RenderedLyricLine {
  line: LyricLine;
  units: SweepUnit[];
}

interface UseLyricStageOptions {
  shellRef: RefObject<HTMLDivElement | null>;
  viewportRef: RefObject<HTMLDivElement | null>;
  bgCanvasRef: RefObject<HTMLCanvasElement | null>;
  dProgFillRef: RefObject<HTMLDivElement | null>;
  dCurTimeRef: RefObject<HTMLSpanElement | null>;
  dRemTimeRef: RefObject<HTMLSpanElement | null>;
  localWakeRef: MutableRefObject<(() => void) | null>;
  wakeRef?: MutableRefObject<(() => void) | null>;
  clockRef: MutableRefObject<LiveClockRef>;
  previewRef: MutableRefObject<number | null>;
  sliderRef: RefObject<HTMLDivElement | null>;
  renderBackdropFrame: (now: number, motion: BackdropMotion, energy: number) => void;
  backdropMotion: BackdropMotion;
  fpsLimit: number;
  blurEnabled: boolean;
  lines: LyricLine[];
  renderedLines: RenderedLyricLine[];
  displayedFolderPath?: string;
  fading: boolean;
  durationMs?: number;
  connected: boolean;
  layoutDeps: ReadonlyArray<unknown>;
}

export function useLyricStage({
  shellRef,
  viewportRef,
  bgCanvasRef,
  dProgFillRef,
  dCurTimeRef,
  dRemTimeRef,
  localWakeRef,
  wakeRef,
  clockRef,
  previewRef,
  sliderRef,
  renderBackdropFrame,
  backdropMotion,
  fpsLimit,
  blurEnabled,
  lines,
  renderedLines,
  displayedFolderPath,
  fading,
  durationMs,
  connected,
  layoutDeps,
}: UseLyricStageOptions) {
  const lineRefs = useRef<(HTMLDivElement | null)[]>([]);
  const springsRef = useRef<LineSpring[]>([]);
  const initializedRef = useRef<boolean>(false);
  const activeIdxRef = useRef<number>(-2);
  const jumpDeltaRef = useRef<number>(1);
  const switchAtRef = useRef<number>(performance.now());
  const hoveredIdxRef = useRef<number>(-1);
  const peekIdxRef = useRef<{ idx: number; until: number } | null>(null);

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

  const fpsLimitRef = useRef<number>(fpsLimit);
  useEffect(() => {
    fpsLimitRef.current = fpsLimit;
  }, [fpsLimit]);

  const backdropMotionRef = useRef<BackdropMotion>(backdropMotion);
  useEffect(() => {
    backdropMotionRef.current = backdropMotion;
    localWakeRef.current?.();
  }, [backdropMotion, localWakeRef]);

  const renderBackdropRef = useRef(renderBackdropFrame);
  renderBackdropRef.current = renderBackdropFrame;
  const bgEnergyRef = useRef<number>(0.25);
  const lastEnergyLineRef = useRef<number>(-1);

  const blurEnabledRef = useRef(blurEnabled);
  useEffect(() => {
    blurEnabledRef.current = blurEnabled;
    localWakeRef.current?.();
  }, [blurEnabled, localWakeRef]);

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
  }, [displayedFolderPath, renderedLines.length, viewportRef, localWakeRef]);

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
  }, [renderedLines, localWakeRef]);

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
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [renderedLines, shellRef, viewportRef, localWakeRef, ...layoutDeps]);

  // Event-driven, FPS-capped spring & karaoke sweep loop (stops rAF completely when paused & settled or hidden!)
  useLayoutEffect(() => {
    let rafId = 0;
    let lastDrawNow = 0;
    let lastTimeTextSec = -1;
    let lastBackdrop = -Infinity;
    const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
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
      const rawPos = connected ? playbackPosition(c, now) : 0;
      const posMs = connected ? rawPos + c.effectiveOffsetMs : 0;
      const playing = connected && c.isPlaying;

      // Update ambient liquid mesh backdrop & progress bar even in no-lyrics / empty mode
      if (!reducedMotion.matches && playing && bgCanvasRef.current && now - lastBackdrop >= 1000 / 30 - 0.5) {
        lastBackdrop = now;
        const motion = backdropMotionRef.current;
        if (motion === "calm") {
          const phase = (now * 0.00022) % (Math.PI * 20);
          const dx = Math.sin(phase) * 3.5;
          const dy = Math.cos(phase * 0.8) * 3.0;
          const sc = 1.14 + Math.sin(phase * 0.5) * 0.04;
          bgCanvasRef.current.style.transform = `translate3d(${dx.toFixed(2)}%, ${dy.toFixed(2)}%, 0) scale(${sc.toFixed(4)})`;
        } else {
          let energy = bgEnergyRef.current;
          if (motion === "reactive") {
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

      const dur = connected ? c.durationMs : 0;
      const progressPos = connected ? previewRef.current ?? rawPos : 0;
      const pct = dur > 0 ? Math.min(100, (progressPos / dur) * 100) : 0;
      const progress = Math.round(pct * 100);
      if (dProgFillRef.current && lastProgress !== progress) {
        lastProgress = progress;
        dProgFillRef.current.style.width = progress / 100 + "%";
      }

      const secNow = Math.floor(progressPos / 1000);
      if (secNow !== lastTimeTextSec) {
        lastTimeTextSec = secNow;
        const curStr = connected ? formatTimeClock(progressPos) : "--:--";
        sliderRef.current?.setAttribute("aria-valuenow", String(Math.round(Math.min(dur, progressPos))));
        sliderRef.current?.setAttribute("aria-valuetext", curStr);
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
          if (playing) rafId = requestAnimationFrame(tick);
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

          if (reducedMotion.matches || isFirstFrame || i < visStart - 1 || i > visEnd + 1) {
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
        if (playing || hasActivePeek || !idleSettled) {
          rafId = requestAnimationFrame(tick);
        }
      } else if (playing) {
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
  }, [
    lines,
    fading,
    clockRef,
    wakeRef,
    previewRef,
    sliderRef,
    durationMs,
    connected,
    shellRef,
    viewportRef,
    bgCanvasRef,
    dProgFillRef,
    dCurTimeRef,
    dRemTimeRef,
    localWakeRef,
  ]);

  return {
    lineRefs,
    onLineMouseEnter: (idx: number) => {
      hoveredIdxRef.current = idx;
      localWakeRef.current?.();
    },
    onLineMouseLeave: (idx: number) => {
      if (hoveredIdxRef.current === idx) {
        hoveredIdxRef.current = -1;
        localWakeRef.current?.();
      }
    },
    onLinePeek: (idx: number) => {
      peekIdxRef.current = { idx, until: performance.now() + 2600 };
      switchAtRef.current = performance.now();
      localWakeRef.current?.();
    },
    clearPeek: () => {
      peekIdxRef.current = null;
    },
  };
}
