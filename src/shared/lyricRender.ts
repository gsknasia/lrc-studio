import type { LyricLine, RubySpan } from "./types";

export interface TimedCharChunk {
  text: string;
  startMs: number;
  endMs: number;
  isVerbatim: boolean;
}

export type RenderSegment =
  | {
      kind: "plain";
      chunks: TimedCharChunk[];
    }
  | {
      kind: "ruby";
      ruby: RubySpan;
      reading: string;
      chunks: TimedCharChunk[];
      startMs: number;
      endMs: number;
      isVerbatim: boolean;
    };

/**
 * Find the currently active lyric line index for a given playback position (ms).
 */
export function findActiveLineIndex(lines: LyricLine[], posMs: number): number {
  // Upper bound keeps the last line when multiple lines share a timestamp.
  let lo = 0;
  let hi = lines.length;
  while (lo < hi) {
    const mid = lo + Math.floor((hi - lo) / 2);
    if (lines[mid].start_ms <= posMs) lo = mid + 1;
    else hi = mid;
  }
  return lo - 1;
}

/**
 * Compute karaoke sweep progress in `[0, 1]` for a timed chunk at `posMs`.
 */
export function computeSweepProgress(
  startMs: number,
  endMs: number,
  posMs: number,
): number {
  if (posMs <= startMs) return 0;
  if (endMs <= startMs) return posMs >= startMs ? 1 : 0;
  if (posMs >= endMs) return 1;
  return (posMs - startMs) / (endMs - startMs);
}

/**
 * Build atomic render segments combining verbatim `WordSpan` timings and strictly
 * verified `RubySpan` annotations using Unicode scalar (codepoint) indexing.
 *
 * Even if a verbatim QRC word boundary splits a compound Kanji word (e.g. `今(t1)日(t2)`
 * with ruby `{今日|きょう}`), `今日` stays inside ONE `<ruby>` element while each
 * inner character still sweeps smoothly according to its own verbatim timestamp!
 */
export function buildRenderSegments(
  line: LyricLine,
  showRuby: boolean,
): RenderSegment[] {
  const chars = Array.from(line.text);
  const len = chars.length;
  if (len === 0) return [];

  const isVerbatim = line.words.length > 0;
  const lineStart = line.start_ms;
  const lineEnd = lineStart + (line.duration_ms ?? 3500);

  // Assign each character its exact timing interval
  const charStartMs = new Array<number>(len).fill(lineStart);
  const charEndMs = new Array<number>(len).fill(lineEnd);

  if (isVerbatim) {
    for (const w of line.words) {
      const s = Math.max(0, w.char_start);
      const e = Math.min(len, w.char_end);
      const wEnd = w.start_ms + Math.max(w.duration_ms, 1);
      for (let i = s; i < e; i++) {
        charStartMs[i] = w.start_ms;
        charEndMs[i] = wEnd;
      }
    }
  }

  // Index verified rubies by start char
  const rubyByStart = new Map<number, RubySpan>();
  if (showRuby && line.ruby_status.status === "verified") {
    for (const r of line.rubies) {
      if (r.char_start >= 0 && r.char_end <= len && r.char_start < r.char_end) {
        rubyByStart.set(r.char_start, r);
      }
    }
  }

  const groupChunks = (from: number, to: number): TimedCharChunk[] => {
    const chunks: TimedCharChunk[] = [];
    let i = from;
    while (i < to) {
      const sMs = charStartMs[i];
      const eMs = charEndMs[i];
      let j = i + 1;
      while (j < to && charStartMs[j] === sMs && charEndMs[j] === eMs) {
        j++;
      }
      chunks.push({
        text: chars.slice(i, j).join(""),
        startMs: sMs,
        endMs: eMs,
        isVerbatim,
      });
      i = j;
    }
    return chunks;
  };

  const segments: RenderSegment[] = [];
  let cursor = 0;

  while (cursor < len) {
    const r = rubyByStart.get(cursor);
    if (r) {
      const chunks = groupChunks(r.char_start, r.char_end);
      const minStart = chunks.reduce((m, c) => Math.min(m, c.startMs), Infinity);
      const maxEnd = chunks.reduce((m, c) => Math.max(m, c.endMs), 0);
      segments.push({
        kind: "ruby",
        ruby: r,
        reading: r.reading,
        chunks,
        startMs: Number.isFinite(minStart) ? minStart : lineStart,
        endMs: maxEnd > 0 ? maxEnd : lineEnd,
        isVerbatim,
      });
      cursor = r.char_end;
    } else {
      let next = cursor + 1;
      while (next < len && !rubyByStart.has(next)) {
        next++;
      }
      segments.push({
        kind: "plain",
        chunks: groupChunks(cursor, next),
      });
      cursor = next;
    }
  }

  return segments;
}

export function formatTimeClock(ms: number): string {
  const safe = Math.max(0, Math.floor(ms / 1000));
  const min = Math.floor(safe / 60);
  const sec = safe % 60;
  return `${String(min).padStart(2, "0")}:${String(sec).padStart(2, "0")}`;
}

const GENERIC_FAMILIES = new Set([
  "sans-serif",
  "serif",
  "monospace",
  "cursive",
  "fantasy",
  "system-ui",
  "ui-sans-serif",
  "ui-serif",
  "ui-monospace",
]);

/**
 * Safely quote font family names (essential for names containing dots/spaces/CJK like
 * `萝莉体-DDC.yolan` or `Yu Gothic UI`) and append a reliable CJK fallback stack so
 * missing Kanji glyphs never render as tofu boxes.
 */
export function formatCssFontFamily(raw: string | undefined | null): string {
  const fallback = "'Yu Gothic UI', 'Microsoft YaHei UI', sans-serif";
  if (!raw || !raw.trim()) return fallback;

  const parts = raw
    .split(",")
    .map((p) => p.trim())
    .filter(Boolean)
    .map((p) => {
      if (
        (p.startsWith('"') && p.endsWith('"')) ||
        (p.startsWith("'") && p.endsWith("'"))
      ) {
        return p;
      }
      if (GENERIC_FAMILIES.has(p.toLowerCase())) {
        return p;
      }
      const escaped = p.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
      return `"${escaped}"`;
    });

  if (parts.length === 0) return fallback;
  const hasGeneric = parts.some((p) => GENERIC_FAMILIES.has(p.toLowerCase()));
  if (!hasGeneric) {
    parts.push("'Yu Gothic UI'", "'Microsoft YaHei UI'", "sans-serif");
  }
  return parts.join(", ");
}
