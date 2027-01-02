import React, { useEffect, useMemo, useRef, useState } from "react";
import { Music2 } from "lucide-react";

import "./viewing.css";

import type { Messages } from "../shared/i18n";
import {
  buildRenderSegments,
  formatCssFontFamily,
} from "../shared/lyricRender";
import type {
  AppSettings,
  LoadedSong,
  PlayerSnapshot,
} from "../shared/types";
import {
  splitPlainChunk,
  type LiveClockRef,
  type SweepUnit,
} from "./viewing/springEngine";
import {
  useAmbientBackdrop,
  type BackdropMotion,
} from "./viewing/useAmbientBackdrop";
import { useLyricStage } from "./viewing/useLyricStage";
import { matchesPlayingTrack } from "./utils/playerHelpers";
import { useSeek } from "./viewing/useSeek";
import { lyricPosition } from "./viewing/seek";
import { PlaybackControls } from "./viewing/PlaybackControls";
import { ViewingControls } from "./viewing/ViewingControls";

export type { LiveClockRef };

interface ViewingModeProps {
  song: LoadedSong | null;
  player: PlayerSnapshot | null;
  settings: AppSettings;
  coverSrc: string;
  coverFailed: boolean;
  onCoverError: () => void;
  clockRef: React.MutableRefObject<LiveClockRef>;
  wakeRef?: React.MutableRefObject<(() => void) | null>;
  t: Messages;
  exiting?: boolean;
  showToast: (message: string) => void;
  onExitViewing: () => void;
  onToggleOverlayVisible: () => void;
}

function readBoolPref(key: string, fallback: boolean): boolean {
  try {
    const saved = window.localStorage.getItem(key);
    if (saved === "1" || saved === "true") return true;
    if (saved === "0" || saved === "false") return false;
  } catch {
    // ignore storage access errors
  }
  return fallback;
}

function writeBoolPref(key: string, val: boolean) {
  try {
    window.localStorage.setItem(key, val ? "1" : "0");
  } catch {
    // ignore storage access errors
  }
}

const EMPTY_LINES: LoadedSong["lines"] = [];

export const ViewingMode: React.FC<ViewingModeProps> = ({
  song,
  player,
  settings,
  coverSrc,
  coverFailed,
  onCoverError,
  clockRef,
  wakeRef,
  t,
  exiting = false,
  showToast,
  onExitViewing,
  onToggleOverlayVisible,
}) => {
  const overlay = settings.overlay;
  const [viewingShowLyrics, setViewingShowLyrics] = useState<boolean>(() =>
    readBoolPref("lrcstudio_vm_show_lyrics", true),
  );
  const activeSong =
    player?.connected && viewingShowLyrics && song && !song.meta.no_lyrics && song.lines.length
      ? song
      : null;
  const [outgoing, setOutgoing] = useState(activeSong);
  // Keep the last positioned rows mounted, frozen, only for the exit transition.
  useEffect(() => {
    if (activeSong) {
      setOutgoing(activeSong);
      return;
    }
    const timer = window.setTimeout(() => setOutgoing(null), 200);
    return () => window.clearTimeout(timer);
  }, [activeSong]);
  const displayed = activeSong ?? outgoing;
  const lines = displayed?.lines ?? EMPTY_LINES;
  const isNoLyrics =
    !activeSong && Boolean(player?.connected && (!viewingShowLyrics || song?.meta.no_lyrics || player?.connected));
  const fading = !activeSong && !!outgoing;

  const shellRef = useRef<HTMLDivElement | null>(null);
  const viewportRef = useRef<HTMLDivElement | null>(null);
  const bgCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const localWakeRef = useRef<(() => void) | null>(null);

  const [backdropMotion, setBackdropMotion] = useState<BackdropMotion>(() => {
    try {
      const saved = window.localStorage.getItem("lrcstudio_vm_bg_motion");
      if (saved === "calm" || saved === "lively" || saved === "reactive") {
        return saved;
      }
    } catch {
      // ignore storage access errors
    }
    return "lively";
  });
  const cycleBackdropMotion = () => {
    setBackdropMotion((prev) => {
      const next: BackdropMotion =
        prev === "lively" ? "reactive" : prev === "reactive" ? "calm" : "lively";
      try {
        window.localStorage.setItem("lrcstudio_vm_bg_motion", next);
      } catch {
        // ignore
      }
      return next;
    });
  };

  const { bgReady, renderBackdropFrame } = useAmbientBackdrop(
    bgCanvasRef,
    coverSrc,
    coverFailed,
    backdropMotion,
    settings.animation_fps_limit ?? 120,
  );
  const [coverPair, setCoverPair] = useState<{ cur: string; prev: string; seq: number }>({
    cur: coverSrc,
    prev: "",
    seq: 0,
  });
  if (coverSrc !== coverPair.cur) {
    setCoverPair({
      cur: coverSrc,
      prev: coverSrc && coverPair.cur ? coverPair.cur : "",
      seq: coverPair.seq + 1,
    });
  }
  useEffect(() => {
    if (!coverPair.prev) return;
    const timer = window.setTimeout(
      () => setCoverPair((p) => (p === coverPair ? { ...p, prev: "" } : p)),
      400,
    );
    return () => window.clearTimeout(timer);
  }, [coverPair]);

  // Direct DOM refs for progress bar & clock so animation loop causes ZERO React re-renders!
  const seek = useSeek(player, clockRef, localWakeRef, () => showToast(t.transportFailed));
  const { preview, slider } = seek;
  const canSeekLine = seek.enabled && activeSong && activeSong.meta.lyric_type !== "plain"
    && matchesPlayingTrack(player, activeSong.meta);
  const dProgFillRef = useRef<HTMLDivElement | null>(null);
  const dCurTimeRef = useRef<HTMLSpanElement | null>(null);
  const dRemTimeRef = useRef<HTMLSpanElement | null>(null);

  const [controlsOpen, setControlsOpen] = useState(false);

  // Viewing Mode's own visibility toggles — completely decoupled from Desktop Overlay settings
  const [viewingShowRuby, setViewingShowRuby] = useState<boolean>(() =>
    readBoolPref("lrcstudio_vm_show_ruby", overlay.show_ruby),
  );
  const [viewingShowRomaji, setViewingShowRomaji] = useState<boolean>(() =>
    readBoolPref("lrcstudio_vm_show_romaji", overlay.show_romaji),
  );
  const [viewingShowTranslation, setViewingShowTranslation] = useState<boolean>(
    () => readBoolPref("lrcstudio_vm_show_translation", overlay.show_translation),
  );
  const [blurEnabled, setBlurEnabled] = useState<boolean>(() =>
    readBoolPref("lrcstudio_vm_blur", true),
  );
  const [mainScale, setMainScale] = useState<number>(() => {
    try {
      const saved = Number(window.localStorage.getItem("lrcstudio_vm_main_scale"));
      if (Number.isFinite(saved) && saved >= 0.7 && saved <= 1.6) {
        return saved;
      }
    } catch {
      // ignore storage access errors
    }
    return 1.0;
  });

  const nudgeMainScale = (delta: number) => {
    setMainScale((prev) => {
      const next = Math.max(0.7, Math.min(1.6, Number((prev + delta).toFixed(2))));
      try {
        window.localStorage.setItem("lrcstudio_vm_main_scale", String(next));
      } catch {
        // ignore
      }
      return next;
    });
  };

  useEffect(() => {
    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      e.stopPropagation();
      nudgeMainScale(e.deltaY < 0 ? 0.05 : -0.05);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onExitViewing();
      }
    };
    window.addEventListener("wheel", onWheel, { passive: false, capture: true });
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("wheel", onWheel, { capture: true });
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [onExitViewing]);

  const [viewingTransSize, setViewingTransSize] = useState<number>(() => {
    try {
      const saved = Number(window.localStorage.getItem("lrcstudio_vm_trans_size"));
      if (Number.isFinite(saved) && saved >= 12 && saved <= 44) {
        return saved;
      }
    } catch {
      // ignore storage access errors
    }
    return overlay.translation_font_size ?? overlay.sub_font_size ?? 18;
  });

  const nudgeViewingTransSize = (delta: number) => {
    setViewingTransSize((prev) => {
      const next = Math.max(12, Math.min(44, prev + delta));
      try {
        window.localStorage.setItem("lrcstudio_vm_trans_size", String(next));
      } catch {
        // ignore
      }
      return next;
    });
  };

  const romaSize = overlay.romaji_font_size ?? 14;
  const mainFont = formatCssFontFamily(overlay.font_family);
  const rubyFont = formatCssFontFamily(overlay.ruby_font_family || overlay.font_family);
  const romaFont = formatCssFontFamily(overlay.romaji_font_family || overlay.font_family);
  const transFont = formatCssFontFamily(overlay.translation_font_family || overlay.font_family);

  // Precompute atomic per-character & <ruby> sweep units per lyric line
  const renderedLines = useMemo(() => {
    return lines.map((line) => {
      const segs = buildRenderSegments(line, viewingShowRuby);
      const units: SweepUnit[] = [];
      for (const seg of segs) {
        if (seg.kind === "plain") {
          for (const ch of seg.chunks) {
            units.push(...splitPlainChunk(ch));
          }
        } else {
          units.push({
            kind: "ruby",
            text: seg.ruby.base,
            reading: seg.reading,
            startMs: seg.startMs,
            endMs: seg.endMs,
            isVerbatim: seg.isVerbatim,
          });
        }
      }
      return { line, units };
    });
  }, [lines, viewingShowRuby]);

  const { lineRefs, onLineMouseEnter, onLineMouseLeave, onLinePeek, clearPeek } = useLyricStage({
    shellRef,
    viewportRef,
    bgCanvasRef,
    dProgFillRef,
    dCurTimeRef,
    dRemTimeRef,
    localWakeRef,
    wakeRef,
    clockRef,
    previewRef: preview,
    sliderRef: slider,
    renderBackdropFrame,
    backdropMotion,
    fpsLimit: settings.animation_fps_limit ?? 120,
    blurEnabled,
    lines,
    renderedLines,
    displayedFolderPath: displayed?.folder_path,
    fading,
    durationMs: player?.duration_ms,
    connected: Boolean(player?.connected),
    layoutDeps: [
      mainScale,
      viewingTransSize,
      romaSize,
      viewingShowRomaji,
      viewingShowTranslation,
      viewingShowRuby,
    ],
  });

  const titleText =
    player?.connected ? song?.meta.title || player.title || t.waitingPlayback : t.waitingPlayback;
  const artistText =
    player?.connected ? song?.meta.artist || player.artist || t.openPlayerHint : t.openPlayerHint;

  return (
    <div
      ref={shellRef}
      className={`vm-shell ${exiting ? "vm-exiting" : ""}`}
      style={{ "--vm-main-scale": mainScale } as React.CSSProperties}
    >
      {/* Dynamic Ambient Blurred Album Art Backdrop (Pre-baked 256x256 Canvas) */}
      <div className="vm-backdrop" aria-hidden="true">
        <div className="vm-bg-fallback" />
        <canvas
          ref={bgCanvasRef}
          width={256}
          height={256}
          className="vm-bg-canvas"
          style={{ opacity: bgReady ? 1 : 0 }}
        />
        <div className="vm-bg-scrim" />
      </div>

      <ViewingControls
        controlsOpen={controlsOpen}
        onToggleControlsOpen={() => setControlsOpen((v) => !v)}
        viewingShowLyrics={viewingShowLyrics}
        onToggleLyrics={() =>
          setViewingShowLyrics((v) => {
            const next = !v;
            writeBoolPref("lrcstudio_vm_show_lyrics", next);
            return next;
          })
        }
        viewingShowRuby={viewingShowRuby}
        onToggleRuby={() =>
          setViewingShowRuby((v) => {
            const next = !v;
            writeBoolPref("lrcstudio_vm_show_ruby", next);
            return next;
          })
        }
        viewingShowRomaji={viewingShowRomaji}
        onToggleRomaji={() =>
          setViewingShowRomaji((v) => {
            const next = !v;
            writeBoolPref("lrcstudio_vm_show_romaji", next);
            return next;
          })
        }
        viewingShowTranslation={viewingShowTranslation}
        onToggleTranslation={() =>
          setViewingShowTranslation((v) => {
            const next = !v;
            writeBoolPref("lrcstudio_vm_show_translation", next);
            return next;
          })
        }
        mainScale={mainScale}
        onNudgeMainScale={nudgeMainScale}
        onResetMainScale={() => {
          setMainScale(1.0);
          try {
            window.localStorage.setItem("lrcstudio_vm_main_scale", "1");
          } catch {
            // ignore
          }
        }}
        viewingTransSize={viewingTransSize}
        onNudgeViewingTransSize={nudgeViewingTransSize}
        onResetViewingTransSize={() => {
          setViewingTransSize(18);
          try {
            window.localStorage.setItem("lrcstudio_vm_trans_size", "18");
          } catch {
            // ignore
          }
        }}
        blurEnabled={blurEnabled}
        onToggleBlur={() =>
          setBlurEnabled((v) => {
            const next = !v;
            writeBoolPref("lrcstudio_vm_blur", next);
            return next;
          })
        }
        backdropMotion={backdropMotion}
        onCycleBackdropMotion={cycleBackdropMotion}
        overlayVisible={overlay.visible}
        onToggleOverlayVisible={onToggleOverlayVisible}
        onExitViewing={onExitViewing}
        t={t}
      />

      {/* Landscape Viewing Grid (centers cover + metadata horizontally when marked as no-lyrics) */}
      <div className={`vm-grid${isNoLyrics ? " vm-no-lyrics" : ""}`}>
        <div className="vm-left-col">
          <div className={`vm-cover-lg ${player && !player.is_playing ? "paused" : ""}`}>
            {coverPair.cur && !coverFailed ? (
              <>
                {coverPair.prev && (
                  <img
                    src={coverPair.prev}
                    alt=""
                    aria-hidden="true"
                    className="vm-cover-img vm-cover-prev"
                    referrerPolicy="no-referrer"
                  />
                )}
                <img
                  key={coverPair.seq}
                  src={coverPair.cur}
                  alt={t.albumCover}
                  className={`vm-cover-img${coverPair.prev ? " vm-cover-enter" : ""}`}
                  referrerPolicy="no-referrer"
                  onError={onCoverError}
                />
              </>
            ) : (
              <div className="vm-cover-placeholder">
                <Music2 size={56} opacity={0.45} />
              </div>
            )}
          </div>

          <div className="vm-desktop-meta">
            <div className="vm-title-lg" title={titleText}>
              {titleText}
            </div>
            <div className="vm-artist-lg" title={artistText}>
              {artistText}
            </div>
            <div className="vm-progress-wrap">
              <div
                ref={slider}
                className="vm-seek"
                role={seek.enabled ? "slider" : "progressbar"}
                tabIndex={seek.enabled ? 0 : undefined}
                aria-label={t.transportSeek}
                aria-valuemin={0}
                aria-valuemax={player?.connected ? player.duration_ms || 0 : 0}
                {...seek.handlers}
              >
                <div className="vm-prog-track">
                  <div ref={dProgFillRef} className="vm-prog-fill" />
                </div>
              </div>
              <div className="vm-prog-times">
                <span ref={dCurTimeRef}>00:00</span>
                {!player?.connected && <span className="vm-play-pill">{t.statusNoSmtc}</span>}
                <span ref={dRemTimeRef}>--:--</span>
              </div>
            </div>
            <PlaybackControls player={player} t={t} showToast={showToast} />
          </div>
        </div>

        {/* Apple Music 120fps Spring-Physics Lyric Stream (hidden when marked as no-lyrics) */}
        <div
          ref={viewportRef}
          className="vm-lyric-viewport"
          aria-hidden={isNoLyrics || fading}
          data-empty={!lines.length || undefined}
        >
          {renderedLines.length === 0 ? (
            !isNoLyrics && <div className="vm-empty">
              <Music2 size={42} opacity={0.45} />
              <div>{t.emptyLyricsTitle}</div>
            </div>
          ) : (
            renderedLines.map(({ line, units }, idx) => (
              <div
                key={`${line.index}-${line.start_ms}`}
                ref={(el) => {
                  lineRefs.current[idx] = el;
                }}
                className="vm-line"
                onMouseEnter={() => onLineMouseEnter(idx)}
                onMouseLeave={() => onLineMouseLeave(idx)}
                onClick={() => {
                  if (canSeekLine && player) {
                    clearPeek();
                    void seek.commit(lyricPosition(
                      line.start_ms, clockRef.current.effectiveOffsetMs, player.duration_ms,
                    ));
                    return;
                  }
                  onLinePeek(idx);
                }}
              >
                <div className="vm-main" style={{ fontFamily: mainFont }}>
                  {units.map((u, ui) => {
                    if (u.kind === "space") {
                      return (
                        <span key={ui} className="vm-space">
                          {" "}
                        </span>
                      );
                    }
                    if (u.kind === "ruby") {
                      return (
                        <span key={ui} className="vm-unit">
                          <ruby>
                            <span
                              className="vm-sweep"
                              data-sw-s={u.startMs}
                              data-sw-e={u.endMs}
                              data-sw-v={u.isVerbatim ? "1" : "0"}
                            >
                              {u.text}
                            </span>
                            <rt style={{ fontFamily: rubyFont }}>
                              <span
                                className="vm-rt-sweep"
                                data-sw-s={u.startMs}
                                data-sw-e={u.endMs}
                                data-sw-v={u.isVerbatim ? "1" : "0"}
                              >
                                {u.reading}
                              </span>
                            </rt>
                          </ruby>
                        </span>
                      );
                    }
                    return (
                      <span
                        key={ui}
                        className="vm-unit vm-sweep"
                        data-sw-s={u.startMs}
                        data-sw-e={u.endMs}
                        data-sw-v={u.isVerbatim ? "1" : "0"}
                      >
                        {u.text}
                      </span>
                    );
                  })}
                </div>

                {viewingShowRomaji && line.romaji && (
                  <div
                    className="vm-roma"
                    style={
                      {
                        "--vm-roma-base": `${romaSize}px`,
                        fontFamily: romaFont,
                      } as React.CSSProperties
                    }
                  >
                    {line.romaji}
                  </div>
                )}

                {viewingShowTranslation && line.translation && (
                  <div
                    className="vm-trans"
                    style={
                      {
                        "--vm-trans-base": `${viewingTransSize}px`,
                        fontFamily: transFont,
                      } as React.CSSProperties
                    }
                  >
                    {line.translation}
                  </div>
                )}
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
