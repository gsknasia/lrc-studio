import React, { useEffect, useState } from "react";
import { Monitor, Moon, RotateCw, Sun } from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { fmt, type Messages } from "../../shared/i18n";
import type { AppSettings, GpuAdapterInfo, PlayerSnapshot } from "../../shared/types";
import { formatByteSize } from "../hooks/coverSelection";
import { clearCoverMemoryCache } from "../hooks/useCoverArt";
import {
  FontPicker,
  FontSizeControl,
  ToggleSwitch,
} from "./controls/SettingControls";
import { OverlayAppearanceSections } from "./settings/OverlayAppearanceSections";

let startupGpuPreference: string | null = null;

interface SettingsTabProps {
  settings: AppSettings;
  player: PlayerSnapshot | null;
  systemFonts: string[];
  onSaveSettings: (next: AppSettings) => void;
  onFlushSettings: () => Promise<void>;
  offsetMs: number;
  offsetLabel: string;
  onOffsetChange: (delta: number) => void;
  onResetLibrary: () => void;
  resettingLibrary: boolean;
  onSetUiScalePct: (pct: number) => void;
  onShowToast: (msg: string) => void;
  t: Messages;
}

export const SettingsTab: React.FC<SettingsTabProps> = ({
  settings,
  player,
  systemFonts,
  onSaveSettings,
  onFlushSettings,
  offsetMs,
  offsetLabel,
  onOffsetChange,
  onResetLibrary,
  resettingLibrary,
  onSetUiScalePct,
  onShowToast,
  t,
}) => {
  const [offsetDraft, setOffsetDraft] = useState<string | null>(null);
  useEffect(() => setOffsetDraft(null), [offsetLabel]);
  const [directory, setDirectory] = useState(settings.lyrics_dir);
  useEffect(() => setDirectory(settings.lyrics_dir), [settings.lyrics_dir]);
  const applyDirectory = (value: string) => {
    if (value.trim() && value.trim() !== settings.lyrics_dir) {
      onSaveSettings({ ...settings, lyrics_dir: value.trim() });
    }
  };
  const [appVersion, setAppVersion] = useState<string>("");
  const [gpuAdapters, setGpuAdapters] = useState<GpuAdapterInfo[]>([]);
  const [coverCacheStats, setCoverCacheStats] = useState<{
    file_count: number;
    total_bytes: number;
  }>({ file_count: 0, total_bytes: 0 });
  const [clearingCoverCache, setClearingCoverCache] = useState(false);
  if (startupGpuPreference === null) {
    startupGpuPreference = settings.gpu_preference || "primary";
  }
  const preference = settings.gpu_preference || "primary";
  // Older versions could save the ordinal of an extra DXGI entry.
  const model = preference.replace(/:\d+$/, ":0");
  const selectedGpu = gpuAdapters.some((gpu) => gpu.id === preference)
    ? preference
    : gpuAdapters.find((gpu) => gpu.id === model)?.id
      ?? (preference === "system" ? "system" : "primary");
  const gpuNeedsRestart =
    (settings.gpu_preference || "primary") !== startupGpuPreference;
  useEffect(() => {
    let active = true;
    const refreshCoverStats = () => {
      invoke<{ file_count: number; total_bytes: number }>("get_cover_cache_stats")
        .then((stats) => { if (active && stats) setCoverCacheStats(stats); })
        .catch(() => {});
    };
    getVersion()
      .then((v) => { if (active) setAppVersion(v); })
      .catch(() => {});
    invoke<GpuAdapterInfo[]>("list_gpu_adapters")
      .then((list) => { if (active) setGpuAdapters(list); })
      .catch(() => {});
    refreshCoverStats();
    const unlistenPromise = listen("cover-cache-updated", () => {
      if (active) refreshCoverStats();
    });
    return () => {
      active = false;
      void unlistenPromise.then((stop) => stop()).catch(() => {});
    };
  }, []);

  const handleClearCoverCache = async () => {
    if (clearingCoverCache) return;
    setClearingCoverCache(true);
    try {
      const res = await invoke<{ removed_files: number; freed_bytes: number }>("clear_cover_cache");
      clearCoverMemoryCache();
      const latest = await invoke<{ file_count: number; total_bytes: number }>("get_cover_cache_stats")
        .catch(() => ({ file_count: 0, total_bytes: 0 }));
      setCoverCacheStats(latest);
      onShowToast(
        fmt(t.coverCacheCleared, {
          count: res.removed_files,
          size: formatByteSize(res.freed_bytes),
        }),
      );
    } catch (err) {
      onShowToast(fmt(t.coverCacheClearFailed, { err: String(err) }));
    } finally {
      setClearingCoverCache(false);
    }
  };

  return (
    <div className="settings-wrap tab-panel-anim">
      <OverlayAppearanceSections
        settings={settings}
        systemFonts={systemFonts}
        onSaveSettings={onSaveSettings}
        t={t}
      />

      {/* Section 4: App Interface, Playback & Storage */}
      <section className="settings-card">
        <div className="settings-card-head">
          <h3>{t.secAppTitle}</h3>
          <span>{t.secAppSub}</span>
        </div>

        <div className="setting-rows">
          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.languageTitle}</span>
              <span className="setting-row-desc">{t.languageDesc}</span>
            </div>
            <div className="segmented">
              {(
                [
                  { id: "auto", label: t.languageAuto },
                  { id: "zh-Hans", label: "简体中文" },
                  { id: "zh-Hant", label: "繁體中文" },
                  { id: "ja", label: "日本語" },
                  { id: "en", label: "English" },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  className={`seg-btn ${
                    (settings.language || "auto") === opt.id ? "active" : ""
                  }`}
                  onClick={() =>
                    onSaveSettings({ ...settings, language: opt.id })
                  }
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.themeTitle}</span>
            </div>
            <div className="segmented theme-picker" role="group" aria-label={t.themeTitle}>
              {([
                ["light", t.themeLight, Sun],
                ["dark", t.themeDark, Moon],
                ["system", t.themeSystem, Monitor],
              ] as const).map(([value, label, Icon]) => (
                <button
                  key={value}
                  type="button"
                  className={settings.ui_theme === value ? "seg-btn active" : "seg-btn"}
                  aria-pressed={settings.ui_theme === value}
                  onClick={() => onSaveSettings({ ...settings, ui_theme: value })}
                >
                  <Icon size={14} aria-hidden />{label}
                </button>
              ))}
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.uiScaleTitle}</span>
              <span className="setting-row-desc">{t.uiScaleDesc}</span>
            </div>
            <div className="setting-row-ctrl">
              <FontSizeControl
                inline
                min={85}
                max={180}
                unit="%"
                inputTitle={fmt(t.sizeInputTitle, { min: 85, max: 180 })}
                value={Math.round((settings.ui_scale || 1) * 100)}
                onCommit={(pct) => onSetUiScalePct(pct)}
              />
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.uiFontTitle}</span>
              <span className="setting-row-desc">{t.uiFontDesc}</span>
            </div>
            <div className="setting-row-ctrl">
              <FontPicker
                value={settings.ui_font_family || "Microsoft YaHei UI"}
                fonts={systemFonts}
                t={t}
                onChange={(v) =>
                  onSaveSettings({ ...settings, ui_font_family: v })
                }
              />
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.autoStartTitle}</span>
              <span className="setting-row-desc">{t.autoStartDesc}</span>
            </div>
            <ToggleSwitch
              label={t.autoStartTitle}
              checked={settings.auto_start ?? false}
              onChange={(v) => onSaveSettings({ ...settings, auto_start: v })}
            />
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.startMinimizedTitle}</span>
              <span className="setting-row-desc">{t.startMinimizedDesc}</span>
            </div>
            <ToggleSwitch
              label={t.startMinimizedTitle}
              checked={settings.start_minimized_to_tray ?? false}
              onChange={(v) =>
                onSaveSettings({ ...settings, start_minimized_to_tray: v })
              }
            />
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.globalShortcutTitle}</span>
              <span className="setting-row-desc">{t.globalShortcutDesc}</span>
            </div>
            <ToggleSwitch
              label={t.globalShortcutTitle}
              checked={settings.global_shortcut_enabled ?? false}
              onChange={(v) =>
                onSaveSettings({ ...settings, global_shortcut_enabled: v })
              }
            />
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.closeActionTitle}</span>
              <span className="setting-row-desc">{t.closeActionDesc}</span>
            </div>
            <div className="segmented">
              <button
                type="button"
                className={`seg-btn ${
                  (settings.close_action || "tray") === "tray" ? "active" : ""
                }`}
                onClick={() =>
                  onSaveSettings({ ...settings, close_action: "tray" })
                }
              >
                {t.closeActionTray}
              </button>
              <button
                type="button"
                className={`seg-btn ${
                  settings.close_action === "exit" ? "active" : ""
                }`}
                onClick={() =>
                  onSaveSettings({ ...settings, close_action: "exit" })
                }
              >
                {t.closeActionExit}
              </button>
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.fpsLimitTitle}</span>
              <span className="setting-row-desc">{t.fpsLimitDesc}</span>
            </div>
            <div className="segmented">
              {(
                [
                  { fps: 30, label: "30" },
                  { fps: 60, label: "60" },
                  { fps: 90, label: "90" },
                  { fps: 120, label: "120" },
                  { fps: 240, label: "240" },
                  { fps: 0, label: t.fpsLimitNative },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.fps}
                  type="button"
                  className={`seg-btn ${
                    (settings.animation_fps_limit ?? 120) === opt.fps
                      ? "active"
                      : ""
                  }`}
                  onClick={() =>
                    onSaveSettings({
                      ...settings,
                      animation_fps_limit: opt.fps,
                    })
                  }
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.gpuTitle}</span>
              <span className="setting-row-desc">{t.gpuDesc}</span>
              {gpuNeedsRestart && (
                <div
                  style={{
                    display: "flex",
                    alignItems: "center",
                    gap: 8,
                    marginTop: 6,
                    fontSize: 12,
                    color: "var(--accent)",
                  }}
                >
                  <span>{t.gpuRestartHint}</span>
                  <button
                    type="button"
                    className="btn sm primary"
                    onClick={() => {
                      void onFlushSettings()
                        .then(() => invoke("restart_app", { gpuPreference: preference }))
                        .catch((err) => onShowToast(fmt(t.toastSaveSettingsFailed, { err: String(err) })));
                    }}
                  >
                    <RotateCw size={12} /> {t.gpuRestartNowBtn}
                  </button>
                </div>
              )}
            </div>
            <div className="setting-row-ctrl">
              <select
                className="input"
                aria-label={t.gpuTitle}
                value={selectedGpu}
                onChange={(e) =>
                  onSaveSettings({ ...settings, gpu_preference: e.target.value })
                }
                style={{ maxWidth: "min(100%, 320px)", textOverflow: "ellipsis" }}
              >
                <option value="primary">{t.gpuPrimary}</option>
                {gpuAdapters.map((gpu, index) => {
                  const sameName = gpuAdapters.filter((item) => item.name === gpu.name);
                  const suffix = sameName.length > 1 ? ` · GPU ${index + 1}` : "";
                  const memory = gpu.vram_mb > 0 ? ` (${gpu.vram_mb} MB)` : "";
                  return (
                    <option key={gpu.id} value={gpu.id}>
                      {gpu.name}{suffix}{memory}
                    </option>
                  );
                })}
                <option value="system">{t.gpuSystem}</option>
              </select>
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.smtcTargetTitle}</span>
              <span className="setting-row-desc">{t.smtcTargetDesc}</span>
            </div>
            <div className="segmented">
              {(
                [
                  { id: "auto", label: t.smtcAuto },
                  { id: "qqmusic", label: t.smtcQQ },
                  { id: "cloudmusic", label: t.smtcNetEase },
                  { id: "applemusic", label: t.smtcApple },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  className={`seg-btn ${
                    (settings.preferred_player || "auto") === opt.id
                      ? "active"
                      : ""
                  }`}
                  onClick={() =>
                    onSaveSettings({ ...settings, preferred_player: opt.id })
                  }
                >
                  {opt.label}
                </button>
              ))}
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.forceSeekTitle}</span>
              <span className="setting-row-desc">{t.forceSeekDesc}</span>
            </div>
            <ToggleSwitch
              label={t.forceSeekTitle}
              checked={settings.force_smtc_seek}
              onChange={(force_smtc_seek) => onSaveSettings({ ...settings, force_smtc_seek })}
            />
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.lyricSourceTitle}</span>
              <span className="setting-row-desc">{t.lyricSourceDesc}</span>
            </div>
            <div className="segmented">
              <button
                type="button"
                className={`seg-btn ${
                  (settings.preferred_lyric_source || "netease") === "netease"
                    ? "active"
                    : ""
                }`}
                onClick={() =>
                  onSaveSettings({
                    ...settings,
                    preferred_lyric_source: "netease",
                  })
                }
              >
                {t.lyricSourceNetEase}
              </button>
              <button
                type="button"
                className={`seg-btn ${
                  settings.preferred_lyric_source === "qqmusic" ? "active" : ""
                }`}
                onClick={() =>
                  onSaveSettings({
                    ...settings,
                    preferred_lyric_source: "qqmusic",
                  })
                }
              >
                {t.lyricSourceQQ}
              </button>
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{offsetLabel}</span>
              <span className="setting-row-desc">{t.globalOffsetDesc}</span>
            </div>
            <div className="size-input-wrap">
              <input
                type="number"
                className="size-num-input"
                style={{ width: 84 }}
                step={50}
                key={offsetLabel}
                value={offsetDraft ?? offsetMs}
                onChange={(e) => setOffsetDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                  if (e.key === "Enter") e.currentTarget.blur();
                  if (e.key === "Escape") setOffsetDraft(null);
                }}
                onBlur={() => {
                  const value = Number(offsetDraft);
                  if (offsetDraft?.trim() && Number.isSafeInteger(value) && value !== offsetMs) {
                    onOffsetChange(value - offsetMs);
                  }
                  setOffsetDraft(null);
                }}
              />
              <span className="size-unit">ms</span>
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.resetLibraryTitle}</span>
              <span className="setting-row-desc">{t.resetLibraryDesc}</span>
            </div>
            <button type="button" className="btn sm" disabled={resettingLibrary} onClick={onResetLibrary}>
              {resettingLibrary ? "…" : t.resetLibraryBtn}
            </button>
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.coverCacheTitle}</span>
              <span className="setting-row-desc">
                {fmt(t.coverCacheDesc, {
                  count: coverCacheStats.file_count,
                  size: formatByteSize(coverCacheStats.total_bytes),
                })}
              </span>
            </div>
            <button
              type="button"
              className="btn sm"
              disabled={clearingCoverCache || coverCacheStats.file_count === 0}
              onClick={handleClearCoverCache}
            >
              {clearingCoverCache ? "…" : t.coverCacheClearBtn}
            </button>
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.autoRubyTitle}</span>
              <span className="setting-row-desc">{t.autoRubyDesc}</span>
            </div>
            <ToggleSwitch
              label={t.autoRubyTitle}
              checked={settings.auto_generate_ruby}
              onChange={(v) =>
                onSaveSettings({ ...settings, auto_generate_ruby: v })
              }
            />
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.autoRomajiTitle}</span>
              <span className="setting-row-desc">{t.autoRomajiDesc}</span>
            </div>
            <ToggleSwitch
              label={t.autoRomajiTitle}
              checked={settings.auto_generate_romaji}
              onChange={(v) =>
                onSaveSettings({ ...settings, auto_generate_romaji: v })
              }
            />
          </div>

          <div
            className="setting-row"
            style={{ flexDirection: "column", alignItems: "stretch", gap: 8 }}
          >
            <div className="setting-row-info">
              <span className="setting-row-title">{t.lyricsDirTitle}</span>
              <span className="setting-row-desc">{t.lyricsDirDesc}</span>
            </div>
            <div style={{ display: "flex", gap: 8 }}>
              <input
                className="input"
                value={directory}
                onChange={(e) => setDirectory(e.target.value)}
                onKeyDown={(e) => {
                  if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                  if (e.key === "Enter") applyDirectory(directory);
                  if (e.key === "Escape") setDirectory(settings.lyrics_dir);
                }}
              />
              <button className="btn" type="button" onClick={async () => {
                try {
                  const path = await open({ directory: true, defaultPath: settings.lyrics_dir });
                  if (typeof path === "string") setDirectory(path);
                } catch (e) {
                  onShowToast(String(e));
                }
              }}>…</button>
              <button className="btn" type="button"
                disabled={!directory.trim() || directory.trim() === settings.lyrics_dir}
                onClick={() => applyDirectory(directory)}>{t.saveAndReloadBtn}</button>
              <button
                className="btn"
                style={{ flexShrink: 0 }}
                onClick={() =>
                  invoke("open_path_in_explorer", { path: settings.lyrics_dir }).catch(e => onShowToast(String(e)))
                }
              >
                {t.openDirBtn}
              </button>
              <button
                className="btn"
                style={{ flexShrink: 0 }}
                title={t.searchLogTitle}
                onClick={() =>
                  invoke<string>("open_search_log")
                    .then((p) => onShowToast(fmt(t.toastOpenedLog, { path: p })))
                    .catch((e) =>
                      onShowToast(
                        fmt(t.toastOpenLogFailed, { err: String(e) }),
                      ),
                    )
                }
              >
                {t.searchLogBtn}
              </button>
            </div>
          </div>
        </div>
      </section>

      <div className="settings-footnote">
        <span>
          <strong style={{ color: "var(--text)", fontWeight: 600 }}>
            LrcStudio{appVersion ? ` v${appVersion}` : ""}
          </strong>
        </span>
        <span>
          {t.footnoteSmtcPrefix}
          {player?.smtc_sessions?.length
            ? player.smtc_sessions.join(" · ")
            : t.footnoteNoSmtc}
        </span>
      </div>
    </div>
  );
};
