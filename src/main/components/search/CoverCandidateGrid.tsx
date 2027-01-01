import type { CSSProperties } from "react";
import { LoaderCircle, ZoomIn } from "lucide-react";
import type { Messages } from "../../../shared/i18n";
import type { CoverResolutionInfo, CoverSearchCandidate } from "../../../shared/types";
import { canonicalCoverAssetKey, highResCover } from "../../hooks/coverSelection";
import type { CoverLightboxData } from "./CoverLightbox";

interface CoverCandidateGridProps {
  coverCandidates: CoverSearchCandidate[];
  coverResMap: Record<string, CoverResolutionInfo>;
  activeManualKey: string;
  applyingCoverUrl: string | null;
  resettingCover: boolean;
  coverSearching: boolean;
  openLightbox: (next: CoverLightboxData) => void;
  handleResetCover: (manual: boolean) => void;
  handlePickCover: (candidate: CoverSearchCandidate) => void;
  t: Messages;
}

export function CoverCandidateGrid({
  coverCandidates, coverResMap, activeManualKey, applyingCoverUrl, resettingCover,
  coverSearching, openLightbox, handleResetCover, handlePickCover, t,
}: CoverCandidateGridProps) {
  return (coverCandidates.length === 0 ? (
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
              } as CSSProperties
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
  ));
}
