import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { AppSettings, LoadedSong } from "./types";
import { applySettings, collectSettings, isCurrentSettingsRevision, offsetQueue } from "./queuedWrites";

export function useOffsetWriter(key: string, global: boolean, onError: (error: unknown) => void,
  onSettings?: (settings: AppSettings) => void, onSong?: (song: LoadedSong) => void,
  getSongRevision?: () => number) {
  const [, redraw] = useState(0);
  const fail = useRef(onError);
  fail.current = onError;
  const callbacks = useRef({ onSettings, onSong, getSongRevision });
  callbacks.current = { onSettings, onSong, getSongRevision };
  const [writer] = useState(() => offsetQueue(
    async job => {
      if (global) {
        const saved = await invoke<AppSettings>("set_player_global_offset", { playerKey: job.key, offsetMs: job.value });
        callbacks.current.onSettings?.(saved);
      } else {
        const before = callbacks.current.getSongRevision?.();
        const saved = await invoke<LoadedSong>("set_song_offset", { folderPath: job.key, offsetMs: job.value });
        // An ordered song-loaded event is authoritative; an older command reply
        // must not overwrite it (including a reset back to the original offset).
        if (before === callbacks.current.getSongRevision?.()) callbacks.current.onSong?.(saved);
      }
    },
    () => redraw(n => n + 1),
    error => fail.current(error),
  ));
  useEffect(() => () => { void writer.flush(); }, [key, writer]);
  useEffect(() => {
    const drain = () => { void writer.flush(); };
    const onVisibility = () => { if (document.hidden) drain(); };
    document.addEventListener("visibilitychange", onVisibility);
    window.addEventListener("pagehide", drain);
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("pagehide", drain);
      drain();
    };
  }, [writer]);
  return writer;
}

// Maintain confirmed data separately from unacknowledged fields. Events from
// the other window can update unrelated fields even during a long disk write.
export function useQueuedSettings(onError: (error: unknown) => void) {
  const [settings, render] = useState<AppSettings | null>(null);
  const confirmed = useRef<AppSettings | null>(null);
  const confirmedRevision = useRef(0);
  const latestDisplay = useRef<AppSettings | null>(null);
  const queued = useRef<ReturnType<typeof collectSettings> | undefined>(undefined);
  const sending = useRef<typeof queued.current>(undefined);
  const inFlight = useRef<Promise<void> | null>(null);
  const timer = useRef<number | undefined>(undefined);
  const fail = useRef(onError);
  fail.current = onError;
  const sync = () => {
    const base = confirmed.current;
    if (!base) {
      latestDisplay.current = null;
      return render(null);
    }
    const display = applySettings(base, sending.current, queued.current);
    display.lyrics_dir = base.lyrics_dir;
    latestDisplay.current = display;
    render(display);
  };
  const acceptConfirmed = (value: AppSettings | null) => {
    if (!value) {
      confirmed.current = null;
      confirmedRevision.current = 0;
      return;
    }
    const incomingRev = typeof value.revision === "number" ? value.revision : 0;
    // Discard stale responses or out-of-order events whose revision lags behind confirmed state.
    if (!isCurrentSettingsRevision(incomingRev, confirmedRevision.current)) {
      return;
    }
    if (incomingRev > confirmedRevision.current) {
      confirmedRevision.current = incomingRev;
    }
    confirmed.current = value;
  };
  const setSettings = (value: AppSettings | null) => {
    acceptConfirmed(value);
    sync();
  };
  const flush = (): Promise<void> => {
    if (inFlight.current) return inFlight.current;
    const base = confirmed.current;
    if (!base || !queued.current) return Promise.resolve();
    sending.current = queued.current;
    queued.current = undefined;
    const next = applySettings(base, sending.current);
    const run = (async () => {
      try {
        const saved = await invoke<AppSettings>("update_settings", {
          baseSettings: base,
          newSettings: next,
        });
        if (saved) acceptConfirmed(saved);
        else if (confirmed.current === base) confirmed.current = next;
      } catch (error) {
        fail.current(error);
      } finally {
        sending.current = undefined;
        inFlight.current = null;
        sync();
      }
      if (timer.current === undefined && queued.current) {
        await flush();
      }
    })();
    inFlight.current = run;
    return run;
  };
  const flushSettings = async () => {
    window.clearTimeout(timer.current);
    timer.current = undefined;
    if (inFlight.current) await inFlight.current;
    if (queued.current) await flush();
  };
  const saveSettings = (value: AppSettings | ((current: AppSettings) => AppSettings)) => {
    const current = latestDisplay.current;
    if (!current) return;
    const next = typeof value === "function" ? value(current) : value;
    // Objects are based on the render's snapshot. Functional edits explicitly
    // operate on the latest optimistic value, including rapid wheel events.
    const patch = collectSettings(typeof value === "function" ? current : settings ?? current, next, queued.current);
    if (!Object.keys(patch.settings).length && !Object.keys(patch.overlay).length) return;
    queued.current = patch;
    sync();
    window.clearTimeout(timer.current);
    // Discrete changes (particularly GPU restart and library switches) save immediately.
    const fast = next.gpu_preference !== current.gpu_preference || next.lyrics_dir !== current.lyrics_dir;
    timer.current = window.setTimeout(() => {
      timer.current = undefined;
      void flush();
    }, fast ? 0 : 120);
  };
  useEffect(() => {
    const drain = () => {
      window.clearTimeout(timer.current);
      timer.current = undefined;
      void flush();
    };
    const onVisibility = () => { if (document.hidden) drain(); };
    document.addEventListener("visibilitychange", onVisibility);
    window.addEventListener("pagehide", drain);
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
      window.removeEventListener("pagehide", drain);
      drain();
    };
  }, []);
  return { settings, setSettings, saveSettings, flushSettings };
}
