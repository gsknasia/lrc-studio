import { useEffect, useRef, type MutableRefObject } from "react";

import type { AppSettings } from "../../shared/types";

/**
 * Keyboard (Ctrl + +/-/0) and Ctrl + Wheel UI zoom shortcuts for Edit Mode.
 * Skipped while in Viewing Mode (which manages its own independent lyric scale).
 */
export function useMainWindowZoom(
  settings: AppSettings | null,
  viewModeRef: MutableRefObject<"edit" | "viewing">,
  saveSettings: (next: AppSettings | ((current: AppSettings) => AppSettings)) => void,
) {
  const settingsRef = useRef<AppSettings | null>(null);
  settingsRef.current = settings;
  const saveRef = useRef(saveSettings);
  saveRef.current = saveSettings;

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (viewModeRef.current === "viewing") return;
      if (!e.ctrlKey || e.altKey || (e.shiftKey && e.key !== "+")) return;
      const cur = settingsRef.current;
      if (!cur) return;
      if (e.key === "=" || e.key === "+") {
        e.preventDefault();
        saveRef.current(latest => ({...latest, ui_scale: Math.min(180, Math.round((latest.ui_scale || 1)*100)+10)/100}));
      } else if (e.key === "-") {
        e.preventDefault();
        saveRef.current(latest => ({...latest, ui_scale: Math.max(85, Math.round((latest.ui_scale || 1)*100)-10)/100}));
      } else if (e.key === "0") {
        e.preventDefault();
        saveRef.current(latest => ({...latest, ui_scale: 1.0}));
      }
    };

    const onWheel = (e: WheelEvent) => {
      if (viewModeRef.current === "viewing") return;
      if (!e.ctrlKey || e.deltaY === 0) return;
      e.preventDefault();
      const cur = settingsRef.current;
      if (!cur) return;
      const delta = e.deltaY < 0 ? 5 : -5;
      saveRef.current(latest => ({...latest, ui_scale: Math.max(85, Math.min(180, Math.round((latest.ui_scale || 1)*100)+delta))/100}));
    };

    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("wheel", onWheel, { passive: false });
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("wheel", onWheel);
    };
  }, [viewModeRef]);
}
