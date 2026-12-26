import React, { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

import { fmt, type Messages } from "../../shared/i18n";
import { formatCssFontFamily } from "../../shared/lyricRender";
import type { AppSettings, PlayerSnapshot } from "../../shared/types";

interface FontSizeControlProps {
  label?: string;
  value: number;
  min: number;
  max: number;
  unit?: string;
  inline?: boolean;
  inputTitle?: string;
  onCommit: (next: number) => void;
}

function FontSizeControl({
  label,
  value,
  min,
  max,
  unit = "px",
  inline = false,
  inputTitle,
  onCommit,
}: FontSizeControlProps) {
  const [draft, setDraft] = useState(String(value));

  useEffect(() => {
    setDraft(String(value));
  }, [value]);

  const commitDraft = () => {
    const parsed = Math.round(Number(draft));
    if (!Number.isFinite(parsed) || draft.trim() === "") {
      setDraft(String(value));
      return;
    }
    const clamped = Math.max(min, Math.min(max, parsed));
    setDraft(String(clamped));
    if (clamped !== value) {
      onCommit(clamped);
    }
  };

  const numBox = (
    <div className="size-input-wrap">
      <input
        type="number"
        className="size-num-input"
        min={min}
        max={max}
        value={draft}
        title={inputTitle ?? `${min}~${max}`}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            commitDraft();
            (e.currentTarget as HTMLInputElement).blur();
          } else if (e.key === "Escape") {
            setDraft(String(value));
            (e.currentTarget as HTMLInputElement).blur();
          }
        }}
        onBlur={commitDraft}
      />
      <span className="size-unit">{unit}</span>
    </div>
  );

  if (inline) {
    return (
      <div className="inline-size-ctrl">
        <input
          type="range"
          min={min}
          max={max}
          value={value}
          onChange={(e) => onCommit(Number(e.target.value))}
        />
        {numBox}
      </div>
    );
  }

  return (
    <div className="field">
      <div className="size-field-head">
        {label && <label>{label}</label>}
        {numBox}
      </div>
      <input
        type="range"
        min={min}
        max={max}
        value={value}
        onChange={(e) => onCommit(Number(e.target.value))}
      />
    </div>
  );
}

function ToggleSwitch({
  checked,
  onChange,
}: {
  checked: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <label className="switch">
      <input
        type="checkbox"
        checked={checked}
        onChange={(e) => onChange(e.target.checked)}
      />
      <span className="switch-track" />
    </label>
  );
}

interface FontPickerProps {
  label?: string;
  value: string;
  fonts: string[];
  t: Messages;
  onChange: (next: string) => void;
}

function FontPicker({ label, value, fonts, t, onChange }: FontPickerProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const wrapRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!open) return;
    const onDocClick = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onDocClick);
    return () => document.removeEventListener("mousedown", onDocClick);
  }, [open]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return fonts;
    return fonts.filter((f) => f.toLowerCase().includes(q));
  }, [fonts, query]);

  const primaryDisplay =
    value.split(",")[0].replace(/^['"]|['"]$/g, "").trim() || value;

  return (
    <div className="field font-picker" ref={wrapRef}>
      {label && <label>{label}</label>}
      <button
        type="button"
        className={`font-picker-trigger ${open ? "open" : ""}`}
        onClick={() => {
          setOpen((prev) => !prev);
          setQuery("");
        }}
      >
        <span
          className="font-picker-val"
          style={{ fontFamily: formatCssFontFamily(value) }}
        >
          {primaryDisplay}
        </span>
        <span style={{ fontSize: 10, color: "var(--muted)" }}>▼</span>
      </button>

      {open && (
        <div className="font-picker-popover">
          <input
            className="input"
            autoFocus
            placeholder={fmt(t.fontSearchPlaceholder, { count: fonts.length })}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && query.trim()) {
                const pick = filtered[0] ?? query.trim();
                onChange(pick);
                setOpen(false);
              } else if (e.key === "Escape") {
                setOpen(false);
              }
            }}
          />
          <div className="font-picker-list">
            {filtered.length === 0 ? (
              <button
                type="button"
                className="font-picker-option"
                onClick={() => {
                  if (query.trim()) onChange(query.trim());
                  setOpen(false);
                }}
              >
                {fmt(t.fontCustomApply, { query })}
              </button>
            ) : (
              filtered.map((f) => {
                const selected = primaryDisplay.toLowerCase() === f.toLowerCase();
                return (
                  <button
                    key={f}
                    type="button"
                    className={`font-picker-option ${selected ? "selected" : ""}`}
                    onClick={() => {
                      onChange(f);
                      setOpen(false);
                    }}
                  >
                    <span style={{ fontFamily: formatCssFontFamily(f) }}>{f}</span>
                    <span
                      style={{
                        fontFamily: formatCssFontFamily(f),
                        fontSize: 12,
                        color: "var(--muted)",
                      }}
                    >
                      {t.fontPreviewSample}
                    </span>
                  </button>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
}

interface SettingsTabProps {
  settings: AppSettings;
  player: PlayerSnapshot | null;
  systemFonts: string[];
  onSaveSettings: (next: AppSettings) => void;
  onSetUiScalePct: (pct: number) => void;
  onShowToast: (msg: string) => void;
  t: Messages;
}

export const SettingsTab: React.FC<SettingsTabProps> = ({
  settings,
  player,
  systemFonts,
  onSaveSettings,
  onSetUiScalePct,
  onShowToast,
  t,
}) => {
  return (
    <div className="settings-wrap tab-panel-anim">
      {/* Live Typography Preview Stage */}
      <div
        className="font-preview-box"
        style={{
          filter: `drop-shadow(0 0 2px ${settings.overlay.stroke_color}) drop-shadow(0 2px 5px ${settings.overlay.stroke_color})`,
        }}
      >
        <span className="preview-tag">{t.previewTag}</span>
        <div
          style={{
            fontSize: `${Math.min(settings.overlay.font_size, 44)}px`,
            fontFamily: formatCssFontFamily(settings.overlay.font_family),
            color: settings.overlay.active_color,
            fontWeight: 700,
            lineHeight: 1.5,
            display: "inline-block",
            marginTop: 8,
            rubyPosition: "over",
          }}
        >
          <ruby style={{ rubyPosition: "over", rubyAlign: "center" }}>
            沈
            {settings.overlay.show_ruby && (
              <rt
                style={{
                  fontSize: `${settings.overlay.ruby_font_size}px`,
                  fontFamily: formatCssFontFamily(settings.overlay.ruby_font_family),
                  color: settings.overlay.active_color,
                  lineHeight: 1.1,
                }}
              >
                しず
              </rt>
            )}
          </ruby>
          <span>むように</span>
          <ruby style={{ rubyPosition: "over", rubyAlign: "center" }}>
            溶
            {settings.overlay.show_ruby && (
              <rt
                style={{
                  fontSize: `${settings.overlay.ruby_font_size}px`,
                  fontFamily: formatCssFontFamily(settings.overlay.ruby_font_family),
                  color: settings.overlay.active_color,
                  lineHeight: 1.1,
                }}
              >
                と
              </rt>
            )}
          </ruby>
          <span>けてゆくように</span>
        </div>
        {settings.overlay.show_romaji && (
          <div
            style={{
              fontSize: `${settings.overlay.romaji_font_size}px`,
              fontFamily: formatCssFontFamily(settings.overlay.romaji_font_family),
              color: "rgba(226,232,240,0.92)",
            }}
          >
            shizumu you ni tokete yuku you ni
          </div>
        )}
        {settings.overlay.show_translation && (
          <div
            style={{
              fontSize: `${settings.overlay.translation_font_size}px`,
              fontFamily: formatCssFontFamily(settings.overlay.translation_font_family),
              color: "rgba(248,250,252,0.94)",
            }}
          >
            {t.previewTransSample}
          </div>
        )}
      </div>

      {/* Section 1: Overlay Content & Position */}
      <section className="settings-card">
        <div className="settings-card-head">
          <h3>{t.secOverlayTitle}</h3>
          <span>{t.secOverlaySub}</span>
        </div>

        <div className="toggle-grid">
          <div className="toggle-card">
            <div className="toggle-card-text">
              <span className="toggle-card-title">{t.toggleRubyTitle}</span>
              <span className="toggle-card-desc">{t.toggleRubyDesc}</span>
            </div>
            <ToggleSwitch
              checked={settings.overlay.show_ruby}
              onChange={(v) =>
                onSaveSettings({
                  ...settings,
                  overlay: { ...settings.overlay, show_ruby: v },
                })
              }
            />
          </div>
          <div className="toggle-card">
            <div className="toggle-card-text">
              <span className="toggle-card-title">{t.toggleRomajiTitle}</span>
              <span className="toggle-card-desc">{t.toggleRomajiDesc}</span>
            </div>
            <ToggleSwitch
              checked={settings.overlay.show_romaji}
              onChange={(v) =>
                onSaveSettings({
                  ...settings,
                  overlay: { ...settings.overlay, show_romaji: v },
                })
              }
            />
          </div>
          <div className="toggle-card">
            <div className="toggle-card-text">
              <span className="toggle-card-title">{t.toggleTransTitle}</span>
              <span className="toggle-card-desc">{t.toggleTransDesc}</span>
            </div>
            <ToggleSwitch
              checked={settings.overlay.show_translation}
              onChange={(v) =>
                onSaveSettings({
                  ...settings,
                  overlay: { ...settings.overlay, show_translation: v },
                })
              }
            />
          </div>
          <div className="toggle-card">
            <div className="toggle-card-text">
              <span className="toggle-card-title">{t.toggleDualTitle}</span>
              <span className="toggle-card-desc">{t.toggleDualDesc}</span>
            </div>
            <ToggleSwitch
              checked={settings.overlay.dual_line}
              onChange={(v) =>
                onSaveSettings({
                  ...settings,
                  overlay: { ...settings.overlay, dual_line: v },
                })
              }
            />
          </div>
        </div>

        <div className="setting-rows">
          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.posModeTitle}</span>
              <span className="setting-row-desc">{t.posModeDesc}</span>
            </div>
            <div className="segmented">
              {(
                [
                  ["bottom_center", t.posBottomCenter],
                  ["top_center", t.posTopCenter],
                  ["custom", t.posCustom],
                ] as const
              ).map(([mode, label]) => (
                <button
                  key={mode}
                  type="button"
                  className={`seg-btn ${
                    (settings.overlay.position_mode || "custom") === mode
                      ? "active"
                      : ""
                  }`}
                  onClick={() =>
                    onSaveSettings({
                      ...settings,
                      overlay: { ...settings.overlay, position_mode: mode },
                    })
                  }
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          {settings.overlay.position_mode !== "custom" && (
            <div className="setting-row">
              <div className="setting-row-info">
                <span className="setting-row-title">{t.edgeMarginTitle}</span>
                <span className="setting-row-desc">{t.edgeMarginDesc}</span>
              </div>
              <div className="setting-row-ctrl">
                <FontSizeControl
                  inline
                  min={0}
                  max={200}
                  inputTitle={fmt(t.sizeInputTitle, { min: 0, max: 200 })}
                  value={settings.overlay.bottom_margin ?? 8}
                  onCommit={(v) =>
                    onSaveSettings({
                      ...settings,
                      overlay: { ...settings.overlay, bottom_margin: v },
                    })
                  }
                />
              </div>
            </div>
          )}
        </div>
      </section>

      {/* Section 2: Unified Typography Table */}
      <section className="settings-card">
        <div className="settings-card-head">
          <h3>{t.secTypoTitle}</h3>
          <span>{t.secTypoSub}</span>
        </div>

        <div className="typo-list">
          <div className="typo-row">
            <span className="typo-label">{t.typoMain}</span>
            <FontPicker
              value={settings.overlay.font_family}
              fonts={systemFonts}
              t={t}
              onChange={(v) =>
                onSaveSettings({
                  ...settings,
                  overlay: { ...settings.overlay, font_family: v },
                })
              }
            />
            <FontSizeControl
              inline
              min={16}
              max={96}
              inputTitle={fmt(t.sizeInputTitle, { min: 16, max: 96 })}
              value={settings.overlay.font_size}
              onCommit={(v) =>
                onSaveSettings({
                  ...settings,
                  overlay: { ...settings.overlay, font_size: v },
                })
              }
            />
          </div>

          <div className="typo-row">
            <span className="typo-label">{t.typoRuby}</span>
            <FontPicker
              value={settings.overlay.ruby_font_family}
              fonts={systemFonts}
              t={t}
              onChange={(v) =>
                onSaveSettings({
                  ...settings,
                  overlay: { ...settings.overlay, ruby_font_family: v },
                })
              }
            />
            <FontSizeControl
              inline
              min={8}
              max={40}
              inputTitle={fmt(t.sizeInputTitle, { min: 8, max: 40 })}
              value={settings.overlay.ruby_font_size}
              onCommit={(v) =>
                onSaveSettings({
                  ...settings,
                  overlay: { ...settings.overlay, ruby_font_size: v },
                })
              }
            />
          </div>

          <div className="typo-row">
            <span className="typo-label">{t.typoRomaji}</span>
            <FontPicker
              value={settings.overlay.romaji_font_family}
              fonts={systemFonts}
              t={t}
              onChange={(v) =>
                onSaveSettings({
                  ...settings,
                  overlay: { ...settings.overlay, romaji_font_family: v },
                })
              }
            />
            <FontSizeControl
              inline
              min={10}
              max={48}
              inputTitle={fmt(t.sizeInputTitle, { min: 10, max: 48 })}
              value={settings.overlay.romaji_font_size}
              onCommit={(v) =>
                onSaveSettings({
                  ...settings,
                  overlay: { ...settings.overlay, romaji_font_size: v },
                })
              }
            />
          </div>

          <div className="typo-row">
            <span className="typo-label">{t.typoTrans}</span>
            <FontPicker
              value={settings.overlay.translation_font_family}
              fonts={systemFonts}
              t={t}
              onChange={(v) =>
                onSaveSettings({
                  ...settings,
                  overlay: {
                    ...settings.overlay,
                    translation_font_family: v,
                  },
                })
              }
            />
            <FontSizeControl
              inline
              min={10}
              max={52}
              inputTitle={fmt(t.sizeInputTitle, { min: 10, max: 52 })}
              value={settings.overlay.translation_font_size}
              onCommit={(v) =>
                onSaveSettings({
                  ...settings,
                  overlay: {
                    ...settings.overlay,
                    translation_font_size: v,
                    sub_font_size: v,
                  },
                })
              }
            />
          </div>

          <div className="typo-row">
            <span className="typo-label">{t.typoNext}</span>
            <span className="typo-muted-note">{t.followMainFont}</span>
            <FontSizeControl
              inline
              min={12}
              max={64}
              inputTitle={fmt(t.sizeInputTitle, { min: 12, max: 64 })}
              value={settings.overlay.next_line_font_size}
              onCommit={(v) =>
                onSaveSettings({
                  ...settings,
                  overlay: { ...settings.overlay, next_line_font_size: v },
                })
              }
            />
          </div>
        </div>
      </section>

      {/* Section 3: Color & Backdrop */}
      <section className="settings-card">
        <div className="settings-card-head">
          <h3>{t.secColorTitle}</h3>
          <span>{t.secColorSub}</span>
        </div>

        <div className="color-grid">
          <label className="color-swatch-card">
            <span
              className="color-swatch-dot"
              style={{ background: settings.overlay.active_color }}
            />
            <div className="color-swatch-meta">
              <span className="color-swatch-name">{t.colorActive}</span>
              <span className="color-swatch-hex">{settings.overlay.active_color}</span>
            </div>
            <input
              type="color"
              value={settings.overlay.active_color}
              onChange={(e) =>
                onSaveSettings({
                  ...settings,
                  overlay: { ...settings.overlay, active_color: e.target.value },
                })
              }
            />
          </label>

          <label className="color-swatch-card">
            <span
              className="color-swatch-dot"
              style={{ background: settings.overlay.inactive_color }}
            />
            <div className="color-swatch-meta">
              <span className="color-swatch-name">{t.colorInactive}</span>
              <span className="color-swatch-hex">{settings.overlay.inactive_color}</span>
            </div>
            <input
              type="color"
              value={settings.overlay.inactive_color}
              onChange={(e) =>
                onSaveSettings({
                  ...settings,
                  overlay: { ...settings.overlay, inactive_color: e.target.value },
                })
              }
            />
          </label>

          <label className="color-swatch-card">
            <span
              className="color-swatch-dot"
              style={{ background: settings.overlay.stroke_color }}
            />
            <div className="color-swatch-meta">
              <span className="color-swatch-name">{t.colorStroke}</span>
              <span className="color-swatch-hex">{settings.overlay.stroke_color}</span>
            </div>
            <input
              type="color"
              value={settings.overlay.stroke_color}
              onChange={(e) =>
                onSaveSettings({
                  ...settings,
                  overlay: { ...settings.overlay, stroke_color: e.target.value },
                })
              }
            />
          </label>
        </div>

        <div className="setting-rows">
          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.bgOpacityTitle}</span>
              <span className="setting-row-desc">{t.bgOpacityDesc}</span>
            </div>
            <div className="setting-row-ctrl">
              <FontSizeControl
                inline
                min={0}
                max={85}
                unit="%"
                inputTitle={fmt(t.sizeInputTitle, { min: 0, max: 85 })}
                value={Math.round(settings.overlay.bg_opacity * 100)}
                onCommit={(pct) =>
                  onSaveSettings({
                    ...settings,
                    overlay: { ...settings.overlay, bg_opacity: pct / 100 },
                  })
                }
              />
            </div>
          </div>
        </div>
      </section>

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
                  onClick={() => onSaveSettings({ ...settings, language: opt.id })}
                >
                  {opt.label}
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
                    (settings.preferred_player || "auto") === opt.id ? "active" : ""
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
              <span className="setting-row-title">{t.globalOffsetTitle}</span>
              <span className="setting-row-desc">{t.globalOffsetDesc}</span>
            </div>
            <div className="size-input-wrap">
              <input
                type="number"
                className="size-num-input"
                style={{ width: 84 }}
                step={50}
                value={settings.global_offset_ms}
                onChange={(e) =>
                  onSaveSettings({
                    ...settings,
                    global_offset_ms: Number(e.target.value) || 0,
                  })
                }
              />
              <span className="size-unit">ms</span>
            </div>
          </div>

          <div className="setting-row">
            <div className="setting-row-info">
              <span className="setting-row-title">{t.autoRubyTitle}</span>
              <span className="setting-row-desc">{t.autoRubyDesc}</span>
            </div>
            <ToggleSwitch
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
                value={settings.lyrics_dir}
                onChange={(e) =>
                  onSaveSettings({ ...settings, lyrics_dir: e.target.value })
                }
              />
              <button
                className="btn"
                style={{ flexShrink: 0 }}
                onClick={() =>
                  invoke("open_path_in_explorer", { path: settings.lyrics_dir })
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
                      onShowToast(fmt(t.toastOpenLogFailed, { err: String(e) })),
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
          {t.footnoteShortcutPrefix}
          <code>Ctrl + Shift + L</code>
          {t.footnoteShortcutSuffix}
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
