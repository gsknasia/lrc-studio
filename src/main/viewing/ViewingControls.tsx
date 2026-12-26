import React from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  ChevronLeft,
  ChevronRight,
  Eye,
  EyeOff,
  Minimize2,
  Minus,
  Square,
  X,
} from "lucide-react";

import type { Messages } from "../../shared/i18n";

interface ViewingControlsProps {
  controlsOpen: boolean;
  onToggleControlsOpen: () => void;
  viewingShowRuby: boolean;
  onToggleRuby: () => void;
  viewingShowRomaji: boolean;
  onToggleRomaji: () => void;
  viewingShowTranslation: boolean;
  onToggleTranslation: () => void;
  mainScale: number;
  onNudgeMainScale: (delta: number) => void;
  onResetMainScale: () => void;
  viewingTransSize: number;
  onNudgeViewingTransSize: (delta: number) => void;
  onResetViewingTransSize: () => void;
  blurEnabled: boolean;
  onToggleBlur: () => void;
  overlayVisible: boolean;
  onToggleOverlayVisible: () => void;
  onExitViewing: () => void;
  t: Messages;
}

export const ViewingControls: React.FC<ViewingControlsProps> = ({
  controlsOpen,
  onToggleControlsOpen,
  viewingShowRuby,
  onToggleRuby,
  viewingShowRomaji,
  onToggleRomaji,
  viewingShowTranslation,
  onToggleTranslation,
  mainScale,
  onNudgeMainScale,
  onResetMainScale,
  viewingTransSize,
  onNudgeViewingTransSize,
  onResetViewingTransSize,
  blurEnabled,
  onToggleBlur,
  overlayVisible,
  onToggleOverlayVisible,
  onExitViewing,
  t,
}) => {
  return (
    <>
      {/* Frameless Top Drag & Double-Click Maximize Strip */}
      <div
        className="vm-drag-strip"
        data-tauri-drag-region
        onDoubleClick={() => getCurrentWindow().toggleMaximize().catch(() => {})}
      />

      {/* Collapsible Top-Right Bar: single frosted glass capsule (replaces 13 separate blur surfaces) */}
      <div className={`vm-corner-bar ${controlsOpen ? "open" : ""}`}>
        <div className={`vm-corner-drawer ${controlsOpen ? "open" : ""}`}>
          <button
            type="button"
            className={`vm-glass-btn ${viewingShowRuby ? "active" : ""}`}
            onClick={onToggleRuby}
          >
            {t.overlayRuby}
          </button>
          <button
            type="button"
            className={`vm-glass-btn ${viewingShowRomaji ? "active" : ""}`}
            onClick={onToggleRomaji}
          >
            {t.overlayRomaji}
          </button>
          <button
            type="button"
            className={`vm-glass-btn ${viewingShowTranslation ? "active" : ""}`}
            onClick={onToggleTranslation}
          >
            {t.overlayTrans}
          </button>
          <div className="vm-size-pill" title={t.viewingMainSizeTitle}>
            <button
              type="button"
              className="vm-size-btn"
              onClick={() => onNudgeMainScale(-0.1)}
            >
              {t.viewingMainLabel}-
            </button>
            <button
              type="button"
              className="vm-size-val vm-size-reset"
              title={t.uiZoomResetTooltip}
              onClick={onResetMainScale}
            >
              {Math.round(mainScale * 100)}%
            </button>
            <button
              type="button"
              className="vm-size-btn"
              onClick={() => onNudgeMainScale(0.1)}
            >
              {t.viewingMainLabel}+
            </button>
          </div>
          <div className="vm-size-pill" title={t.viewingTransSizeTitle}>
            <button
              type="button"
              className="vm-size-btn"
              onClick={() => onNudgeViewingTransSize(-2)}
            >
              {t.overlayTrans}-
            </button>
            <button
              type="button"
              className="vm-size-val vm-size-reset"
              title={t.uiZoomResetTooltip}
              onClick={onResetViewingTransSize}
            >
              {viewingTransSize}
            </button>
            <button
              type="button"
              className="vm-size-btn"
              onClick={() => onNudgeViewingTransSize(2)}
            >
              {t.overlayTrans}+
            </button>
          </div>
          <button
            type="button"
            className={`vm-glass-btn ${blurEnabled ? "active" : ""}`}
            onClick={onToggleBlur}
          >
            {t.viewingBlurBtn}
          </button>
          <button
            type="button"
            className={`vm-glass-btn ${overlayVisible ? "active" : ""}`}
            title={t.overlayToggleTitle}
            onClick={onToggleOverlayVisible}
          >
            {overlayVisible ? <Eye size={13} /> : <EyeOff size={13} />}
          </button>
        </div>
        <button
          type="button"
          className={`vm-icon-btn ${controlsOpen ? "active" : ""}`}
          title={controlsOpen ? t.hidePreviewBtn : t.navSettings}
          onClick={onToggleControlsOpen}
        >
          {controlsOpen ? <ChevronRight size={15} /> : <ChevronLeft size={15} />}
        </button>
        <button
          type="button"
          className="vm-icon-btn"
          title={t.switchToEditBtn}
          onClick={onExitViewing}
        >
          <Minimize2 size={14} />
        </button>
        <span className="vm-bar-sep" aria-hidden="true" />
        <button
          type="button"
          className="vm-icon-btn"
          onClick={() => getCurrentWindow().minimize().catch(() => {})}
          aria-label="Minimize"
        >
          <Minus size={14} />
        </button>
        <button
          type="button"
          className="vm-icon-btn"
          onClick={() => getCurrentWindow().toggleMaximize().catch(() => {})}
          aria-label="Maximize"
        >
          <Square size={11} />
        </button>
        <button
          type="button"
          className="vm-icon-btn close"
          onClick={() => getCurrentWindow().close().catch(() => {})}
          aria-label="Close"
        >
          <X size={15} />
        </button>
      </div>
    </>
  );
};
