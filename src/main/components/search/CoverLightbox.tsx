import { useLayoutEffect, useEffect, useRef } from "react";
import type { Dispatch, RefObject, SetStateAction } from "react";
import { createPortal } from "react-dom";
import { LoaderCircle, X } from "lucide-react";

import type { Messages } from "../../../shared/i18n";
import type { CoverResolutionInfo, CoverSearchCandidate } from "../../../shared/types";
import { canonicalCoverAssetKey } from "../../hooks/coverSelection";

export interface CoverLightboxData {
  src: string;
  fallbackSrc?: string;
  title: string;
  subtitle: string;
  sourceLabel: string;
  width: number;
  height: number;
  loaded?: boolean;
  candidate?: CoverSearchCandidate;
}

interface CoverLightboxProps {
  lightbox: CoverLightboxData;
  lightboxClosing: boolean;
  lightboxCloseBtnRef: RefObject<HTMLButtonElement | null>;
  lightboxImgRef: RefObject<HTMLImageElement | null>;
  closeLightbox: () => void;
  setLightbox: Dispatch<SetStateAction<CoverLightboxData | null>>;
  setCoverResMap: Dispatch<SetStateAction<Record<string, CoverResolutionInfo>>>;
  activeManualKey: string;
  applyingCoverUrl: string | null;
  resettingCover: boolean;
  handleResetCover: (manual: boolean) => void;
  handlePickCover: (candidate: CoverSearchCandidate) => void;
  t: Messages;
}

export function CoverLightbox({
  lightbox, lightboxClosing, lightboxCloseBtnRef, lightboxImgRef, closeLightbox,
  setLightbox, setCoverResMap, activeManualKey, applyingCoverUrl, resettingCover,
  handleResetCover, handlePickCover, t,
}: CoverLightboxProps) {
  const backdropDown = useRef(false);
  const cardRef = useRef<HTMLDivElement | null>(null);
  useLayoutEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    return () => { if (previous?.isConnected) previous.focus(); };
  }, []);
  useLayoutEffect(() => {
    if (!lightboxClosing) lightboxCloseBtnRef.current?.focus();
  }, [lightboxCloseBtnRef, lightboxClosing]);
  useEffect(() => {
    const trapTab = (e: KeyboardEvent) => {
      if (e.key !== "Tab" || !cardRef.current) return;
      const dialog = cardRef.current;
      const items = Array.from(dialog.querySelectorAll<HTMLElement>("button:not(:disabled), [tabindex='0']"));
      const first = items[0], last = items[items.length - 1];
      const active = document.activeElement;
      if (!active || !items.includes(active as HTMLElement)) {
        e.preventDefault();
        (e.shiftKey ? last : first)?.focus();
      } else if (e.shiftKey && active === first) {
        e.preventDefault(); last?.focus();
      } else if (!e.shiftKey && active === last) {
        e.preventDefault(); first?.focus();
      }
    };
    // Clicking a non-focusable part of the portal (or disabling the
    // focused action) can move focus to body, outside React's portal.
    window.addEventListener("keydown", trapTab);
    return () => window.removeEventListener("keydown", trapTab);
  }, []);
  return createPortal(
      <div
        className={`cover-lightbox-backdrop${lightboxClosing ? " is-closing" : ""}`}
        role="dialog"
        aria-modal="true"
        aria-label={lightbox.title}
        onMouseDown={e => { backdropDown.current = e.target === e.currentTarget; }}
        onClick={e => { if (backdropDown.current && e.target === e.currentTarget) closeLightbox(); backdropDown.current = false; }}

      >
        <div
          ref={cardRef}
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
    );
}
