import React from "react";

import { fmt, type Messages } from "../../../shared/i18n";
import { formatCssFontFamily } from "../../../shared/lyricRender";
import type { AppSettings } from "../../../shared/types";
import {
  FontPicker,
  FontSizeControl,
  ToggleSwitch,
} from "../controls/SettingControls";

interface OverlayAppearanceSectionsProps {
  settings: AppSettings;
  systemFonts: string[];
  onSaveSettings: (next: AppSettings) => void;
  t: Messages;
}

export const OverlayAppearanceSections: React.FC<
  OverlayAppearanceSectionsProps
> = ({ settings, systemFonts, onSaveSettings, t }) => {
  return (
    <>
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
                  fontFamily: formatCssFontFamily(
                    settings.overlay.ruby_font_family,
                  ),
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
                  fontFamily: formatCssFontFamily(
                    settings.overlay.ruby_font_family,
                  ),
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
              fontFamily: formatCssFontFamily(
                settings.overlay.romaji_font_family,
              ),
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
              fontFamily: formatCssFontFamily(
                settings.overlay.translation_font_family,
              ),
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
              label={t.toggleRubyTitle}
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
              label={t.toggleRomajiTitle}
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
              label={t.toggleTransTitle}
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
              label={t.toggleDualTitle}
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
              <span className="color-swatch-hex">
                {settings.overlay.active_color}
              </span>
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
              <span className="color-swatch-hex">
                {settings.overlay.inactive_color}
              </span>
            </div>
            <input
              type="color"
              value={settings.overlay.inactive_color}
              onChange={(e) =>
                onSaveSettings({
                  ...settings,
                  overlay: {
                    ...settings.overlay,
                    inactive_color: e.target.value,
                  },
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
              <span className="color-swatch-hex">
                {settings.overlay.stroke_color}
              </span>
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
    </>
  );
};
