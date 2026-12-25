import React from "react";
import { AlertTriangle, Eye, Search } from "lucide-react";

import { fmt, type Messages } from "../../shared/i18n";
import { formatTimeClock } from "../../shared/lyricRender";
import type { LyricPreviewPayload, SearchCandidate } from "../../shared/types";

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
  onApplyCandidate: (c: SearchCandidate) => void;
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
  t,
}) => {
  return (
    <div className="card tab-panel-anim">
      <div className="card-title">
        <span>{t.searchCardTitle}</span>
      </div>
      <div className="search-bar">
        <input
          className="input"
          placeholder={t.searchPlaceholder}
          value={searchQuery}
          onChange={(e) => onSearchQueryChange(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && onSearch()}
        />
        <button className="btn primary" disabled={searching} onClick={onSearch}>
          <Search size={14} /> {searching ? t.searching : t.search}
        </button>
      </div>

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
                    {c.has_verbatim_hint && (
                      <span className="badge ok">{t.verbatimCapableBadge}</span>
                    )}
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
                  <button
                    type="button"
                    className={`btn ${isPreviewOpen ? "primary" : ""}`}
                    disabled={isPreviewLoading}
                    onClick={() => onTogglePreview(c)}
                  >
                    <Eye size={13} />{" "}
                    {isPreviewLoading
                      ? t.previewLoading
                      : isPreviewOpen
                        ? t.hidePreviewBtn
                        : t.previewBtn}
                  </button>
                  <button
                    type="button"
                    className="btn primary"
                    disabled={applyingId === key}
                    onClick={() => onApplyCandidate(c)}
                  >
                    {applyingId === key ? t.fetchingBtn : t.applyAndSaveBtn}
                  </button>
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
  );
};
