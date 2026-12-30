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
  return {
    settings: { ...pending?.settings, ...settings },
    overlay: { ...pending?.overlay, ...changes(base.overlay, next.overlay) },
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

type PendingOffset = { key: string; value: number };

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
      tail = tail.then(() => write(job)).catch(fail).finally(() => {
        if (latest.get(job.key) === job) {
          latest.delete(job.key);
          notify();
        }
      });
    }
    return tail;
  };
  return {
    flush,
    value: (key: string) => latest.get(key)?.value ?? null,
    add(key: string, base: number, delta: number) {
      if (!key) return;
      if (queued && queued.key !== key) void flush();
      const value = (latest.get(key)?.value ?? base) + delta;
      if (!Number.isSafeInteger(value)) return;
      queued = { key, value };
      latest.set(key, queued);
      clearTimeout(timer);
      timer = setTimeout(flush, 400);
      notify();
    },
  };
}
