import { ActionButton } from "./controls/ActionButton";
import React, { useEffect, useRef, useState } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import {
  Image as ImageIcon,
  LoaderCircle,
  Music2,
  RotateCcw,
  Search,
  ZoomIn,
} from "lucide-react";

import { fmt, type Messages } from "../../shared/i18n";
import type {
  CachedCoverPayload,
  CoverResolutionInfo,
  CoverSearchCandidate,
  LyricPreviewPayload,
  PlayerSnapshot,
  SearchCandidate,
} from "../../shared/types";
import { canonicalCoverAssetKey } from "../hooks/coverSelection";
import type { CoverInfo } from "../hooks/useCoverArt";
import { buildCleanSearchBoxText } from "../utils/playerHelpers";

import { LyricsSearchPanel, DEFAULT_SEARCH_OVERRIDES as defaults, type SearchOverrides } from "./search/LyricsSearchPanel";
import { CoverCandidateGrid } from "./search/CoverCandidateGrid";
import { CoverLightbox, type CoverLightboxData } from "./search/CoverLightbox";

export type { SearchOverrides } from "./search/LyricsSearchPanel";

interface SearchTabProps {
  searchQuery: string;
  onSearchQueryChange: (q: string) => void;
  searching: boolean;
  onSearch: () => void;
  candidates: SearchCandidate[];
  applyingId: string | null;
  expandedPreviewKey: string | null;
  previewLoadingKey: string | null;
  previewCache: Record<string, LyricPreviewPayload>;
  onTogglePreview: (c: SearchCandidate) => void;
  onApplyCandidate: (
    c: SearchCandidate,
    overrides: SearchOverrides,
    bindToPlaying?: boolean,
  ) => void;
  player: PlayerSnapshot | null;
  coverInfo: CoverInfo;
  canBindCover: boolean;
  onApplyManualCover: (url: string) => Promise<CachedCoverPayload>;
  onResetTrackCover: () => Promise<void>;
  onShowToast: (msg: string) => void;
  t: Messages;
}

export const SearchTab: React.FC<SearchTabProps> = ({
  searchQuery,
  onSearchQueryChange,
  searching,
  onSearch,
  candidates,
  applyingId,
  expandedPreviewKey,
  previewLoadingKey,
  previewCache,
  onTogglePreview,
  onApplyCandidate,
  player,
  coverInfo,
  canBindCover,
  onApplyManualCover,
  onResetTrackCover,
  onShowToast,
  t,
}) => {
  const [mode, setMode] = useState<"lyrics" | "cover">("lyrics");
  const [overrides, setOverrides] = useState(defaults);
  useEffect(() => setOverrides(defaults), [candidates]);

  const [coverQuery, setCoverQuery] = useState("");
  const [coverSearching, setCoverSearching] = useState(false);
  const [coverCandidates, setCoverCandidates] = useState<CoverSearchCandidate[]>([]);
  const [coverResMap, setCoverResMap] = useState<Record<string, CoverResolutionInfo>>({});
  const [applyingCoverUrl, setApplyingCoverUrl] = useState<string | null>(null);
  const [resettingCover, setResettingCover] = useState(false);
  const [lightbox, setLightbox] = useState<CoverLightboxData | null>(null);
  const [lightboxClosing, setLightboxClosing] = useState(false);
  const lightboxCloseTimer = useRef<number | null>(null);
  const lightboxCloseBtnRef = useRef<HTMLButtonElement | null>(null);
  const lightboxImgRef = useRef<HTMLImageElement | null>(null);
  const coverSearchRev = useRef(0);
  const coverMutationInFlight = useRef(false);

  const clearLightboxTimer = () => {
    if (lightboxCloseTimer.current !== null) {
      window.clearTimeout(lightboxCloseTimer.current);
      lightboxCloseTimer.current = null;
    }
  };

  const openLightbox = (next: CoverLightboxData) => {
    clearLightboxTimer();
    setLightboxClosing(false);
    setLightbox((prev) => ({
      ...next,
      loaded: Boolean(prev && prev.src === next.src && prev.loaded),
    }));
  };

  const closeLightbox = () => {
    if (!lightbox || lightboxClosing) return;
    setLightboxClosing(true);
    clearLightboxTimer();
    lightboxCloseTimer.current = window.setTimeout(() => {
      lightboxCloseTimer.current = null;
      setLightbox(null);
      setLightboxClosing(false);
    }, 155);
  };

  useEffect(() => {
    return () => {
      coverSearchRev.current++;
      void invoke("cancel_cover_probes").catch(() => {});
      clearLightboxTimer();
    };
  }, []);

  useEffect(() => {
    if (!lightbox || lightboxClosing) return;
    lightboxCloseBtnRef.current?.focus();
    const img = lightboxImgRef.current;
    if (img && img.complete && img.naturalWidth > 0 && !lightbox.loaded) {
      const w = img.naturalWidth;
      const h = img.naturalHeight;
      setLightbox((prev) =>
        prev && prev.src === lightbox.src
          ? { ...prev, loaded: true, width: w || prev.width, height: h || prev.height }
          : prev,
      );
    }
  }, [lightbox?.src, lightboxClosing]);

  useEffect(() => {
    if (player?.title) {
      setCoverQuery(buildCleanSearchBoxText(player.title, player.artist));
    }
    coverSearchRev.current++;
    void invoke("cancel_cover_probes").catch(() => {});
    setCoverSearching(false);
    setCoverCandidates([]);
    setCoverResMap({});
    clearLightboxTimer();
    setLightbox(null);
    setLightboxClosing(false);
  }, [player?.connected, player?.app_id, player?.title, player?.artist, player?.album]);

  useEffect(() => {
    if (!lightbox) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") closeLightbox();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [lightbox, lightboxClosing]);

  const runCoverSearch = async (overrideQuery?: string) => {
    const q = (overrideQuery ?? coverQuery).trim();
    if (!q) return;
    if (overrideQuery !== undefined) setCoverQuery(q);
    const req = ++coverSearchRev.current;
    setCoverSearching(true);
    setCoverResMap({});
    try {
      const generation = await invoke<number>("cancel_cover_probes");
      if (req !== coverSearchRev.current) return;
      const list = await invoke<CoverSearchCandidate[]>("search_covers_online", { query: q });
      if (req !== coverSearchRev.current) return;
      setCoverCandidates(list);
      if (list.length === 0) {
        onShowToast(t.toastCoverNoResults);
        return;
      }
      // Probe each candidate's highest HD resolution in the background via header reads.
      const onResult = new Channel<CoverResolutionInfo>();
      onResult.onmessage = (info) => {
        if (req !== coverSearchRev.current) return;
        setCoverResMap((prev) => ({ ...prev, [info.cover_url]: info }));
      };
      void invoke<void>("probe_cover_resolutions", {
        urls: list.map((c) => c.cover_url),
        generation,
        onResult,
      }).catch(() => {});
    } catch (err) {
      if (req !== coverSearchRev.current) return;
      onShowToast(fmt(t.toastSearchFailed, { err: String(err) }));
    } finally {
      if (req === coverSearchRev.current) setCoverSearching(false);
    }
  };

  const handlePickCover = async (cand: CoverSearchCandidate) => {
    if (coverMutationInFlight.current) return;
    if (!canBindCover) {
      onShowToast(t.coverNeedPlayingTrack);
      return;
    }
    coverMutationInFlight.current = true;
    setApplyingCoverUrl(cand.cover_url);
    try {
      const saved = await onApplyManualCover(cand.cover_url);
      onShowToast(
        fmt(t.toastCoverApplied, {
          source: saved.source_label,
          width: saved.width,
          height: saved.height,
        }),
      );
    } catch (err) {
      onShowToast(fmt(t.toastCoverApplyFailed, { err: String(err) }));
    } finally {
      coverMutationInFlight.current = false;
      setApplyingCoverUrl(null);
    }
  };

  const handleResetCover = async (wasManual: boolean) => {
    if (coverMutationInFlight.current) return;
    coverMutationInFlight.current = true;
    setResettingCover(true);
    try {
      await onResetTrackCover();
      onShowToast(wasManual ? t.toastCoverCanceled : t.toastCoverRematching);
    } catch (err) {
      onShowToast(fmt(t.toastCoverApplyFailed, { err: String(err) }));
    } finally {
      coverMutationInFlight.current = false;
      setResettingCover(false);
    }
  };

  const activeManualKey =
    coverInfo.manual && coverInfo.manualSourceUrl
      ? canonicalCoverAssetKey(coverInfo.manualSourceUrl)
      : "";

  const displaySource =
    coverInfo.sourceLabel === "NetEase"
      ? t.sourceNetEase
      : coverInfo.sourceLabel === "QQ Music"
        ? t.sourceQQ
        : coverInfo.sourceLabel === "SMTC"
          ? t.coverSourceSmtc
          : coverInfo.sourceLabel;

  return (
    <div className="card tab-panel-anim">
      <div className="card-title">
        <span>{mode === "cover" ? t.coverSearchCardTitle : t.searchCardTitle}</span>
        <div className="segmented" role="tablist" aria-label={t.searchCardTitle}>
          <button
            type="button"
            role="tab"
            aria-selected={mode === "lyrics"}
            className={`seg-btn ${mode === "lyrics" ? "active" : ""}`}
            onClick={() => setMode("lyrics")}
          >
            {t.searchTabLyrics}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={mode === "cover"}
            className={`seg-btn ${mode === "cover" ? "active" : ""}`}
            onClick={() => setMode("cover")}
          >
            {t.searchTabCover}
          </button>
        </div>
      </div>

      {mode === "lyrics" ? (
        <LyricsSearchPanel
          key="lyrics"
          searchQuery={searchQuery}
          onSearchQueryChange={onSearchQueryChange}
          searching={searching}
          onSearch={onSearch}
          candidates={candidates}
          applyingId={applyingId}
          expandedPreviewKey={expandedPreviewKey}
          previewLoadingKey={previewLoadingKey}
          previewCache={previewCache}
          onTogglePreview={onTogglePreview}
          onApplyCandidate={onApplyCandidate}
          player={player}
          t={t}
          overrides={overrides}
          setOverrides={setOverrides}
        />
      ) : (
        <div key="cover" className="search-subpanel">
          {/* Current Cover Info (moved from cover hover tooltip) */}
          <div className="cover-current-panel">
            <div className="cover-current-left">
              <button
                type="button"
                className={`cover-current-thumb${coverInfo.src ? " zoomable" : ""}`}
                disabled={!coverInfo.src}
                title={coverInfo.src ? t.coverZoomHint : undefined}
                onClick={() => {
                  if (!coverInfo.src) return;
                  openLightbox({
                    src: coverInfo.src,
                    title:
                      player?.connected && player.title
                        ? player.title
                        : t.coverCurrentTitle,
                    subtitle: player?.connected ? player.artist : "",
                    sourceLabel: displaySource,
                    width: coverInfo.width,
                    height: coverInfo.height,
                  });
                }}
              >
                {coverInfo.src ? (
                  <>
                    <img
                      src={coverInfo.src}
                      alt={t.albumCover}
                      referrerPolicy="no-referrer"
                    />
                    <span className="cover-zoom-pill" aria-hidden="true">
                      <ZoomIn size={13} />
                    </span>
                  </>
                ) : (
                  <Music2 size={22} />
                )}
              </button>
              <div className="cover-current-meta">
                <div className="cover-current-title">
                  {player?.connected && player.title
                    ? `${player.title}${player.artist ? ` — ${player.artist}` : ""}`
                    : t.coverCurrentTitle}
                </div>
                <div className="cover-current-badges">
                  {coverInfo.src ? (
                    <>
                      {displaySource && (
                        <span className="badge info">{displaySource}</span>
                      )}
                      {coverInfo.width > 0 && coverInfo.height > 0 && (
                        <span className="badge ok">
                          {coverInfo.width} × {coverInfo.height}
                        </span>
                      )}
                      {coverInfo.manual && (
                        <span className="badge ok">{t.coverBadgeManual}</span>
                      )}
                      {coverInfo.cached && !coverInfo.manual && (
                        <span className="badge info">{t.coverBadgeCached}</span>
                      )}
                      {coverInfo.note && (
                        <span className="badge warn">{t[coverInfo.note]}</span>
                      )}
                    </>
                  ) : (
                    <span className="badge warn">
                      {coverInfo.note ? t[coverInfo.note] : t.coverNoArt}
                    </span>
                  )}
                </div>
              </div>
            </div>
            {canBindCover && (coverInfo.cached || coverInfo.manual) && (
              <button
                type="button"
                className="btn sm"
                disabled={resettingCover || applyingCoverUrl !== null}
                onClick={() => handleResetCover(coverInfo.manual)}
              >
                {coverInfo.manual ? (
                  t.coverCancelUseBtn
                ) : (
                  <>
                    <RotateCcw size={12} /> {t.coverRematchBtn}
                  </>
                )}
              </button>
            )}
          </div>

          <div className="search-bar">
            <input
              className="input"
              placeholder={t.coverSearchPlaceholder}
              value={coverQuery}
              onChange={(e) => setCoverQuery(e.target.value)}
              onKeyDown={(e) =>
                !e.nativeEvent.isComposing &&
                e.keyCode !== 229 &&
                e.key === "Enter" &&
                runCoverSearch()
              }
            />
            <ActionButton
              icon={coverSearching ? LoaderCircle : Search}
              label={coverSearching ? t.searching : t.search}
              className="primary"
              disabled={coverSearching}
              onClick={() => runCoverSearch()}
            />
          </div>

          {player?.connected && player.album?.trim() && (
            <div className="cover-quick-row">
              <button
                type="button"
                className="btn sm"
                disabled={coverSearching}
                onClick={() => runCoverSearch(player.album.trim())}
              >
                <ImageIcon size={12} />{" "}
                {fmt(t.coverSearchAlbumChip, { album: player.album.trim() })}
              </button>
            </div>
          )}

          <CoverCandidateGrid
            coverCandidates={coverCandidates}
            coverResMap={coverResMap}
            activeManualKey={activeManualKey}
            applyingCoverUrl={applyingCoverUrl}
            resettingCover={resettingCover}
            coverSearching={coverSearching}
            openLightbox={openLightbox}
            handleResetCover={handleResetCover}
            handlePickCover={handlePickCover}
            t={t}
          />

          {lightbox && (
            <CoverLightbox
              lightbox={lightbox}
              lightboxClosing={lightboxClosing}
              lightboxCloseBtnRef={lightboxCloseBtnRef}
              lightboxImgRef={lightboxImgRef}
              closeLightbox={closeLightbox}
              setLightbox={setLightbox}
              setCoverResMap={setCoverResMap}
              activeManualKey={activeManualKey}
              applyingCoverUrl={applyingCoverUrl}
              resettingCover={resettingCover}
              handleResetCover={handleResetCover}
              handlePickCover={handlePickCover}
              t={t}
            />
          )}
        </div>
      )}
    </div>
  );
};
