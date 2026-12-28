import type { TimedCharChunk } from "../../shared/lyricRender";

export type { LiveClockRef } from "../../shared/player";

export interface LineSpring {
  y: number;
  vy: number;
  scale: number;
  vScale: number;
  opacity: number;
  vOpacity: number;
  blur: number;
  vBlur: number;
}

export interface SweepUnit {
  kind: "char" | "space" | "ruby";
  text: string;
  reading?: string;
  startMs: number;
  endMs: number;
  isVerbatim: boolean;
}

const LATIN_WORD_RE = /[A-Za-z0-9'’\-]/;

export function splitPlainChunk(chunk: TimedCharChunk): SweepUnit[] {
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

export function stepSpring(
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

const lastSweep = new WeakMap<HTMLElement, number>();

export function applySweepVars(el: HTMLElement, pct: number) {
  if (lastSweep.get(el) === pct) return;
  lastSweep.set(el, pct);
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
