import { ActionButton } from "../controls/ActionButton";
import { AlertTriangle, Check, Eye, EyeOff, LoaderCircle, Save, Search } from "lucide-react";

import { fmt, type Messages } from "../../../shared/i18n";
import { formatTimeClock } from "../../../shared/lyricRender";
import type { LyricPreviewPayload, PlayerSnapshot, SearchCandidate } from "../../../shared/types";

export const DEFAULT_SEARCH_OVERRIDES = { replaceTrans: false, replaceRoma: false, replaceRuby: false };
export type SearchOverrides = typeof DEFAULT_SEARCH_OVERRIDES;

export interface LyricsSearchPanelProps {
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
  t: Messages;
  overrides: SearchOverrides;
  setOverrides: (next: SearchOverrides) => void;
}

export function LyricsSearchPanel({
  searchQuery, onSearchQueryChange, searching, onSearch, candidates, applyingId,
  expandedPreviewKey, previewLoadingKey, previewCache, onTogglePreview, onApplyCandidate,
  player, t, overrides, setOverrides,
}: LyricsSearchPanelProps) {
  return (
    <div className="search-subpanel">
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
  );
}
