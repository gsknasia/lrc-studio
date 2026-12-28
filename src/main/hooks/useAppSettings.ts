import React, { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

import { fmt, getMessages } from "../../shared/i18n";
import { formatCssFontFamily } from "../../shared/lyricRender";
import type { AppSettings } from "../../shared/types";
import type { TabId } from "../components/Sidebar";
import { useMainWindowZoom } from "./useMainWindowZoom";

interface Options {
  viewModeRef: React.MutableRefObject<"edit" | "viewing">;
  tab: TabId;
  showToast: (message: string) => void;
}

export function useAppSettings({
  viewModeRef, tab, showToast,
}: Options) {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  React.useLayoutEffect(() => {
    document.documentElement.dataset.theme = settings?.ui_theme ?? "dark";
  }, [settings?.ui_theme]);

  const [systemFonts, setSystemFonts] = useState<string[]>([]);
  const { locale, t } = useMemo(
    () => getMessages(settings?.language),
    [settings?.language],
  );

  useEffect(() => {
    document.documentElement.lang = locale;
  }, [locale]);

  useEffect(() => {
    if (settings?.ui_font_family) {
      document.documentElement.style.setProperty(
        "--ui-font",
        formatCssFontFamily(settings.ui_font_family),
      );
    }
  }, [settings?.ui_font_family]);

  useEffect(() => {
    if (tab !== "settings" || systemFonts.length > 0) return;
    invoke<string[]>("list_system_fonts")
      .then((list) => setSystemFonts(list))
      .catch(() => {});
  }, [tab, systemFonts.length]);

  const settingsRevision = useRef(0);
  const saveSettings = async (next: AppSettings) => {
    const revision = ++settingsRevision.current;
    if (next.lyrics_dir === settings?.lyrics_dir) setSettings(next);
    try {
      await invoke("update_settings", { newSettings: next });
    } catch (e) {
      if (revision !== settingsRevision.current) return;
      setSettings(settings);
      showToast(fmt(t.toastSaveSettingsFailed, { err: String(e) }));
    }
  };

  const setUiScalePct = (pct: number) => {
    if (!settings) return;
    const clampedPct = Math.max(85, Math.min(180, Math.round(pct)));
    const nextScale = Number((clampedPct / 100).toFixed(2));
    saveSettings({ ...settings, ui_scale: nextScale });
  };

  useMainWindowZoom(settings, viewModeRef, saveSettings);

  return {
    settings, setSettings, systemFonts, t, saveSettings, setUiScalePct,
  };
}
