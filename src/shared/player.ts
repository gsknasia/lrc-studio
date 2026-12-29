import type { AppSettings } from "./types";

export function detectPlayerKeyClient(
  appId: string | undefined | null,
): string {
  const lower = (appId || "").toLowerCase();
  if (lower.includes("qqmusic")) return "qqmusic";
  if (lower.includes("cloudmusic") || lower.includes("netease"))
    return "cloudmusic";
  if (
    lower.includes("applemusic") ||
    lower.includes("appleinc.applemusic") ||
    lower.includes("itunes")
  ) {
    return "applemusic";
  }
  return "other";
}

export function getPlayerOffsetFromSettings(
  settings: AppSettings | null,
  key: string,
): number {
  if (!settings) return 0;
  const po = settings.player_offsets;
  if (po) {
    if (key === "qqmusic") return po.qqmusic ?? 0;
    if (key === "cloudmusic") return po.cloudmusic ?? 0;
    if (key === "applemusic") return po.applemusic ?? 0;
    if ((po.other ?? 0) !== 0) return po.other;
  }
  return settings.global_offset_ms ?? 0;
}

export interface LiveClockRef {
  basePosMs: number;
  basePerfMs: number;
  isPlaying: boolean;
  effectiveOffsetMs: number;
  durationMs: number;
}

export function playbackPosition(clock: LiveClockRef, now: number): number {
  if (!clock.isPlaying) return clock.basePosMs;
  const pos = clock.basePosMs + Math.max(0, now - clock.basePerfMs);
  return clock.durationMs > 0 ? Math.min(pos, clock.durationMs) : pos;
}
