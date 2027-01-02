export const MIN_FPS_LIMIT = 30;
export const MAX_FPS_LIMIT = 400;
export const UNLIMITED_SLIDER_POSITION = MAX_FPS_LIMIT + 1;

export function normalizeFpsLimit(value: number | undefined): number {
  if (value === undefined || !Number.isFinite(value) || value < 0) return 120;
  if (value === 0 || value > MAX_FPS_LIMIT) return 0;
  return Math.max(MIN_FPS_LIMIT, Math.round(value));
}

export function fpsSliderPosition(value: number | undefined): number {
  return normalizeFpsLimit(value) || UNLIMITED_SLIDER_POSITION;
}

export function fpsLimitFromSlider(position: number): number {
  if (!Number.isFinite(position)) return 120;
  return position > MAX_FPS_LIMIT ? 0 : Math.max(MIN_FPS_LIMIT, Math.round(position));
}

export const FPS_TICK_MARKS = [30, 60, 90, 120, 144, 180, 200, 240, 280, 300, 360, 400] as const;

/** Incomplete/invalid text is kept in the input until commit; it never writes settings. */
export function fpsLimitFromInput(input: string): number | undefined {
  const text = input.trim();
  if (text === "") return 0;
  if (!/^\+?\d+(?:\.\d+)?$/.test(text)) return undefined;
  const value = Number(text);
  if (!Number.isFinite(value) || value < 0) return undefined;
  return value === 0 ? 0 : fpsLimitFromSlider(value);
}
