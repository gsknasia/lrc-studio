import { invoke } from "@tauri-apps/api/core";
import { useLayoutEffect, useRef, type PointerEvent, type KeyboardEvent } from "react";
import type { PlayerSnapshot } from "../../shared/types";
import { playbackPosition, type LiveClockRef } from "../../shared/player";
import { pointerPosition, seekPosition } from "./seek";

type Ref<T> = { current: T };

export function useSeek(
  player: PlayerSnapshot | null,
  clock: Ref<LiveClockRef>,
  wake: Ref<(() => void) | null>,
  onFailure: () => void,
) {
  const id = player?.connected ? player.seek_id : null;
  const duration = player?.duration_ms ?? 0;
  const enabled = id != null && duration > 0;
  const preview = useRef<number | null>(null);
  const slider = useRef<HTMLDivElement>(null);
  const pointer = useRef<number | null>(null);
  const revision = useRef(0);
  const pending = useRef(false);

  const update = (value: number | null) => {
    preview.current = value;
    wake.current?.();
  };

  useLayoutEffect(() => {
    wake.current?.();
    return () => {
      revision.current++;
      pending.current = false;
      pointer.current = null;
      preview.current = null;
    };
  }, [id, duration, wake]);

  const commit = async (positionMs: number) => {
    if (!enabled || pending.current || pointer.current !== null) return;
    const request = ++revision.current;
    pending.current = true;
    update(positionMs);
    const ok = await invoke<boolean>("seek_playback", { seekId: id, positionMs })
      .catch(() => false);
    if (revision.current !== request) return;
    pending.current = false;
    if (ok) {
      clock.current = { ...clock.current, basePosMs: positionMs, basePerfMs: performance.now() };
    } else {
      onFailure();
    }
    update(null);
  };

  const atPointer = (event: PointerEvent<HTMLDivElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    return pointerPosition(event.clientX, rect.left, rect.width, duration);
  };
  const cancel = (event: PointerEvent<HTMLDivElement>) => {
    if (pointer.current !== event.pointerId) return;
    pointer.current = null;
    update(null);
  };

  const handlers = enabled ? {
    onPointerDown(event: PointerEvent<HTMLDivElement>) {
      if (event.button !== 0 || pending.current || pointer.current !== null) return;
      pointer.current = event.pointerId;
      event.currentTarget.setPointerCapture(event.pointerId);
      update(atPointer(event));
    },
    onPointerMove(event: PointerEvent<HTMLDivElement>) {
      if (pointer.current === event.pointerId) update(atPointer(event));
    },
    onPointerUp(event: PointerEvent<HTMLDivElement>) {
      if (pointer.current !== event.pointerId) return;
      pointer.current = null;
      void commit(atPointer(event));
    },
    onPointerCancel: cancel,
    onLostPointerCapture: cancel,
    onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
      const pos = playbackPosition(clock.current, performance.now());
      const targets: Record<string, number> = {
        ArrowLeft: pos - 5000, ArrowRight: pos + 5000,
        ArrowDown: pos - 5000, ArrowUp: pos + 5000, Home: 0, End: duration,
      };
      if (!Object.prototype.hasOwnProperty.call(targets, event.key)) return;
      event.preventDefault();
      void commit(seekPosition(targets[event.key], duration));
    },
  } : {};

  return { enabled, preview, slider, handlers, commit };
}
