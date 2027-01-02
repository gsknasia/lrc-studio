import { useCallback, useEffect, useRef, useState, type RefObject } from "react";

export type BackdropMotion = "calm" | "lively" | "reactive";

interface BakedArtwork {
  base: HTMLCanvasElement;
  lobe: HTMLCanvasElement;
}

const TILE_SIZE = 128;
const CROSSFADE_MS = 620;

function disposeArtwork(art: BakedArtwork | null) {
  if (!art) return;
  art.base.width = 0;
  art.base.height = 0;
  art.lobe.width = 0;
  art.lobe.height = 0;
}

function bakeArtwork(img: HTMLImageElement): BakedArtwork | null {
  const base = document.createElement("canvas");
  base.width = TILE_SIZE;
  base.height = TILE_SIZE;
  const bctx = base.getContext("2d", { alpha: false });
  if (!bctx) return null;

  // Keep distinct, luminous color regions from the album art instead of over-blurring into mud.
  bctx.fillStyle = "#111626";
  bctx.fillRect(0, 0, TILE_SIZE, TILE_SIZE);
  bctx.filter = "blur(4px) saturate(1.55) brightness(0.84) contrast(1.06)";
  bctx.drawImage(img, -10, -10, TILE_SIZE + 20, TILE_SIZE + 20);
  bctx.filter = "none";

  // Build a radially-feathered lobe sprite so orbiting layers blend smoothly into each other
  // with organic color transitions instead of flattening the canvas into grey.
  const lobe = document.createElement("canvas");
  lobe.width = TILE_SIZE;
  lobe.height = TILE_SIZE;
  const lctx = lobe.getContext("2d");
  if (!lctx) {
    base.width = 0;
    base.height = 0;
    return null;
  }
  lctx.drawImage(base, 0, 0);
  lctx.globalCompositeOperation = "destination-in";
  const r = TILE_SIZE * 0.5;
  const grad = lctx.createRadialGradient(r, r, r * 0.08, r, r, r);
  grad.addColorStop(0, "rgba(0, 0, 0, 1)");
  grad.addColorStop(0.5, "rgba(0, 0, 0, 0.72)");
  grad.addColorStop(0.82, "rgba(0, 0, 0, 0.22)");
  grad.addColorStop(1, "rgba(0, 0, 0, 0)");
  lctx.fillStyle = grad;
  lctx.fillRect(0, 0, TILE_SIZE, TILE_SIZE);
  lctx.globalCompositeOperation = "source-over";

  return { base, lobe };
}

function drawLiquidMesh(
  ctx: CanvasRenderingContext2D,
  art: BakedArtwork,
  w: number,
  h: number,
  phase: number,
  motion: BackdropMotion,
  energy: number,
) {
  const cx = w * 0.5;
  const cy = h * 0.5;

  if (motion === "calm") {
    ctx.globalCompositeOperation = "source-over";
    ctx.globalAlpha = 1;
    ctx.drawImage(art.base, -8, -8, w + 16, h + 16);
    return;
  }

  // Distinct Apple Music-style fluid color clouds: a clearer artwork base plus radially feathered
  // orbiting color lobes that glide and softly transition into each other.
  const amp = motion === "reactive" ? 1.0 + energy * 0.5 : 1.0;

  // Base full-bleed artwork wash (keeps recognizable color composition across the frame)
  ctx.save();
  ctx.globalCompositeOperation = "source-over";
  ctx.translate(cx, cy);
  ctx.rotate(Math.sin(phase * 0.24) * 0.35 + phase * 0.08);
  // A rotated square must still cover the corners of the display and scratch tiles.
  const baseScale = Math.SQRT2 + 0.01 + (1 + Math.sin(phase * 0.65)) * 0.04 * amp;
  ctx.scale(baseScale, baseScale);
  ctx.globalAlpha = 1;
  ctx.drawImage(art.base, -cx, -cy, w, h);
  ctx.restore();

  // Layer 2: large feathered color lobe gliding across the upper-left / center
  ctx.save();
  ctx.translate(
    cx + Math.cos(phase * 0.68) * w * 0.28 * amp,
    cy + Math.sin(phase * 0.54) * h * 0.24 * amp,
  );
  ctx.rotate(-phase * 0.32 + 1.05);
  const s2 = 1.28 + Math.cos(phase * 0.85) * 0.14 * amp;
  ctx.scale(s2, s2);
  ctx.globalAlpha = 0.72;
  ctx.drawImage(art.lobe, -cx, -cy, w, h);
  ctx.restore();

  // Layer 3: feathered opposing lobe bringing rich accent colors across the opposite quadrant
  ctx.save();
  ctx.translate(
    cx - Math.sin(phase * 0.58 + 1.6) * w * 0.28 * amp,
    cy + Math.cos(phase * 0.66 + 2.4) * h * 0.26 * amp,
  );
  ctx.rotate(phase * 0.42 + 2.6);
  const s3 = 1.18 + Math.sin(phase * 1.05) * 0.14 * amp;
  ctx.scale(s3, s3);
  ctx.globalAlpha = 0.62;
  ctx.drawImage(art.lobe, -cx, -cy, w, h);
  ctx.restore();

  // Layer 4: soft luminous sheen lobe (screen blend) for rich Apple Music color transitions
  ctx.save();
  ctx.globalCompositeOperation = "screen";
  ctx.translate(
    cx + Math.sin(phase * 0.84 + 0.5) * w * 0.26 * amp,
    cy - Math.cos(phase * 0.72 + 1.2) * h * 0.22 * amp,
  );
  ctx.rotate(phase * 0.52 + 3.8);
  const s4 = 1.05 + Math.sin(phase * 1.1) * 0.12 * amp;
  ctx.scale(s4, s4);
  ctx.globalAlpha = motion === "reactive" ? Math.min(0.42, 0.22 + energy * 0.2) : 0.24;
  ctx.drawImage(art.lobe, -cx, -cy, w, h);
  ctx.restore();

  ctx.globalCompositeOperation = "source-over";
  ctx.globalAlpha = 1;
}

/**
 * Pre-bake the softly-diffused album cover ONCE onto lightweight 128x128 offscreen tiles and
 * composite Apple Music-style fluid color clouds onto a 256x256 display canvas (~256KB GPU texture
 * vs ~60MB live full-screen blur), with silky 900ms crossfades on track changes and ZERO black flash.
 */
export function useAmbientBackdrop(
  canvasRef: RefObject<HTMLCanvasElement | null>,
  coverSrc: string,
  coverFailed: boolean,
  motion: BackdropMotion,
  fpsLimit = 120,
): {
  bgReady: boolean;
  renderBackdropFrame: (now: number, motion: BackdropMotion, energy: number) => void;
} {
  const [bgReady, setBgReady] = useState(false);
  const currentArtRef = useRef<BakedArtwork | null>(null);
  const prevArtRef = useRef<BakedArtwork | null>(null);
  const scratchCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const fadeStartRef = useRef<number>(0);
  const phaseRef = useRef<number>(0);
  const lastStepRef = useRef<number>(0);
  const lastEnergyRef = useRef<number>(0.25);
  const motionRef = useRef<BackdropMotion>(motion);
  motionRef.current = motion;
  const fpsLimitRef = useRef<number>(fpsLimit);
  fpsLimitRef.current = fpsLimit;

  const paintComposite = useCallback(
    (now: number, activeMotion: BackdropMotion, energy: number, advance: boolean) => {
      const canvas = canvasRef.current;
      const curArt = currentArtRef.current;
      if (!canvas || !curArt) return;
      const ctx = canvas.getContext("2d", { alpha: false });
      if (!ctx) return;

      const w = canvas.width || 256;
      const h = canvas.height || 256;

      if (advance) {
        const dt =
          lastStepRef.current > 0
            ? Math.min(0.08, Math.max(0.001, (now - lastStepRef.current) / 1000))
            : 1 / 30;
        lastStepRef.current = now;
        const speed =
          activeMotion === "reactive"
            ? 0.56 + energy * 1.05
            : activeMotion === "lively"
              ? 0.52
              : 0.14;
        phaseRef.current = (phaseRef.current + dt * speed) % (Math.PI * 200);
      }

      const prevArt = prevArtRef.current;
      const fadeElapsed = fadeStartRef.current > 0 ? now - fadeStartRef.current : CROSSFADE_MS + 1;

      if (prevArt && fadeElapsed < CROSSFADE_MS) {
        const t = Math.max(0, Math.min(1, fadeElapsed / CROSSFADE_MS));
        // Smooth cubic ease-in-out dissolve with subtle incoming zoom settle
        const eased =
          t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;

        ctx.globalCompositeOperation = "source-over";
        ctx.globalAlpha = 1;
        drawLiquidMesh(ctx, prevArt, w, h, phaseRef.current, activeMotion, energy);

        let scratch = scratchCanvasRef.current;
        if (!scratch) {
          scratch = document.createElement("canvas");
          scratchCanvasRef.current = scratch;
        }
        if (scratch.width !== w || scratch.height !== h) {
          scratch.width = w;
          scratch.height = h;
        }
        const sctx = scratch.getContext("2d", { alpha: false });
        if (sctx) {
          drawLiquidMesh(sctx, curArt, w, h, phaseRef.current, activeMotion, energy);
          const settleScale = 1 + (1 - eased) * 0.055;
          ctx.save();
          ctx.globalAlpha = eased;
          ctx.translate(w * 0.5, h * 0.5);
          ctx.scale(settleScale, settleScale);
          ctx.drawImage(scratch, -w * 0.5, -h * 0.5, w, h);
          ctx.restore();
          ctx.globalAlpha = 1;
        }
      } else {
        if (prevArt) {
          disposeArtwork(prevArt);
          prevArtRef.current = null;
          fadeStartRef.current = 0;
        }
        ctx.globalCompositeOperation = "source-over";
        ctx.globalAlpha = 1;
        drawLiquidMesh(ctx, curArt, w, h, phaseRef.current, activeMotion, energy);
      }
    },
    [canvasRef],
  );

  // Release backing stores immediately on unmount
  useEffect(() => {
    return () => {
      disposeArtwork(currentArtRef.current);
      currentArtRef.current = null;
      disposeArtwork(prevArtRef.current);
      prevArtRef.current = null;
      if (scratchCanvasRef.current) {
        scratchCanvasRef.current.width = 0;
        scratchCanvasRef.current.height = 0;
        scratchCanvasRef.current = null;
      }
      // React owns the visible canvas. StrictMode reuses it after effect cleanup.
    };
  }, [canvasRef]);

  // Repaint immediately if user switches motion mode while paused
  useEffect(() => {
    if (currentArtRef.current) {
      paintComposite(performance.now(), motion, lastEnergyRef.current, false);
    }
  }, [motion, paintComposite]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!coverSrc || coverFailed || !canvas) {
      disposeArtwork(currentArtRef.current);
      currentArtRef.current = null;
      disposeArtwork(prevArtRef.current);
      prevArtRef.current = null;
      fadeStartRef.current = 0;
      setBgReady(false);
      return;
    }

    let cancelled = false;
    let fadeRaf = 0;
    const img = new Image();
    img.referrerPolicy = "no-referrer";
    img.onload = () => {
      if (cancelled) return;
      const baked = bakeArtwork(img);
      if (!baked) return;

      disposeArtwork(prevArtRef.current);
      const hadPrev = Boolean(currentArtRef.current);
      prevArtRef.current = currentArtRef.current;
      currentArtRef.current = baked;

      const reduceMotion =
        typeof window !== "undefined" &&
        window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;

      const startNow = performance.now();
      fadeStartRef.current = hadPrev && !reduceMotion ? startNow : 0;
      setBgReady(true);
      paintComposite(startNow, motionRef.current, lastEnergyRef.current, false);

      // Drive the smooth crossfade even if playback is currently paused (respecting FPS limit)
      if (hadPrev && !reduceMotion) {
        let lastFadePaint = startNow;
        const stepFade = (ts: number) => {
          fadeRaf = 0;
          if (cancelled || !prevArtRef.current || document.hidden) return;
          const cap = fpsLimitRef.current;
          const minInterval = cap > 0 ? 1000 / Math.min(cap, 60) : 0;
          const done = ts - startNow >= CROSSFADE_MS;
          if (done || minInterval <= 0 || ts - lastFadePaint >= minInterval - 1) {
            lastFadePaint = ts;
            paintComposite(ts, motionRef.current, lastEnergyRef.current, false);
          }
          if (!done && ts - startNow < CROSSFADE_MS + 60) {
            fadeRaf = requestAnimationFrame(stepFade);
          }
        };
        if (!document.hidden) {
          fadeRaf = requestAnimationFrame(stepFade);
        }
      }
    };
    const onVisibility = () => {
      if (cancelled) return;
      if (document.hidden) {
        if (fadeRaf) {
          cancelAnimationFrame(fadeRaf);
          fadeRaf = 0;
        }
      } else if (currentArtRef.current) {
        if (prevArtRef.current) {
          disposeArtwork(prevArtRef.current);
          prevArtRef.current = null;
          fadeStartRef.current = 0;
        }
        paintComposite(performance.now(), motionRef.current, lastEnergyRef.current, false);
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    img.onerror = () => {
      if (cancelled) return;
      disposeArtwork(currentArtRef.current);
      currentArtRef.current = null;
      disposeArtwork(prevArtRef.current);
      prevArtRef.current = null;
      fadeStartRef.current = 0;
      setBgReady(false);
    };
    img.src = coverSrc;

    return () => {
      cancelled = true;
      document.removeEventListener("visibilitychange", onVisibility);
      if (fadeRaf) cancelAnimationFrame(fadeRaf);
      img.onload = null;
      img.onerror = null;
      img.removeAttribute("src");
    };
  }, [canvasRef, coverSrc, coverFailed, paintComposite]);

  const renderBackdropFrame = useCallback(
    (now: number, activeMotion: BackdropMotion, energy: number) => {
      lastEnergyRef.current = energy;
      paintComposite(now, activeMotion, energy, true);
    },
    [paintComposite],
  );

  return { bgReady, renderBackdropFrame };
}
