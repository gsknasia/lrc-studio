import { coverSource } from "./hooks/coverSelection";
import { playbackPosition } from "../shared/player";
import { useLayoutEffect, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

import { fmt } from "../shared/i18n";
import { findActiveLineIndex } from "../shared/lyricRender";
import { FilesTab } from "./components/FilesTab";
import { LyricsTab } from "./components/LyricsTab";
import { MainTopbar } from "./components/MainTopbar";
import { RubyEditModal } from "./components/RubyEditModal";
import { SearchTab } from "./components/SearchTab";
import { SettingsTab } from "./components/SettingsTab";
import { Sidebar, type TabId } from "./components/Sidebar";
import { useCoverArt } from "./hooks/useCoverArt";
import { ViewingMode } from "./ViewingMode";
import { useAppSettings } from "./hooks/useAppSettings";
import { usePlayerSync } from "./hooks/usePlayerSync";
import { useCalibration } from "./hooks/useCalibration";
import { useLyricsEditor } from "./hooks/useLyricsEditor";
import { useLyricsImport } from "./hooks/useLyricsImport";
import { useLyricsSearch } from "./hooks/useLyricsSearch";

export default function App() {
  const [viewMode, setViewMode] = useState<"edit" | "viewing">("edit");
  const [modeTransition, setModeTransition] = useState<
    "idle" | "exiting-edit" | "exiting-viewing" | "switching-zoom"
  >("idle");
  const viewModeRef = useRef<"edit" | "viewing">("edit");
  useEffect(() => {
    viewModeRef.current = viewMode;
  }, [viewMode]);

  const transitionLock = useRef(false);
  useEffect(() => {
    // Reloading WebView2 mounts the editor even if the old renderer died in viewing mode.
    void invoke("set_main_window_zoom_override", { zoom: null }).catch(console.error);
  }, []);
  const switchMode = async (target: "edit" | "viewing") => {
    if (transitionLock.current || viewModeRef.current === target) return;
    transitionLock.current = true;
    const entering = target === "viewing";
    try {
      setModeTransition(entering ? "exiting-edit" : "exiting-viewing");
      await new Promise(resolve => window.setTimeout(resolve, entering ? 155 : 185));
      setModeTransition("switching-zoom");
      await invoke("set_main_window_zoom_override", { zoom: entering ? 1 : null });
      await new Promise(resolve => window.setTimeout(resolve, 45));
      if (!entering) {
        const c = clockRef.current;
        setDisplayPosMs(Math.round(playbackPosition(c, performance.now()) + c.effectiveOffsetMs));
      }
      viewModeRef.current = target;
      setViewMode(target);
    } catch (error) {
      showToast(String(error));
    } finally {
      transitionLock.current = false;
      setModeTransition("idle");
    }
  };
  const handleEnterViewingMode = () => switchMode("viewing");
  const handleExitViewingMode = () => switchMode("edit");

  const [tab, setTab] = useState<TabId>("lyrics");
  const [topbarToolsOpen, setTopbarToolsOpen] = useState(false);
  const topbarToolsRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    if (!topbarToolsOpen) return;
    const onDocDown = (e: MouseEvent) => {
      if (
        topbarToolsRef.current &&
        !topbarToolsRef.current.contains(e.target as Node)
      ) {
        setTopbarToolsOpen(false);
      }
    };
    window.addEventListener("mousedown", onDocDown);
    return () => window.removeEventListener("mousedown", onDocDown);
  }, [topbarToolsOpen]);

  const [toast, setToast] = useState<string | null>(null);

  const contentScrollRef = useRef<HTMLDivElement | null>(null);
  const activeRowRef = useRef<HTMLDivElement | null>(null);
  const playingLibRowRef = useRef<HTMLDivElement | null>(null);
  const toastTimer = useRef<number | null>(null);
  const flashTimer = useRef<number | null>(null);
  const [jumpFlash, setJumpFlash] = useState(false);

  const showToast = (msg: string) => {
    setToast(msg);
    if (toastTimer.current) window.clearTimeout(toastTimer.current);
    toastTimer.current = window.setTimeout(() => setToast(null), 3200);
  };

  useEffect(() => {
    const failed = (event: Event) => showToast((event as CustomEvent<string>).detail);
    window.addEventListener("studio-action-failed", failed);
    return () => {
      window.removeEventListener("studio-action-failed", failed);
      if (toastTimer.current) window.clearTimeout(toastTimer.current);
      if (flashTimer.current) window.clearTimeout(flashTimer.current);
    };
  }, []);

  const {
    settings, setSettings, systemFonts, t, saveSettings, flushSettings, setUiScalePct,
  } = useAppSettings({
    viewModeRef, tab, showToast,
  });

  const {
    player, playingSong, setPlayingSong, setEditingSong,
    manualPlayingOverride, setManualPlayingOverride, selectionId, localSongs,
    setLocalSongs, fetchStatus, displayPosMs, setDisplayPosMs, clockRef, song,
    isDetachedEditing, canReturnToPlaying, playingSongRef, viewingWakeRef, songRevisionRef,
    handleReturnToPlaying, syncAfterEdit, handleInspectLocalSong,
    handlePlayLocalSong,
  } = usePlayerSync({
    settings, setSettings, t, viewModeRef, tab, setTab, showToast,
  });

  const {
    pendingSongOffset, pendingGlobalOffset, activePlayerKey, displayedSongOffset,
    displayedGlobalOffset, resettingLibrary, resetLibrary, handleOffsetChange,
    handlePlayerGlobalOffsetChange,
  } = useCalibration({
    settings, t, player, playingSong, setSettings, setPlayingSong, setEditingSong,
    setLocalSongs, showToast, songRevisionRef,
  });

  const {
    rawKind, setRawKind, saving, draft, rawContent, setRawContent, editingRuby,
    setEditingRuby, handleToggleNoLyrics, handleSaveRawFile, handleRegenerateRuby,
    handleRegenerateRomaji, handleFixMismatchLine, handleSaveRubyModal,
    handleExportTransTemplate, handleCopyRawContent, reloadRaw,
  } = useLyricsEditor({
    t, song, syncAfterEdit, tab, setTab, showToast,
  });

  const {
    importSlot, setImportSlot, importText, setImportText, importRoma, setImportRoma,
    importTrans, setImportTrans, importTitle, setImportTitle, importArtist,
    setImportArtist, importBusy, handleImportLrc, handleFileUpload,
    handleMarkImportNoLyrics,
  } = useLyricsImport({
    t, player, setEditingSong, setManualPlayingOverride, selectionId,
    setTab, showToast,
  });

  const {
    searchQuery, setSearchQuery, searching, candidates, applyingId,
    expandedPreviewKey, previewLoadingKey, previewCache, handleSearch,
    handleTogglePreview, handleApplyCandidate,
  } = useLyricsSearch({
    t, player, setEditingSong, setManualPlayingOverride, selectionId, setTab, showToast,
  });

  const activeCoverSource = coverSource(activePlayerKey, settings?.preferred_lyric_source);
  const {
    coverSrc,
    coverInfo,
    coverFailed,
    applyManualCover,
    resetTrackCover,
    onCoverError,
  } = useCoverArt(
    player,
    activeCoverSource,
    !player?.connected ? playingSong?.meta.cover_url ?? "" : "",
  );

  const handleJumpToPlayingInLibrary = async () => {
    if (isDetachedEditing || manualPlayingOverride) {
      if (!(await handleReturnToPlaying())) return;
      await new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
    }
    if (!playingSongRef.current) return;
    playingLibRowRef.current?.scrollIntoView({
      behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "instant" : "smooth",
      block: "center",
    });
    setJumpFlash(true);
    if (flashTimer.current) window.clearTimeout(flashTimer.current);
    flashTimer.current = window.setTimeout(() => setJumpFlash(false), 1200);
  };

  const activeIdx = useMemo(
    () =>
      isDetachedEditing
        ? -1
        : findActiveLineIndex(song?.lines ?? [], displayPosMs),
    [song, displayPosMs, isDetachedEditing],
  );

  // Silky damped ease-out auto-scroll for LyricsTab (cancels cleanly if user scrolls manually)
  useLayoutEffect(() => {
    userScrolledUntilRef.current = 0;
    if (contentScrollRef.current) contentScrollRef.current.scrollTop = 0;
  }, [tab, song?.folder_path, viewMode]);
  const smoothScrollRafRef = useRef<number>(0);
  const userScrolledUntilRef = useRef<number>(0);
  useEffect(() => {
    const sc = contentScrollRef.current;
    if (!sc) return;
    const onUserInteract = () => {
      if (smoothScrollRafRef.current) {
        cancelAnimationFrame(smoothScrollRafRef.current);
        smoothScrollRafRef.current = 0;
      }
      userScrolledUntilRef.current = performance.now() + 2600;
    };
    sc.addEventListener("wheel", onUserInteract, { passive: true });
    sc.addEventListener("pointerdown", onUserInteract, { passive: true });
    return () => {
      sc.removeEventListener("wheel", onUserInteract);
      sc.removeEventListener("pointerdown", onUserInteract);
    };
  }, [viewMode, modeTransition]);

  useEffect(() => {
    if (
      tab !== "lyrics" ||
      isDetachedEditing ||
      activeIdx < 0 ||
      !activeRowRef.current ||
      !contentScrollRef.current
    ) {
      return;
    }
    if (performance.now() < userScrolledUntilRef.current) {
      return;
    }

    const container = contentScrollRef.current;
    const row = activeRowRef.current;
    const containerRect = container.getBoundingClientRect();
    const rowRect = row.getBoundingClientRect();
    const targetTop = Math.max(
      0,
      Math.min(
        container.scrollHeight - container.clientHeight,
        container.scrollTop +
          (rowRect.top - containerRect.top) -
          (container.clientHeight - rowRect.height) * 0.45,
      ),
    );
    const startTop = container.scrollTop;
    const delta = targetTop - startTop;
    if (Math.abs(delta) < 2) return;
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
      container.scrollTop = targetTop;
      return;
    }

    if (smoothScrollRafRef.current) {
      cancelAnimationFrame(smoothScrollRafRef.current);
    }
    const startTime = performance.now();
    const duration = Math.min(560, Math.max(320, Math.abs(delta) * 0.65));

    const step = (now: number) => {
      const tNorm = Math.max(0, Math.min(1, (now - startTime) / duration));
      // Quintic ease-out: silky fast glide, ultra-gentle landing
      const eased = 1 - Math.pow(1 - tNorm, 4);
      container.scrollTop = startTop + delta * eased;
      if (tNorm < 1) {
        smoothScrollRafRef.current = requestAnimationFrame(step);
      } else {
        smoothScrollRafRef.current = 0;
      }
    };
    smoothScrollRafRef.current = requestAnimationFrame(step);

    return () => {
      if (smoothScrollRafRef.current) {
        cancelAnimationFrame(smoothScrollRafRef.current);
        smoothScrollRafRef.current = 0;
      }
    };
  }, [activeIdx, tab, isDetachedEditing, song?.folder_path, viewMode]);

  const activePlayerDisplayName =
    activePlayerKey === "applemusic"
      ? t.smtcApple
      : activePlayerKey === "qqmusic"
        ? t.smtcQQ
        : activePlayerKey === "cloudmusic"
          ? t.smtcNetEase
          : t.playerOtherLabel;

  const rawPosition = player?.connected ? playbackPosition(clockRef.current, performance.now()) : 0;
  const progressPct =
    player?.connected && player.duration_ms > 0
      ? Math.min(100, (rawPosition / player.duration_ms) * 100)
      : 0;

  if (modeTransition === "switching-zoom") {
    return <div className="mode-switching-veil" />;
  }

  if (viewMode === "viewing" && settings) {
    return (
      <>
        <ViewingMode
          showToast={showToast}
          song={playingSong}
          player={player}
          settings={settings}
          coverSrc={coverSrc}
          coverFailed={coverFailed}
          onCoverError={onCoverError}
          clockRef={clockRef}
          wakeRef={viewingWakeRef}
          t={t}
          exiting={modeTransition === "exiting-viewing"}
          onExitViewing={handleExitViewingMode}
          onToggleOverlayVisible={() => invoke("toggle_overlay_visible").catch(error => showToast(String(error)))}
        />
        {toast && <div className="toast">{toast}</div>}
      </>
    );
  }

  return (
    <div
      className={`app-layout ${modeTransition === "exiting-edit" ? "studio-exiting" : ""}`}
    >
      <Sidebar
        tab={tab}
        onSelectTab={setTab}
        settings={settings}
        player={player}
        song={song}
        playingSong={playingSong}
        localSongs={localSongs}
        displayPosMs={rawPosition}
        progressPct={progressPct}
        coverSrc={coverSrc}
        coverFailed={coverFailed}
        onCoverError={onCoverError}
        displayedSongOffset={displayedSongOffset}
        pendingSongOffset={pendingSongOffset}
        onSongOffsetChange={handleOffsetChange}
        activePlayerDisplayName={activePlayerDisplayName}
        displayedGlobalOffset={displayedGlobalOffset}
        pendingGlobalOffset={pendingGlobalOffset}
        onGlobalOffsetChange={handlePlayerGlobalOffsetChange}
        playingLibRowRef={playingLibRowRef}
        jumpFlash={jumpFlash}
        canReturnToPlaying={Boolean(player?.connected && canReturnToPlaying)}
        onReturnToPlaying={handleReturnToPlaying}
        onJumpToPlaying={handleJumpToPlayingInLibrary}
        onInspectLocalSong={handleInspectLocalSong}
        onPlayLocalSong={handlePlayLocalSong}
        t={t}
      />

      <main className="main-area">
        <MainTopbar
          song={song}
          settings={settings}
          fetchStatus={fetchStatus}
          topbarToolsOpen={topbarToolsOpen}
          topbarToolsRef={topbarToolsRef}
          onToggleTopbarTools={() => setTopbarToolsOpen((v) => !v)}
          onSetUiScalePct={setUiScalePct}
          onEnterViewingMode={handleEnterViewingMode}
          t={t}
        />

        <div ref={contentScrollRef} className="content-scroll">
          {player?.connected && canReturnToPlaying &&
            (tab === "lyrics" || tab === "files" || tab === "search") && (
              <div className="detached-banner">
                <span>
                  {fmt(t.detachedEditingHint, {
                    title: manualPlayingOverride
                      ? player?.title || "—"
                      : playingSong?.meta.title || player?.title || "—",
                  })}
                </span>
                <button
                  type="button"
                  className="btn sm primary"
                  onClick={handleReturnToPlaying}
                >
                  {t.returnToPlayingBtn}
                </button>
              </div>
            )}

          {tab === "lyrics" && (
            <LyricsTab
              song={song}
              player={player}
              activeIdx={activeIdx}
              activeRowRef={activeRowRef}
              onSelectTab={setTab}
              onRegenerateRuby={handleRegenerateRuby}
              onRegenerateRomaji={handleRegenerateRomaji}
              onExportTransTemplate={handleExportTransTemplate}
              onToggleNoLyrics={handleToggleNoLyrics}
              onFixMismatchLine={handleFixMismatchLine}
              onEditRuby={setEditingRuby}
              t={t}
            />
          )}

          {tab === "search" && (
            <SearchTab
              searchQuery={searchQuery}
              onSearchQueryChange={setSearchQuery}
              searching={searching}
              onSearch={handleSearch}
              candidates={candidates}
              applyingId={applyingId}
              expandedPreviewKey={expandedPreviewKey}
              previewLoadingKey={previewLoadingKey}
              previewCache={previewCache}
              onTogglePreview={handleTogglePreview}
              onApplyCandidate={handleApplyCandidate}
              player={player}
              coverInfo={coverInfo}
              canBindCover={Boolean(
                player?.connected && activeCoverSource && player.title?.trim() && player.artist?.trim(),
              )}
              onApplyManualCover={applyManualCover}
              onResetTrackCover={resetTrackCover}
              onShowToast={showToast}
              t={t}
            />
          )}

          {tab === "files" && (
            <FilesTab
              song={song}
              player={player}
              rawKind={rawKind}
              onRawKindChange={setRawKind}
              rawBusy={!draft || saving}
              onReloadRaw={reloadRaw}

              rawContent={rawContent}
              onRawContentChange={setRawContent}
              onExportTransTemplate={handleExportTransTemplate}
              onCopyRawContent={handleCopyRawContent}
              onSaveRawFile={handleSaveRawFile}
              importTitle={importTitle}
              onImportTitleChange={setImportTitle}
              importArtist={importArtist}
              onImportArtistChange={setImportArtist}
              importSlot={importSlot}
              onImportSlotChange={setImportSlot}
              importText={importText}
              onImportTextChange={setImportText}
              importRoma={importRoma}
              onImportRomaChange={setImportRoma}
              importTrans={importTrans}
              onImportTransChange={setImportTrans}
              onFileUpload={handleFileUpload}
              importBusy={importBusy}
              onImportLrc={handleImportLrc}
              onMarkImportNoLyrics={handleMarkImportNoLyrics}
              t={t}
            />
          )}

          {tab === "settings" && settings && (
            <SettingsTab
              settings={settings}
              player={player}
              systemFonts={systemFonts}
              onSaveSettings={saveSettings}
              onFlushSettings={flushSettings}
              offsetMs={displayedGlobalOffset}
              offsetLabel={activePlayerDisplayName + " · " + t.globalOffsetTitle}
              onOffsetChange={handlePlayerGlobalOffsetChange}
              onResetLibrary={resetLibrary}
              resettingLibrary={resettingLibrary}
              onSetUiScalePct={setUiScalePct}
              onShowToast={showToast}
              t={t}
            />
          )}
        </div>
      </main>

      {editingRuby && (
        <RubyEditModal
          editingRuby={editingRuby}
          onChange={setEditingRuby}
          onClose={() => setEditingRuby(null)}
          onSave={handleSaveRubyModal}
          t={t}
        />
      )}

      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}
