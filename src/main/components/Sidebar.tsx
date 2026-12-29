import { showCoverInfo } from "../hooks/coverSelection";
import React, { useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  FileCode2,
  FolderOpen,
  Languages,
  LocateFixed,
  Music2,
  Play,
  Search,
  Settings,
} from "lucide-react";

import { fmt, type Messages } from "../../shared/i18n";
import { formatTimeClock } from "../../shared/lyricRender";
import type {
  AppSettings,
  LoadedSong,
  PlayerSnapshot,
  SongMeta,
} from "../../shared/types";

export type TabId = "lyrics" | "search" | "files" | "settings";

interface SidebarProps {
  tab: TabId;
  onSelectTab: (tab: TabId) => void;
  settings: AppSettings | null;
  player: PlayerSnapshot | null;
  song: LoadedSong | null;
  playingSong: LoadedSong | null;
  localSongs: SongMeta[];
  displayPosMs: number;
  progressPct: number;
  coverSrc: string;
  coverNote?: string;
  coverFailed: boolean;
  onCoverError: () => void;
  displayedSongOffset: number;
  pendingSongOffset: number | null;
  onSongOffsetChange: (delta: number) => void;
  activePlayerDisplayName: string;
  displayedGlobalOffset: number;
  pendingGlobalOffset: number | null;
  onGlobalOffsetChange: (delta: number) => void;
  playingLibRowRef: React.MutableRefObject<HTMLDivElement | null>;
  jumpFlash: boolean;
  canReturnToPlaying: boolean;
  onReturnToPlaying: () => void;
  onJumpToPlaying: () => void;
  onInspectLocalSong: (folderName: string) => void;
  onPlayLocalSong: (folderName: string) => void;
  t: Messages;
}

interface LibraryListProps {
  localSongs: SongMeta[];
  editingFolder: string | undefined;
  playingFolder: string | undefined;
  jumpFlash: boolean;
  playingLibRowRef: React.MutableRefObject<HTMLDivElement | null>;
  inspectRef: React.MutableRefObject<(folderName: string) => void>;
  playRef: React.MutableRefObject<(folderName: string) => void>;
  t: Messages;
}

const LibraryList = React.memo<LibraryListProps>(
  ({
    localSongs,
    editingFolder,
    playingFolder,
    jumpFlash,
    playingLibRowRef,
    inspectRef,
    playRef,
    t,
  }) => {
    if (localSongs.length === 0) {
      return (
        <div style={{ color: "var(--muted)", fontSize: 12, padding: 8 }}>
          {t.libraryEmpty}
        </div>
      );
    }

    return (
      <>
        {localSongs.map((item) => {
          const isEditingItem = editingFolder === item.folder_name;
          const isPlayingItem = playingFolder === item.folder_name;
          return (
            <div
              key={item.folder_name}
              ref={isPlayingItem ? playingLibRowRef : null}
              className={`lib-row ${isEditingItem ? "editing" : ""} ${
                isPlayingItem && jumpFlash ? "jump-flash" : ""
              }`}
            >
              <button
                type="button"
                className="lib-item"
                title={t.libraryEditTitle}
                onClick={() => inspectRef.current(item.folder_name)}
              >
                <div
                  className="lib-item-title"
                  title={
                    item.song_number != null
                      ? `#${String(item.song_number).padStart(5, "0")} ${item.title}`
                      : item.title
                  }
                >
                  {item.song_number != null && (
                    <span className="lib-num">
                      #{String(item.song_number).padStart(5, "0")}
                    </span>
                  )}
                  {item.title}
                </div>
                <div className="lib-item-sub">
                  <span
                    className="lib-item-artist"
                    title={item.artist || t.unknownArtist}
                  >
                    {item.artist || t.unknownArtist}
                  </span>
                  <span className="lib-item-type">
                    {item.no_lyrics
                      ? t.lyricTypeNoLyrics
                      : item.lyric_type === "verbatim"
                        ? t.lyricTypeVerbatim
                        : t.lyricTypeLine}
                  </span>
                </div>
              </button>
              <button
                type="button"
                className={`lib-play-btn ${isPlayingItem ? "playing" : ""}`}
                title={
                  isPlayingItem ? t.libraryPlayingTitle : t.libraryPlayTitle
                }
                onClick={(e) => {
                  e.stopPropagation();
                  playRef.current(item.folder_name);
                }}
              >
                <Play
                  size={12}
                  fill={isPlayingItem ? "currentColor" : "none"}
                />
              </button>
            </div>
          );
        })}
      </>
    );
  },
);

export const Sidebar: React.FC<SidebarProps> = ({
  tab,
  onSelectTab,
  settings,
  player,
  song,
  playingSong,
  localSongs,
  displayPosMs,
  progressPct,
  coverSrc,
  coverNote,
  coverFailed,
  onCoverError,
  displayedSongOffset,
  pendingSongOffset,
  onSongOffsetChange,
  activePlayerDisplayName,
  displayedGlobalOffset,
  pendingGlobalOffset,
  onGlobalOffsetChange,
  playingLibRowRef,
  jumpFlash,
  canReturnToPlaying,
  onReturnToPlaying,
  onJumpToPlaying,
  onInspectLocalSong,
  onPlayLocalSong,
  t,
}) => {
  const inspectRef = useRef(onInspectLocalSong);
  inspectRef.current = onInspectLocalSong;
  const playRef = useRef(onPlayLocalSong);
  playRef.current = onPlayLocalSong;
  return (
    <aside className="sidebar">
      <div
        className="brand-bar"
        data-tauri-drag-region
        onDoubleClick={() => getCurrentWindow().toggleMaximize().catch(() => {})}
      >
        <div className="brand-title" data-tauri-drag-region>
          <span className="brand-dot" />
          <span data-tauri-drag-region>LrcStudio</span>
        </div>
        <span className="badge info" data-tauri-drag-region>
          Rust + Tauri
        </span>
      </div>

      {/* Now Playing SMTC Panel */}
      <div className="now-playing">
        <div
          className={`np-header${canReturnToPlaying ? " clickable" : ""}`}
          title={canReturnToPlaying ? t.returnToPlayingBtn : undefined}
          onClick={() => canReturnToPlaying && onReturnToPlaying()}
        >
          <div className="np-cover">
            {coverSrc && !coverFailed ? (
              <img
                src={coverSrc}
                alt={t.albumCover}
                referrerPolicy="no-referrer"
                onLoad={event => showCoverInfo(event, coverNote)}
                onMouseEnter={event => showCoverInfo(event, coverNote)}
                onError={onCoverError}
              />
            ) : (
              <Music2 size={22} />
            )}
          </div>
          <div className="np-meta">
            <div className="np-title">
              {player?.connected && player.title
                ? player.title
                : t.waitingPlayback}
            </div>
            <div className="np-artist">
              {player?.connected && player.artist
                ? player.artist
                : t.openPlayerHint}
            </div>
            <div className="np-badges">
              <span className={`badge ${player?.connected ? "ok" : "warn"}`}>
                {player?.connected
                  ? player.is_playing
                    ? t.statusPlaying
                    : t.statusPaused
                  : t.statusNoSmtc}
              </span>
              {playingSong && (
                <span
                  className={`badge ${
                    playingSong.meta.lyric_type === "verbatim" ? "ok" : "info"
                  }`}
                >
                  {playingSong.meta.lyric_type === "verbatim"
                    ? t.lyricTypeVerbatim
                    : playingSong.meta.lyric_type === "line"
                      ? t.lyricTypeLine
                      : t.lyricTypePlain}
                </span>
              )}
            </div>
          </div>
        </div>

        <div className="progress-row">
          <div className="progress-bar-bg">
            <div
              className="progress-bar-fill"
              style={{ width: `${progressPct}%` }}
            />
          </div>
          <div className="progress-times">
            <span>{formatTimeClock(displayPosMs)}</span>
            <span>
              {player?.duration_ms
                ? formatTimeClock(player.duration_ms)
                : "--:--"}
            </span>
          </div>
        </div>

        {playingSong && (
          <div className="offset-row">
            <span className="offset-label-wrap">
              {fmt(t.offsetLabel, {
                offset:
                  displayedSongOffset >= 0
                    ? `+${displayedSongOffset}`
                    : displayedSongOffset,
              })}
              {pendingSongOffset !== null && (
                <span className="offset-pending-dot">· {t.offsetPendingHint}</span>
              )}
            </span>
            <div style={{ display: "flex", gap: 4, flexShrink: 0 }}>
              <button
                className="btn sm"
                onClick={() => onSongOffsetChange(-100)}
              >
                -100
              </button>
              <button
                className="btn sm"
                onClick={() => onSongOffsetChange(100)}
              >
                +100
              </button>
            </div>
          </div>
        )}

        {settings && (
          <div className="offset-row global-offset">
            <span className="offset-label-wrap">
              {fmt(t.playerGlobalOffsetLabel, {
                player: activePlayerDisplayName,
                offset:
                  displayedGlobalOffset >= 0
                    ? `+${displayedGlobalOffset}`
                    : displayedGlobalOffset,
              })}
              {pendingGlobalOffset !== null && (
                <span className="offset-pending-dot">· {t.offsetPendingHint}</span>
              )}
            </span>
            <div style={{ display: "flex", gap: 4, flexShrink: 0 }}>
              <button
                className="btn sm"
                onClick={() => onGlobalOffsetChange(-100)}
              >
                -100
              </button>
              <button
                className="btn sm"
                onClick={() => onGlobalOffsetChange(100)}
              >
                +100
              </button>
            </div>
          </div>
        )}

        {!player?.connected && (
          <div className="smtc-hint">
            {t.smtcHintPrefix} <b>{t.smtcHintBold}</b> {t.smtcHintSuffix}
          </div>
        )}
      </div>

      {/* Navigation */}
      <div className="nav-tabs">
        <button
          className={`nav-btn ${tab === "lyrics" ? "active" : ""}`}
          onClick={() => onSelectTab("lyrics")}
        >
          <Languages size={14} /> {t.navLyrics}
        </button>
        <button
          className={`nav-btn ${tab === "search" ? "active" : ""}`}
          onClick={() => onSelectTab("search")}
        >
          <Search size={14} /> {t.navSearch}
        </button>
        <button
          className={`nav-btn ${tab === "files" ? "active" : ""}`}
          onClick={() => onSelectTab("files")}
        >
          <FileCode2 size={14} /> {t.navFiles}
        </button>
        <button
          className={`nav-btn ${tab === "settings" ? "active" : ""}`}
          onClick={() => onSelectTab("settings")}
        >
          <Settings size={14} /> {t.navSettings}
        </button>
      </div>

      {/* Local Library */}
      <div className="library-section">
        <div className="section-header">
          <span>{fmt(t.libraryTitle, { count: localSongs.length })}</span>
          <div style={{ display: "flex", gap: 4 }}>
            <button
              type="button"
              className="btn sm"
              disabled={!playingSong && !canReturnToPlaying}
              title={canReturnToPlaying ? t.returnToPlayingBtn : t.jumpToPlayingTitle}
              onClick={onJumpToPlaying}
            >
              <LocateFixed size={12} />
            </button>
            <button
              type="button"
              className="btn sm"
              title={t.openLyricsRootTitle}
              onClick={() =>
                settings &&
                invoke("open_path_in_explorer", { path: settings.lyrics_dir })
              }
            >
              <FolderOpen size={12} />
            </button>
          </div>
        </div>
        <div className="library-list">
          <LibraryList
            localSongs={localSongs}
            editingFolder={song?.meta.folder_name}
            playingFolder={playingSong?.meta.folder_name}
            jumpFlash={jumpFlash}
            playingLibRowRef={playingLibRowRef}
            inspectRef={inspectRef}
            playRef={playRef}
            t={t}
          />
        </div>
      </div>
    </aside>
  );
};
