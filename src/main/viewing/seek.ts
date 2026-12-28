export function seekPosition(ms: number, duration: number): number {
  return Math.round(Math.max(0, Math.min(duration, ms)));
}

export function pointerPosition(x: number, left: number, width: number, duration: number): number {
  return seekPosition((x - left) / Math.max(1, width) * duration, duration);
}

export function lyricPosition(start: number, effectiveOffset: number, duration: number): number {
  return seekPosition(start - effectiveOffset, duration);
}
