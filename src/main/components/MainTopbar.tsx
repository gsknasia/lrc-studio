import React from "react";
import { invokeAction } from "../invokeAction";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  AlertTriangle,
  ChevronLeft,
  ChevronRight,
  Eye,
  EyeOff,
  FolderOpen,
  Lock,
  Maximize2,
  Minus,
  Square,
  Unlock,
  X,
} from "lucide-react";

import type { Messages } from "../../shared/i18n";
import type { AppSettings, LoadedSong } from "../../shared/types";

interface MainTopbarProps {
  song: LoadedSong | null;
  settings: AppSettings | null;
  fetchStatus: string;
  topbarToolsOpen: boolean;
  topbarToolsRef: React.RefObject<HTMLDivElement | null>;
  onToggleTopbarTools: () => void;
  onSetUiScalePct: (pct: number) => void;
  onEnterViewingMode: () => void;
  t: Messages;
}

export const MainTopbar: React.FC<MainTopbarProps> = ({
  song,
  settings,
  fetchStatus,
  topbarToolsOpen,
  topbarToolsRef,
  onToggleTopbarTools,
  onSetUiScalePct,
  onEnterViewingMode,
  t,
}) => {
  return (
    <header
      className="topbar"
      data-tauri-drag-region
    >
      <div className="topbar-left" data-tauri-drag-region>
        <span className="topbar-title" data-tauri-drag-region>
          {song ? song.meta.title : t.noLyricsLoaded}
        </span>
        {song && <span className="badge info">{song.meta.source}</span>}
        {song?.meta.no_lyrics && (
          <span className="badge warn">{t.noLyricsBadge}</span>
        )}
        {song?.has_ruby_warnings && (
          <span className="badge err">
            <AlertTriangle size={11} /> {t.rubyNeedsFixBadge}
          </span>
        )}
        {fetchStatus === "loading" && (
          <span className="badge warn">{t.matchingBadge}</span>
        )}
        {!song && fetchStatus === "ambiguous" && (
          <span className="badge warn">{t.statusAmbiguousBadge}</span>
        )}
        {!song && fetchStatus === "rate_limited" && (
          <span className="badge err">{t.statusRateLimitedBadge}</span>
        )}
        {!song && fetchStatus === "network_error" && (
          <span className="badge err">{t.statusNetworkErrorBadge}</span>
        )}
      </div>

      <div className="topbar-actions">
        {/* Collapsible floating toolbar anchor (opens as a sleek glass overlay to the left of [<]) */}
        <div ref={topbarToolsRef} className="topbar-tools-anchor">
          <div
            inert={!topbarToolsOpen}
            className={`topbar-floating-drawer ${topbarToolsOpen ? "open" : ""}`}
          >
            {song && (
              <button
                type="button"
                className="topbar-icon-btn"
                title={t.openSongFolderTitle}
                onClick={() =>
                  invokeAction("open_path_in_explorer", { path: song.folder_path })
                }
              >
                <FolderOpen size={14} />
              </button>
            )}
            {settings && (
              <>
                <div className="pill-group" title={t.uiZoomTooltip}>
                  <button
                    type="button"
                    className="btn"
                    onClick={() =>
                      onSetUiScalePct(
                        Math.round((settings.ui_scale || 1) * 100) - 10,
                      )
                    }
                  >
                    A-
                  </button>
                  <button
                    type="button"
                    className="btn"
                    style={{ minWidth: 40, justifyContent: "center" }}
                    title={t.uiZoomResetTooltip}
                    onClick={() => onSetUiScalePct(100)}
                  >
                    {Math.round((settings.ui_scale || 1) * 100)}%
                  </button>
                  <button
                    type="button"
                    className="btn"
                    onClick={() =>
                      onSetUiScalePct(
                        Math.round((settings.ui_scale || 1) * 100) + 10,
                      )
                    }
                  >
                    A+
                  </button>
                </div>

                <button
                  type="button"
                  className={`topbar-icon-btn ${settings.overlay.visible ? "active" : ""}`}
                  title={`${t.overlayBtn} — ${t.overlayToggleTitle}`}
                  onClick={() => invokeAction("toggle_overlay_visible")}
                >
                  {settings.overlay.visible ? (
                    <Eye size={14} />
                  ) : (
                    <EyeOff size={14} />
                  )}
                </button>
                <button
                  type="button"
                  className={`topbar-icon-btn ${settings.overlay.locked ? "active" : ""}`}
                  title={`${settings.overlay.locked ? t.lockedBtn : t.lockBtn} — ${t.overlayLockTitle}`}
                  onClick={() => invokeAction("toggle_overlay_lock")}
                >
                  {settings.overlay.locked ? (
                    <Lock size={14} />
                  ) : (
                    <Unlock size={14} />
                  )}
                </button>
              </>
            )}
          </div>

          <button
            type="button"
            className={`topbar-icon-btn ${topbarToolsOpen ? "active" : ""}`}
            title={topbarToolsOpen ? t.hidePreviewBtn : t.navSettings}
            onClick={onToggleTopbarTools}
          >
            {topbarToolsOpen ? (
              <ChevronRight size={15} />
            ) : (
              <ChevronLeft size={15} />
            )}
          </button>
        </div>

        {/* Always-visible compact icon button for Viewing Mode */}
        {settings && (
          <button
            type="button"
            className="topbar-icon-btn accent"
            title={t.switchToViewingBtn}
            onClick={onEnterViewingMode}
          >
            <Maximize2 size={14} />
          </button>
        )}

        <div className="win-controls">
          <button
            type="button"
            className="win-ctrl-btn"
            onClick={() => getCurrentWindow().minimize().catch(() => {})}
            aria-label="Minimize"
          >
            <Minus size={14} />
          </button>
          <button
            type="button"
            className="win-ctrl-btn"
            onClick={() => getCurrentWindow().toggleMaximize().catch(() => {})}
            aria-label="Maximize"
          >
            <Square size={11} />
          </button>
          <button
            type="button"
            className="win-ctrl-btn close"
            onClick={() => getCurrentWindow().close().catch(() => {})}
            aria-label="Close"
          >
            <X size={14} />
          </button>
        </div>
      </div>
    </header>
  );
};
