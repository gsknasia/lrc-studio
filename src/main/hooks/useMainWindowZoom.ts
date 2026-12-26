import { useEffect, useRef, type MutableRefObject } from "react";

import type { AppSettings } from "../../shared/types";

/**
 * Keyboard (Ctrl + +/-/0) and Ctrl + Wheel UI zoom shortcuts for Edit Mode.
 * Skipped while in Viewing Mode (which manages its own independent lyric scale).
 */
export function useMainWindowZoom(
  settings: AppSettings | null,
  viewModeRef: MutableRefObject<"edit" | "viewing">,
  saveSettings: (next: AppSettings) => void,
) {
  const settingsRef = useRef<AppSettings | null>(null);
  settingsRef.current = settings;
  const saveRef = useRef(saveSettings);
  saveRef.current = saveSettings;

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (viewModeRef.current === "viewing") return;
      if (!e.ctrlKey || e.altKey || e.shiftKey) return;
      const cur = settingsRef.current;
      if (!cur) return;
      const curPct = Math.round((cur.ui_scale || 1) * 100);
      if (e.key === "=" || e.key === "+") {
        e.preventDefault();
        const next = Math.min(180, curPct + 10);
        saveRef.current({ ...cur, ui_scale: Number((next / 100).toFixed(2)) });
      } else if (e.key === "-") {
        e.preventDefault();
        const next = Math.max(85, curPct - 10);
        saveRef.current({ ...cur, ui_scale: Number((next / 100).toFixed(2)) });
      } else if (e.key === "0") {
        e.preventDefault();
        saveRef.current({ ...cur, ui_scale: 1.0 });
      }
    };

    const onWheel = (e: WheelEvent) => {
      if (viewModeRef.current === "viewing") return;
      if (!e.ctrlKey) return;
      e.preventDefault();
      const cur = settingsRef.current;
      if (!cur) return;
      const curPct = Math.round((cur.ui_scale || 1) * 100);
      const delta = e.deltaY < 0 ? 5 : -5;
      const next = Math.max(85, Math.min(180, curPct + delta));
      saveRef.current({ ...cur, ui_scale: Number((next / 100).toFixed(2)) });
    };

    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("wheel", onWheel);
    };
  }, [viewModeRef]);
}
