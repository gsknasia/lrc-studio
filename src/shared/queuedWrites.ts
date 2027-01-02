import type { AppSettings } from "./types";

/** Revision zero is a real process-initial snapshot, not a wildcard. */
export function isCurrentSettingsRevision(incoming: number | undefined, confirmed: number): boolean {
  return typeof incoming === "number" && Number.isSafeInteger(incoming)
    ? incoming >= confirmed
    : confirmed === 0;
}

type Patch = {
  settings: Partial<AppSettings>;
  overlay: Partial<AppSettings["overlay"]>;
};

function changes<T extends object>(base: T, next: T): Partial<T> {
  const patch: Partial<T> = {};
  for (const key of Object.keys(next) as (keyof T)[]) {
    if (next[key] !== base[key]) patch[key] = next[key];
  }
  return patch;
}

export function collectSettings(base: AppSettings, next: AppSettings, pending?: Patch): Patch {
  const settings = changes(base, next);
  delete settings.overlay;
  delete settings.revision;
  delete settings.player_offsets;
  delete settings.global_offset_ms;
  const overlay = changes(base.overlay, next.overlay);
  delete overlay.window_x;
  delete overlay.window_y;
  delete overlay.window_width;
  delete overlay.window_height;
  return {
    settings: { ...pending?.settings, ...settings },
    overlay: { ...pending?.overlay, ...overlay },
  };
}

export function applySettings(base: AppSettings, ...patches: (Patch | undefined)[]): AppSettings {
  const result = { ...base, overlay: { ...base.overlay } };
  for (const patch of patches) {
    if (!patch) continue;
    Object.assign(result, patch.settings);
    Object.assign(result.overlay, patch.overlay);
  }
  return result;
}

type PendingOffset = { key: string; value: number; original: number; acknowledged?: boolean };

// Capture the key and value together. A completion can only clear its own entry,
// including when switching A -> B -> A while previous writes are still in flight.
export function offsetQueue(write: (job: PendingOffset) => Promise<void>, notify: () => void, fail: (e: unknown) => void) {
  const latest = new Map<string, PendingOffset>();
  let queued: PendingOffset | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let tail = Promise.resolve();
  const flush = () => {
    clearTimeout(timer);
    const job = queued;
    queued = undefined;
    if (job) {
      tail = tail.then(() => write(job)).then(() => {
        if (latest.get(job.key) === job) { job.acknowledged = true; notify(); }
      }).catch(error => {
        if (latest.get(job.key) === job) { latest.delete(job.key); notify(); }
        fail(error);
      });
    }
    return tail;
  };
  return {
    flush,
    value: (key: string, observed?: number) => {
      const job = latest.get(key);
      if (job?.acknowledged && observed !== undefined && (observed === job.value || observed !== job.original)) {
        latest.delete(key);
        return null;
      }
      return job?.value ?? null;
    },
    add(key: string, base: number, delta: number) {
      if (!key) return;
      if (queued && queued.key !== key) void flush();
      let prev = latest.get(key);
      if (prev?.acknowledged && (base === prev.value || base !== prev.original)) { latest.delete(key); prev = undefined; }
      const value = (prev?.value ?? base) + delta;
      if (!Number.isSafeInteger(value)) return;
      for (const [oldKey, oldJob] of latest) {
        if (oldKey !== key && oldJob.acknowledged) latest.delete(oldKey);
      }
      queued = { key, value, original: base };
      latest.set(key, queued);
      clearTimeout(timer);
      timer = setTimeout(flush, 400);
      notify();
    },
  };
}
