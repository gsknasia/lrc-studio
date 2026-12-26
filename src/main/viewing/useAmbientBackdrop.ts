import { useEffect, useState, type RefObject } from "react";

/**
 * Pre-bake the blurred album cover ONCE onto a tiny 128x128 offscreen canvas
 * (64KB GPU texture vs ~60MB live full-screen GPU blur) and release its backing
 * store immediately on unmount.
 */
export function useAmbientBackdrop(
  canvasRef: RefObject<HTMLCanvasElement | null>,
  coverSrc: string,
  coverFailed: boolean,
): boolean {
  const [bgReady, setBgReady] = useState(false);

  useEffect(() => {
    return () => {
      const canvas = canvasRef.current;
      if (canvas) {
        canvas.width = 0;
        canvas.height = 0;
      }
    };
  }, [canvasRef]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!coverSrc || coverFailed || !canvas) {
      setBgReady(false);
      return;
    }

    let cancelled = false;
    const img = new Image();
    if (!coverSrc.startsWith("data:") && !coverSrc.startsWith("blob:")) {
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
  }, [canvasRef, coverSrc, coverFailed]);

  return bgReady;
}
