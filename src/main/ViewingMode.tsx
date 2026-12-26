import React, { useEffect, useMemo, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  ChevronLeft,
  ChevronRight,
  Eye,
  EyeOff,
  Minimize2,
  Minus,
  Music2,
  Square,
  X,
} from "lucide-react";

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
  onToggleOverlayVisible,
}) => {
  const overlay = settings.overlay;
  const lines = song?.lines ?? [];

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

  // Pre-cached sweep elements per line + line sweep status (-2 unset, -1 future, 0 active, 1 passed)
  const sweepElsRef = useRef<
    Array<Array<{ el: HTMLElement; s: number; e: number; v: boolean }>>
  >([]);
  const sweepStatusRef = useRef<Int8Array>(new Int8Array(0));
  const visibleMaskRef = useRef<Uint8Array>(new Uint8Array(0));

  const fpsLimitRef = useRef<number>(settings.animation_fps_limit ?? 120);
  useEffect(() => {
    fpsLimitRef.current = settings.animation_fps_limit ?? 120;
  }, [settings.animation_fps_limit]);

  const [bgReady, setBgReady] = useState(false);

  // Release offscreen canvas GPU backing store immediately when leaving Viewing Mode
  useEffect(() => {
    return () => {
      const canvas = bgCanvasRef.current;
      if (canvas) {
        canvas.width = 0;
        canvas.height = 0;
      }
    };
  }, []);

  // Pre-bake blurred album cover ONCE onto a tiny 128x128 canvas (64KB texture vs ~60MB live GPU blur!)
  useEffect(() => {
    const canvas = bgCanvasRef.current;
    if (!coverSrc || coverFailed || !canvas) {
      setBgReady(false);
      return;
    }

    let cancelled = false;
    const img = new Image();
    if (!coverSrc.startsWith("data:")) {
      img.crossOrigin = "anonymous";
    }
    img.referrerPolicy = "no-referrer";
    img.onload = () => {
      if (cancelled) return;
      const ctx = canvas.getContext("2d", { alpha: false });
      if (!ctx) {
        setBgReady(false);
        return;
      }
      const w = canvas.width;
      const h = canvas.height;
      ctx.save();
      ctx.fillStyle = "#0b101d";
      ctx.fillRect(0, 0, w, h);
      // Draw overscanned & blurred once on CPU/GPU offscreen buffer; scaling 128x128 up gives ultra-smooth bokeh!
      ctx.filter = "blur(11px) saturate(1.48) brightness(0.56)";
      ctx.drawImage(img, -14, -14, w + 28, h + 28);
      ctx.restore();
      setBgReady(true);
    };
    img.onerror = () => {
      if (!cancelled) setBgReady(false);
    };
    img.src = coverSrc;

    return () => {
      cancelled = true;
      img.onload = null;
      img.onerror = null;
      img.src = "";
    };
  }, [coverSrc, coverFailed]);

  // Direct DOM refs for progress bar & clock so animation loop causes ZERO React re-renders!
  const dProgFillRef = useRef<HTMLDivElement | null>(null);
  const dCurTimeRef = useRef<HTMLSpanElement | null>(null);
  const dRemTimeRef = useRef<HTMLSpanElement | null>(null);

  const [controlsOpen, setControlsOpen] = useState(false);

  // Viewing Mode's own visibility toggles — completely decoupled from Desktop Overlay settings
  const readBoolPref = (key: string, fallback: boolean): boolean => {
    try {
      const saved = window.localStorage.getItem(key);
      if (saved === "1" || saved === "true") return true;
      if (saved === "0" || saved === "false") return false;
    } catch {
      // ignore storage access errors
    }
    return fallback;
  };
  const writeBoolPref = (key: string, val: boolean) => {
    try {
      window.localStorage.setItem(key, val ? "1" : "0");
    } catch {
      // ignore storage access errors
    }
  };

  const [viewingShowRuby, setViewingShowRuby] = useState<boolean>(() =>
    readBoolPref("lrcstudio_vm_show_ruby", overlay.show_ruby),
  );
  const [viewingShowRomaji, setViewingShowRomaji] = useState<boolean>(() =>
    readBoolPref("lrcstudio_vm_show_romaji", overlay.show_romaji),
  );
  const [viewingShowTranslation, setViewingShowTranslation] = useState<boolean>(() =>
    readBoolPref("lrcstudio_vm_show_translation", overlay.show_translation),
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

  // Support Ctrl + Wheel inside Viewing Mode to smoothly scale main lyrics, and Esc to exit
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

  // Reset springs cleanly whenever song or line count changes (first frame snaps to exact active position!)
  useEffect(() => {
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
  }, [song?.folder_path, renderedLines.length]);

  // Pre-cache sweep child elements ONCE per renderedLines mount (eliminates per-frame querySelectorAll!)
  useEffect(() => {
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
  }, [renderedLines]);

  // Mark layout dirty whenever window size or typography/visibility toggles change (ResizeObserver!)
  useEffect(() => {
    layoutRef.current.dirty = true;
    const ro = new ResizeObserver(() => {
      layoutRef.current.dirty = true;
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

  // Frame-rate-capped spring & karaoke sweep loop (dt-independent, zero forced layout, viewport-culled)
  useEffect(() => {
    let rafId = 0;
    let lastDrawNow = 0;
    let lastTimeTextSec = -1;
    let lastRealActive = -2;
    let lastHover = -2;
    let lastBlurFlag = blurEnabledRef.current;
    let idleSettled = false;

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
      if (document.hidden) {
        rafId = requestAnimationFrame(tick);
        return;
      }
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
      let rawPos = c.basePosMs;
      if (c.isPlaying) {
        rawPos += now - c.basePerfMs;
        if (c.durationMs > 0 && rawPos > c.durationMs) {
          rawPos = c.durationMs;
        }
      }
      const posMs = Math.max(0, rawPos + c.effectiveOffsetMs);

      const vp = viewportRef.current;
      const count = lines.length;
      if (vp && count > 0) {
        const realActive = findActiveLineIndex(lines, posMs);
        let focusIdx = realActive;
        if (peekIdxRef.current) {
          if (now < peekIdxRef.current.until) {
            focusIdx = peekIdxRef.current.idx;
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

        // If paused and all visible springs have settled with no interaction, skip ALL DOM/GPU work!
        if (!c.isPlaying && idleSettled && !stateChanged) {
          rafId = requestAnimationFrame(tick);
          return;
        }

        // Gentle FPS-capped ambient backdrop drift (only runs while playing, 0fps when paused!)
        if (c.isPlaying && bgCanvasRef.current) {
          const phase = (now * 0.00022) % (Math.PI * 2);
          const dx = Math.sin(phase) * 4.5;
          const dy = Math.cos(phase * 0.8) * 3.8;
          const sc = 1.24 + Math.sin(phase * 0.5) * 0.05;
          bgCanvasRef.current.style.transform = `translate3d(${dx.toFixed(2)}%, ${dy.toFixed(2)}%, 0) scale(${sc.toFixed(4)})`;
        }

        if (layoutWasDirty) {
          measureLayout(vp, count);
        }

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

        // Adaptive vertical anchor (landscape):
        // - Compact landscape (~1024x700) -> upper-middle (~36%)
        // - Large / maximized window (>=1280x820) -> centered (~48%)
        // During the intro before line 0 (`focusIdx === -1`), leave the focal center blank
        // and place line 0 dimmed one slot below, gliding smoothly into place when line 0 begins!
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
        // Disable staggered wave on large seeks (>2 lines) so lines glide in formation without crossing
        const allowStagger = !isFirstFrame && jumpDeltaRef.current <= 2;

        // Visible culling window: only lines within [focusIdx - 5, focusIdx + 6] get GPU compositor layers!
        const visStart = Math.max(0, focusIdx - 5);
        const visEnd = Math.min(count - 1, focusIdx + 6);
        let allVisibleSettled = true;

        // 1. Advance springs (snap far off-screen lines directly to target so zero CPU wasted on them)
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
            [sp.opacity, sp.vOpacity] = stepSpring(sp.opacity, sp.vOpacity, targetOpacity, 185, 26, dt);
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

        // 2. Enforce strict non-overlap floor across visible window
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

        // 3. Commit transforms & verbatim karaoke sweep ONLY for visible lines; release off-screen GPU textures!
        const visMask = visibleMaskRef.current;
        const sweepElsAll = sweepElsRef.current;
        const sweepStatus = sweepStatusRef.current;

        for (let i = 0; i < count; i++) {
          const el = lineRefs.current[i];
          const sp = springsRef.current[i];
          if (!el || !sp) continue;

          const inWindow = i >= visStart && i <= visEnd;
          if (!inWindow) {
            if (visMask[i] !== 0 || isFirstFrame) {
              visMask[i] = 0;
              el.classList.remove("is-visible", "is-active");
              el.style.visibility = "hidden";
              el.style.transform = "none";
              el.style.filter = "none";
            }
            continue;
          }

          if (visMask[i] !== 1) {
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

          const lineSweeps = sweepElsAll[i];
          if (lineSweeps && lineSweeps.length > 0) {
            const desiredStatus = isRealActive
              ? 0
              : realActive >= 0 && i < realActive
                ? 1
                : -1;
            if (isRealActive || sweepStatus[i] !== desiredStatus) {
              sweepStatus[i] = desiredStatus;
              for (let k = 0; k < lineSweeps.length; k++) {
                const sw = lineSweeps[k];
                let prog = 0;
                if (isRealActive) {
                  prog = sw.v ? computeSweepProgress(sw.s, sw.e, posMs) : 1;
                } else if (desiredStatus === 1) {
                  prog = 1;
                }
                applySweepVars(sw.el, prog * 100);
              }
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
        className={`vm-glass-btn ${viewingShowRuby ? "active" : ""}`}
        onClick={() =>
          setViewingShowRuby((v) => {
            const next = !v;
            writeBoolPref("lrcstudio_vm_show_ruby", next);
            return next;
          })
        }
      >
        {t.overlayRuby}
      </button>
      <button
        type="button"
        className={`vm-glass-btn ${viewingShowRomaji ? "active" : ""}`}
        onClick={() =>
          setViewingShowRomaji((v) => {
            const next = !v;
            writeBoolPref("lrcstudio_vm_show_romaji", next);
            return next;
          })
        }
      >
        {t.overlayRomaji}
      </button>
      <button
        type="button"
        className={`vm-glass-btn ${viewingShowTranslation ? "active" : ""}`}
        onClick={() =>
          setViewingShowTranslation((v) => {
            const next = !v;
            writeBoolPref("lrcstudio_vm_show_translation", next);
            return next;
          })
        }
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
        onClick={() =>
          setBlurEnabled((v) => {
            const next = !v;
            writeBoolPref("lrcstudio_vm_blur", next);
            return next;
          })
        }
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
      {/* Dynamic Ambient Blurred Album Art Backdrop (Pre-baked 128x128 Canvas — ZERO per-frame GPU blur!) */}
      <div className="vm-backdrop" aria-hidden="true">
        {!bgReady && <div className="vm-bg-fallback" />}
        <canvas
          ref={bgCanvasRef}
          width={128}
          height={128}
          className="vm-bg-canvas"
          style={{ opacity: bgReady ? 1 : 0 }}
        />
        <div className="vm-bg-scrim" />
      </div>

      {/* Frameless Top Drag & Double-Click Maximize Strip */}
      <div
        className="vm-drag-strip"
        data-tauri-drag-region
        onDoubleClick={() => getCurrentWindow().toggleMaximize().catch(() => {})}
      />

      {/* Collapsible Top-Right Bar: [<] expands lyric controls, [⤡] exits Viewing Mode, [—][□][×] window controls */}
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
          className="vm-icon-btn"
          title={t.switchToEditBtn}
          onClick={onExitViewing}
        >
          <Minimize2 size={14} />
        </button>
        <span className="vm-bar-sep" aria-hidden="true" />
        <button
          type="button"
          className="vm-icon-btn"
          onClick={() => getCurrentWindow().minimize().catch(() => {})}
          aria-label="Minimize"
        >
          <Minus size={14} />
        </button>
        <button
          type="button"
          className="vm-icon-btn"
          onClick={() => getCurrentWindow().toggleMaximize().catch(() => {})}
          aria-label="Maximize"
        >
          <Square size={11} />
        </button>
        <button
          type="button"
          className="vm-icon-btn close"
          onClick={() => getCurrentWindow().close().catch(() => {})}
          aria-label="Close"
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
