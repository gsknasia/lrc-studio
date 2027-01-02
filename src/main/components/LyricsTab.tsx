import { ActionButton } from "./controls/ActionButton";
import React, { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  Ban,
  FileCode2,
  Music2,
  RefreshCw,
  Search,
  Sparkles,
  Upload,
} from "lucide-react";

import type { Messages } from "../../shared/i18n";
import { buildRenderSegments, formatTimeClock } from "../../shared/lyricRender";
import type { LoadedSong, PlayerSnapshot, RubySpan } from "../../shared/types";
import type { TabId } from "./Sidebar";

export interface EditingRubyState {
  folderPath: string;
  lineText: string;
  lineIndex: number;
  ruby: RubySpan;
  newReading: string;
  saveGlobal: boolean;
}

interface LyricsTabProps {
  song: LoadedSong | null;
  player: PlayerSnapshot | null;
  activeIdx: number;
  activeRowRef: React.MutableRefObject<HTMLDivElement | null>;
  onSelectTab: (tab: TabId) => void;
  onRegenerateRuby: (forceJapanese: boolean) => void;
  onRegenerateRomaji: () => void;
  onExportTransTemplate: () => void;
  onToggleNoLyrics: (next: boolean) => void;
  onFixMismatchLine: (lineIndex: number) => void;
  onEditRuby: (state: EditingRubyState) => void;
  t: Messages;
}

export const LyricsTab: React.FC<LyricsTabProps> = ({
  song,
  player,
  activeIdx,
  activeRowRef,
  onSelectTab,
  onRegenerateRuby,
  onRegenerateRomaji,
  onExportTransTemplate,
  onToggleNoLyrics,
  onFixMismatchLine,
  onEditRuby,
  t,
}) => {
  const listRef = useRef<HTMLDivElement | null>(null);
  const lastSongPathRef = useRef<string>("");
  const [pillRect, setPillRect] = useState<{
    top: number;
    height: number;
    visible: boolean;
    instant: boolean;
  }>({ top: 0, height: 0, visible: false, instant: true });

  useLayoutEffect(() => {
    const songChanged = lastSongPathRef.current !== (song?.folder_path ?? "");
    lastSongPathRef.current = song?.folder_path ?? "";

    const updatePill = (forceInstant: boolean) => {
      const listEl = listRef.current;
      const rowEl = activeRowRef.current;
      if (!listEl || !rowEl || activeIdx < 0) {
        setPillRect((prev) =>
          prev.visible ? { ...prev, visible: false, instant: false } : prev,
        );
        return;
      }
      const nextTop = rowEl.offsetTop;
      const nextHeight = rowEl.offsetHeight;
      setPillRect((prev) => {
        const shouldSnap = forceInstant || !prev.visible;
        if (
          prev.visible &&
          prev.top === nextTop &&
          prev.height === nextHeight &&
          prev.instant === shouldSnap
        ) {
          return prev;
        }
        return {
          top: nextTop,
          height: nextHeight,
          visible: true,
          instant: shouldSnap,
        };
      });
    };

    updatePill(songChanged);
    const listEl = listRef.current;
    if (!listEl) return;
    const ro = new ResizeObserver(() => updatePill(true));
    ro.observe(listEl);
    return () => ro.disconnect();
  }, [activeIdx, song?.folder_path, song?.lines.length, activeRowRef]);

  // Also refresh pill geometry when window resizes
  useEffect(() => {
    const onResize = () => {
      const rowEl = activeRowRef.current;
      if (!rowEl || activeIdx < 0) return;
      setPillRect({
        top: rowEl.offsetTop,
        height: rowEl.offsetHeight,
        visible: true,
        instant: true,
      });
    };
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, [activeIdx, activeRowRef]);

  // Precompute ruby/plain render segments once per loaded song (avoids recomputing on every active line change!)
  const precomputedSegments = useMemo(
    () => (song?.lines ?? []).map((line) => buildRenderSegments(line, true)),
    [song],
  );

  if (!song) {
    return (
      <div className="empty-state tab-panel-anim">
        <Music2 size={40} opacity={0.5} />
        <h3>{t.emptyLyricsTitle}</h3>
        <p style={{ maxWidth: 440, lineHeight: 1.6 }}>{t.emptyLyricsDesc}</p>
        <div style={{ display: "flex", gap: 8, marginTop: 8, flexWrap: "wrap", justifyContent: "center" }}>
          <button className="btn primary" onClick={() => onSelectTab("search")}>
            <Search size={14} /> {t.manualSearchBtn}
          </button>
          <button className="btn" onClick={() => onSelectTab("files")}>
            <Upload size={14} /> {t.importLocalLrcBtn}
          </button>
          {player?.connected && player.title && (
            <button className="btn" onClick={() => onToggleNoLyrics(true)}>
              <Ban size={14} /> {t.markNoLyricsBtn}
            </button>
          )}
        </div>
      </div>
    );
  }

  return (
    <div className="tab-panel-anim">
      <div className="lyric-subbar">
        <span style={{ color: "var(--muted)", fontSize: 12 }}>
          {t.lyricSubbarHint}
        </span>
        <div className="pill-group">
          <ActionButton
            icon={Ban}
            label={song.meta.no_lyrics ? t.unmarkNoLyricsBtn : t.markNoLyricsBtn}
            aria-pressed={song.meta.no_lyrics}
            onClick={() => onToggleNoLyrics(!song.meta.no_lyrics)}
          />
          <ActionButton icon={Sparkles} label={t.refreshRubyBtn} onClick={() => onRegenerateRuby(false)} />
          <ActionButton icon={RefreshCw} label={t.syncRomajiBtn} onClick={onRegenerateRomaji} />
          <ActionButton icon={FileCode2} label={t.aiTemplateBtn} className="primary" onClick={onExportTransTemplate} />
        </div>
      </div>

      {song.has_ruby_warnings && (
        <div className="warning-banner">
          <span>
            <AlertTriangle
              size={14}
              style={{ verticalAlign: "middle", marginRight: 6 }}
            />
            {t.rubyWarningText}
          </span>
          <button className="btn sm" onClick={() => onRegenerateRuby(false)}>
            {t.regenerateAllRubyBtn}
          </button>
        </div>
      )}

      <div
        key={song.folder_path}
        ref={listRef}
        className="lyric-list lyric-list-fade"
      >
        <div
          className={`lyric-active-pill ${pillRect.visible ? "visible" : ""} ${
            pillRect.instant ? "instant" : ""
          }`}
          style={{
            transform: `translate3d(0, ${pillRect.top}px, 0)`,
            height: `${pillRect.height}px`,
          }}
          aria-hidden="true"
        />
        {song.lines.map((line, i) => {
          const isActive = i === activeIdx;
          const isMismatch = line.ruby_status.status === "mismatch";
          const segments = precomputedSegments[i] ?? [];

          return (
            <div
              key={`${line.index}-${line.start_ms}`}
              ref={isActive ? activeRowRef : null}
              className={`lyric-row ${isActive ? "active" : ""} ${
                isMismatch ? "mismatch" : ""
              }`}
            >
              <div className="lyric-ts">{formatTimeClock(line.start_ms)}</div>
              <div className="lyric-body">
                <div className="lyric-orig">
                  {segments.map((seg, si) => {
                    if (seg.kind === "plain") {
                      return (
                        <span key={si}>
                          {seg.chunks.map((c) => c.text).join("")}
                        </span>
                      );
                    }
                    const edit = () => onEditRuby({
                      folderPath: song.folder_path,
                      lineText: line.text,
                      lineIndex: line.index,
                      ruby: seg.ruby,
                      newReading: seg.reading,
                      saveGlobal: false,
                    });
                    return (
                      <ruby
                        key={si}
                        className="studio-ruby"
                        role="button"
                        tabIndex={0}
                        title={t.clickToEditRubyTitle}
                        aria-label={`${seg.ruby.base} (${seg.reading}) · ${t.clickToEditRubyTitle}`}
                        onClick={edit}
                        onKeyDown={(e) => {
                          if (!e.nativeEvent.isComposing && (e.key === "Enter" || e.key === " ")) {
                            e.preventDefault();
                            edit();
                          }
                        }}
                      >
                        {seg.ruby.base}
                        <rt className="studio-rt">{seg.reading}</rt>
                      </ruby>
                    );
                  })}
                </div>

                {line.romaji && <div className="studio-roma">{line.romaji}</div>}
                {line.translation && (
                  <div className="studio-trans">{line.translation}</div>
                )}

                {line.ruby_status.status === "mismatch" && (
                  <div className="mismatch-detail">
                    <div>
                      <div>
                        <b>{t.mismatchIntercepted}</b> — {t.mismatchExpected}
                        {line.ruby_status.expected}
                      </div>
                      <div>
                        {t.mismatchActual}
                        {line.ruby_status.actual}
                      </div>
                    </div>
                    <button
                      className="btn sm"
                      onClick={() => onFixMismatchLine(line.index)}
                    >
                      {t.fixLineRubyBtn}
                    </button>
                  </div>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
};
