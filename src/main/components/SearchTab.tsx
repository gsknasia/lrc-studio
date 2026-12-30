import { ActionButton } from "./controls/ActionButton";
import React, { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Channel, invoke } from "@tauri-apps/api/core";
import {
  AlertTriangle,
  Check,
  Eye,
  EyeOff,
  Image as ImageIcon,
  LoaderCircle,
  Music2,
  RotateCcw,
  Save,
  Search,
  X,
  ZoomIn,
} from "lucide-react";

import { fmt, type Messages } from "../../shared/i18n";
import { formatTimeClock } from "../../shared/lyricRender";
import type {
  CachedCoverPayload,
  CoverResolutionInfo,
  CoverSearchCandidate,
  LyricPreviewPayload,
  PlayerSnapshot,
  SearchCandidate,
} from "../../shared/types";
import { canonicalCoverAssetKey, highResCover } from "../hooks/coverSelection";
import type { CoverInfo } from "../hooks/useCoverArt";
import { buildCleanSearchBoxText } from "../utils/playerHelpers";

const defaults = { replaceTrans: false, replaceRoma: false, replaceRuby: false };
export type SearchOverrides = typeof defaults;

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
  const [lightbox, setLightbox] = useState<{
    src: string;
    fallbackSrc?: string;
    title: string;
    subtitle: string;
    sourceLabel: string;
    width: number;
    height: number;
    loaded?: boolean;
    candidate?: CoverSearchCandidate;
  } | null>(null);
  const [lightboxClosing, setLightboxClosing] = useState(false);
  const lightboxCloseTimer = useRef<number | null>(null);
  const lightboxCloseBtnRef = useRef<HTMLButtonElement | null>(null);
  const lightboxImgRef = useRef<HTMLImageElement | null>(null);
  const coverSearchRev = useRef(0);

  const clearLightboxTimer = () => {
    if (lightboxCloseTimer.current !== null) {
      window.clearTimeout(lightboxCloseTimer.current);
      lightboxCloseTimer.current = null;
    }
  };

  const openLightbox = (next: {
    src: string;
    fallbackSrc?: string;
    title: string;
    subtitle: string;
    sourceLabel: string;
    width: number;
    height: number;
    candidate?: CoverSearchCandidate;
  }) => {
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
    if (applyingCoverUrl) return;
    if (!canBindCover) {
      onShowToast(t.coverNeedPlayingTrack);
      return;
    }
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
      setApplyingCoverUrl(null);
    }
  };

  const handleResetCover = async (wasManual: boolean) => {
    if (resettingCover) return;
    setResettingCover(true);
    try {
      await onResetTrackCover();
      onShowToast(wasManual ? t.toastCoverCanceled : t.toastCoverRematching);
    } catch (err) {
      onShowToast(fmt(t.toastCoverApplyFailed, { err: String(err) }));
    } finally {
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
        <div key="lyrics" className="search-subpanel">
          <div className="search-bar">
            <input
              className="input"
              placeholder={t.searchPlaceholder}
              value={searchQuery}
              onChange={(e) => onSearchQueryChange(e.target.value)}
              onKeyDown={(e) =>
                !e.nativeEvent.isComposing && e.keyCode !== 229 && e.key === "Enter" && onSearch()
              }
            />
            <ActionButton
              icon={searching ? LoaderCircle : Search}
              label={searching ? t.searching : t.search}
              className="primary"
              disabled={searching}
              onClick={onSearch}
            />
          </div>

          {candidates.length > 0 && (
            <div className="search-overrides" role="group" aria-label={t.searchOverwrite}>
              <span>{t.searchOverwrite}</span>
              {(["replaceTrans", "replaceRoma", "replaceRuby"] as const).map((key) => (
                <label key={key}>
                  <input
                    type="checkbox"
                    disabled={applyingId !== null || searching}
                    checked={overrides[key]}
                    onChange={(e) => setOverrides({ ...overrides, [key]: e.target.checked })}
                  />
                  <span className="override-check" aria-hidden>
                    <Check size={12} strokeWidth={3} />
                  </span>
                  {t[key]}
                </label>
              ))}
            </div>
          )}
          <div className="candidate-list">
            {candidates.map((c) => {
              const key = `${c.source}:${c.source_id}`;
              const isPreviewOpen = expandedPreviewKey === key;
              const isPreviewLoading = previewLoadingKey === key;
              const preview = previewCache[key];
              const issueText =
                preview?.quality_issue === "unsynced"
                  ? t.previewIssueUnsynced
                  : preview?.quality_issue === "credits_only"
                    ? t.previewIssueCreditsOnly
                    : preview?.quality_issue === "instrumental"
                      ? t.previewIssueInstrumental
                      : preview?.quality_issue === "empty"
                        ? t.previewIssueEmpty
                        : null;

              return (
                <div key={key} className="candidate-card">
                  <div className="candidate-item">
                    <div>
                      <div style={{ fontWeight: 700, fontSize: 13 }}>
                        {c.title}{" "}
                        <span
                          style={{
                            color: "var(--muted)",
                            fontWeight: 500,
                            marginLeft: 6,
                          }}
                        >
                          — {c.artist}
                        </span>
                      </div>
                      <div
                        style={{
                          display: "flex",
                          gap: 6,
                          marginTop: 5,
                          alignItems: "center",
                          flexWrap: "wrap",
                        }}
                      >
                        <span
                          className={`badge ${c.source === "qqmusic" ? "ok" : "info"}`}
                        >
                          {c.source === "qqmusic"
                            ? t.sourceQQ
                            : c.source === "netease"
                              ? t.sourceNetEase
                              : t.sourceLrclib}
                        </span>
                        {c.album && (
                          <span style={{ fontSize: 11, color: "var(--muted)" }}>
                            {t.albumPrefix}
                            {c.album}
                          </span>
                        )}
                        {c.duration_ms > 0 && (
                          <span style={{ fontSize: 11, color: "var(--muted)" }}>
                            {formatTimeClock(c.duration_ms)}
                          </span>
                        )}
                      </div>
                    </div>
                    <div style={{ display: "flex", gap: 6, flexShrink: 0 }}>
                      <ActionButton
                        icon={isPreviewLoading ? LoaderCircle : isPreviewOpen ? EyeOff : Eye}
                        label={
                          isPreviewLoading
                            ? t.previewLoading
                            : isPreviewOpen
                              ? t.hidePreviewBtn
                              : t.previewBtn
                        }
                        className={isPreviewOpen ? "primary" : ""}
                        aria-expanded={isPreviewOpen}
                        disabled={isPreviewLoading}
                        onClick={() => onTogglePreview(c)}
                      />
                      {player?.connected && player.title && (
                        <ActionButton
                          icon={applyingId === key ? LoaderCircle : Save}
                          label={t.saveToLibraryOnlyBtn}
                          disabled={applyingId !== null || searching}
                          onClick={() => onApplyCandidate(c, overrides, false)}
                        />
                      )}
                      <ActionButton
                        icon={applyingId === key ? LoaderCircle : Save}
                        label={applyingId === key ? t.fetchingBtn : t.applyAndSaveBtn}
                        className="primary"
                        disabled={applyingId !== null || searching}
                        onClick={() => onApplyCandidate(c, overrides, true)}
                      />
                    </div>
                  </div>

                  {isPreviewOpen && (
                    <div className="preview-panel">
                      {isPreviewLoading ? (
                        <div style={{ fontSize: 12, color: "var(--muted)" }}>
                          {t.previewLoading}
                        </div>
                      ) : preview ? (
                        <>
                          <div className="preview-meta-bar">
                            <span className="badge info">{preview.source}</span>
                            <span
                              className={`badge ${
                                preview.lyric_type === "verbatim"
                                  ? "ok"
                                  : preview.lyric_type === "plain"
                                    ? "warn"
                                    : "info"
                              }`}
                            >
                              {preview.lyric_type === "verbatim"
                                ? t.lyricTypeVerbatim
                                : preview.lyric_type === "line"
                                  ? t.lyricTypeLine
                                  : t.lyricTypePlain}
                            </span>
                            <span>
                              {fmt(t.previewLineCount, { count: preview.line_count })}
                            </span>
                            {preview.has_translation && (
                              <span className="badge ok">{t.previewHasTrans}</span>
                            )}
                            {issueText && (
                              <span className="badge err">
                                <AlertTriangle size={11} /> {issueText}
                              </span>
                            )}
                          </div>
                          {preview.lines.length === 0 ? (
                            <div style={{ fontSize: 12, color: "var(--muted)" }}>
                              {t.previewNoLines}
                            </div>
                          ) : (
                            <div className="preview-lines">
                              {preview.lines.map((pl, idx) => (
                                <div key={idx} className="preview-line">
                                  <span className="preview-ts">
                                    {formatTimeClock(pl.start_ms)}
                                  </span>
                                  <div>
                                    <div>{pl.text}</div>
                                    {pl.translation && (
                                      <div className="preview-trans">
                                        {pl.translation}
                                      </div>
                                    )}
                                  </div>
                                </div>
                              ))}
                            </div>
                          )}
                        </>
                      ) : null}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </div>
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

          {coverCandidates.length === 0 ? (
            <div style={{ fontSize: 12, color: "var(--muted)", padding: "8px 2px" }}>
              {t.coverSearchEmptyHint}
            </div>
          ) : (
            <div className="cover-grid">
              {coverCandidates.map((cand, idx) => {
                const isApplying = applyingCoverUrl === cand.cover_url;
                const isSelectedManual =
                  Boolean(activeManualKey) &&
                  canonicalCoverAssetKey(cand.cover_url) === activeManualKey;
                const res = coverResMap[cand.cover_url];
                const sourceText =
                  cand.source === "qqmusic" ? t.sourceQQ : t.sourceNetEase;
                return (
                  <div
                    key={`${cand.source}:${cand.cover_url}`}
                    className={`cover-card${isSelectedManual ? " is-selected" : ""}`}
                    style={
                      {
                        "--card-delay": `${Math.min(idx, 11) * 28}ms`,
                      } as React.CSSProperties
                    }
                  >
                    <button
                      type="button"
                      className="cover-card-art"
                      title={t.coverZoomHint}
                      onClick={() =>
                        openLightbox({
                          src: res?.hd_url || highResCover(cand.cover_url),
                          fallbackSrc: cand.cover_url,
                          title: cand.album || cand.title,
                          subtitle: cand.artist || cand.title,
                          sourceLabel: sourceText,
                          width: res?.width ?? 0,
                          height: res?.height ?? 0,
                          candidate: cand,
                        })
                      }
                    >
                      <img
                        src={cand.cover_url}
                        alt={cand.album || cand.title}
                        loading="lazy"
                        referrerPolicy="no-referrer"
                      />
                      <div className="cover-card-badges">
                        <span className="badge">{sourceText}</span>
                        {cand.kind === "album" && (
                          <span className="badge">{t.coverBadgeAlbum}</span>
                        )}
                      </div>
                      <span className="cover-zoom-pill" aria-hidden="true">
                        <ZoomIn size={14} />
                      </span>
                      {res && res.width > 0 && res.height > 0 && (
                        <span className="cover-res-badge">
                          {res.width} × {res.height}
                        </span>
                      )}
                    </button>
                    <div className="cover-card-body">
                      <div className="cover-card-title" title={cand.album || cand.title}>
                        {cand.album || cand.title}
                      </div>
                      <div className="cover-card-sub" title={cand.artist || cand.title}>
                        {cand.artist || cand.title}
                      </div>
                      <div className="cover-card-actions">
                        {isSelectedManual ? (
                          <button
                            type="button"
                            className="btn sm"
                            disabled={resettingCover || applyingCoverUrl !== null || coverSearching}
                            onClick={() => handleResetCover(true)}
                          >
                            {t.coverCancelUseBtn}
                          </button>
                        ) : (
                          <button
                            type="button"
                            className="btn sm primary"
                            disabled={applyingCoverUrl !== null || resettingCover || coverSearching}
                            onClick={() => handlePickCover(cand)}
                          >
                            {isApplying ? (
                              <>
                                <LoaderCircle size={12} className="cover-spin" /> {t.coverApplyingBtn}
                              </>
                            ) : (
                              t.coverUseBtn
                            )}
                          </button>
                        )}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          {lightbox &&
            createPortal(
              <div
                className={`cover-lightbox-backdrop${lightboxClosing ? " is-closing" : ""}`}
                role="dialog"
                aria-modal="true"
                aria-label={lightbox.title}
                onClick={closeLightbox}
              >
                <div
                  className={`cover-lightbox-card${lightboxClosing ? " is-closing" : ""}`}
                  onClick={(e) => e.stopPropagation()}
                >
                  <button
                    ref={lightboxCloseBtnRef}
                    type="button"
                    className="cover-lightbox-close"
                    aria-label={t.coverClosePreview}
                    title={t.coverClosePreview}
                    onClick={closeLightbox}
                  >
                    <X size={16} />
                  </button>
                  <div className="cover-lightbox-img-wrap">
                    <img
                      key={lightbox.src}
                      ref={lightboxImgRef}
                      src={lightbox.src}
                      alt={lightbox.title}
                      className={lightbox.loaded ? "is-loaded" : ""}
                      referrerPolicy="no-referrer"
                      onLoad={(e) => {
                        const img = e.currentTarget;
                        const w = img.naturalWidth;
                        const h = img.naturalHeight;
                        const currentSrc = lightbox.src;
                        setLightbox((prev) =>
                          prev && prev.src === currentSrc
                            ? {
                                ...prev,
                                loaded: true,
                                width: w || prev.width,
                                height: h || prev.height,
                              }
                            : prev,
                        );
                        if (w && h && lightbox.candidate) {
                          const urlKey = lightbox.candidate.cover_url;
                          setCoverResMap((prev) =>
                            prev[urlKey]
                              ? prev
                              : {
                                  ...prev,
                                  [urlKey]: {
                                    cover_url: urlKey,
                                    hd_url: currentSrc,
                                    width: w,
                                    height: h,
                                  },
                                },
                          );
                        }
                      }}
                      onError={() => {
                        const failedSrc = lightbox.src;
                        const fallbackSrc = lightbox.fallbackSrc;
                        if (fallbackSrc && failedSrc !== fallbackSrc) {
                          setLightbox((prev) =>
                            prev && prev.src === failedSrc && prev.fallbackSrc
                              ? { ...prev, src: prev.fallbackSrc, fallbackSrc: undefined, loaded: false }
                              : prev,
                          );
                        } else {
                          setLightbox((prev) =>
                            prev && prev.src === failedSrc ? { ...prev, loaded: true } : prev,
                          );
                        }
                      }}
                    />
                  </div>
                  <div className="cover-lightbox-footer">
                    <div className="cover-lightbox-info">
                      <div className="cover-lightbox-title">{lightbox.title}</div>
                      <div className="cover-lightbox-meta">
                        {lightbox.subtitle && <span>{lightbox.subtitle}</span>}
                        {lightbox.sourceLabel && (
                          <span className="badge info">{lightbox.sourceLabel}</span>
                        )}
                        {lightbox.width > 0 && lightbox.height > 0 && (
                          <span className="badge ok">
                            {lightbox.width} × {lightbox.height}
                          </span>
                        )}
                      </div>
                    </div>
                    {lightbox.candidate && (() => {
                      const cand = lightbox.candidate;
                      const isApplying = applyingCoverUrl === cand.cover_url;
                      const isSelectedManual =
                        Boolean(activeManualKey) &&
                        canonicalCoverAssetKey(cand.cover_url) === activeManualKey;
                      return isSelectedManual ? (
                        <button
                          type="button"
                          className="btn"
                          disabled={resettingCover || applyingCoverUrl !== null}
                          onClick={() => handleResetCover(true)}
                        >
                          {t.coverCancelUseBtn}
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="btn primary"
                          disabled={applyingCoverUrl !== null || resettingCover}
                          onClick={() => handlePickCover(cand)}
                        >
                          {isApplying ? (
                            <>
                              <LoaderCircle size={13} className="cover-spin" /> {t.coverApplyingBtn}
                            </>
                          ) : (
                            t.coverUseBtn
                          )}
                        </button>
                      );
                    })()}
                  </div>
                </div>
              </div>,
              document.body,
            )}
        </div>
      )}
    </div>
  );
};
