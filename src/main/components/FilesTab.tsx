import React from "react";
import { invoke } from "@tauri-apps/api/core";
import { FolderOpen, Upload } from "lucide-react";

import { fmt, type Messages } from "../../shared/i18n";
import type { LoadedSong, PlayerSnapshot } from "../../shared/types";

export type RawFileKind = "lyric" | "trans" | "ruby" | "roma";

interface FilesTabProps {
  song: LoadedSong | null;
  player: PlayerSnapshot | null;
  rawKind: RawFileKind;
  onRawKindChange: (kind: RawFileKind) => void;
  rawContent: string;
  rawBusy: boolean;
  onReloadRaw: () => void;
  onRawContentChange: (text: string) => void;
  onExportTransTemplate: () => void;
  onCopyRawContent: () => void;
  onSaveRawFile: () => void;
  importTitle: string;
  onImportTitleChange: (v: string) => void;
  importArtist: string;
  onImportArtistChange: (v: string) => void;
  importText: string;
  onImportTextChange: (v: string) => void;
  onFileUpload: (e: React.ChangeEvent<HTMLInputElement>) => void;
  onImportLrc: () => void;
  t: Messages;
}

export const FilesTab: React.FC<FilesTabProps> = ({
  song,
  player,
  rawKind,
  onRawKindChange,
  rawContent,
  rawBusy,
  onReloadRaw,
  onRawContentChange,
  onExportTransTemplate,
  onCopyRawContent,
  onSaveRawFile,
  importTitle,
  onImportTitleChange,
  importArtist,
  onImportArtistChange,
  importText,
  onImportTextChange,
  onFileUpload,
  onImportLrc,
  t,
}) => {
  return (
    <div className="tab-panel-anim">
      {song && (
        <div className="card">
          <div className="card-title">
            <span>
              {fmt(t.filesCardTitle, {
                folder: `${song.meta.folder_name} · ${song.meta.title}`,
              })}
            </span>
            <div style={{ display: "flex", gap: 6 }}>
              <button className="btn sm" onClick={onExportTransTemplate}>
                {t.generateAiTemplateBtn}
              </button>
              <button
                className="btn sm"
                onClick={() =>
                  invoke("open_path_in_explorer", {
                    path: song.folder_path,
                  })
                }
              >
                <FolderOpen size={12} /> {t.openFolderBtn}
              </button>
            </div>
          </div>

          <div className="file-tabs">
            {(
              [
                ["lyric", t.fileTabLyric],
                ["trans", t.fileTabTrans],
                ["ruby", t.fileTabRuby],
                ["roma", t.fileTabRoma],
              ] as [RawFileKind, string][]
            ).map(([kind, label]) => (
              <button
                key={kind}
                className={`btn sm ${rawKind === kind ? "primary" : ""}`}
                onClick={() => onRawKindChange(kind)}
              >
                {label}
              </button>
            ))}
          </div>

          <textarea
            className="textarea"
            rows={12}
            disabled={rawBusy}
            value={rawContent}
            onChange={(e) => onRawContentChange(e.target.value)}
            placeholder={t.rawTextareaPlaceholder}
          />

          <div
            style={{
              display: "flex",
              justifyContent: "space-between",
              alignItems: "center",
              marginTop: 10,
            }}
          >
            <span style={{ fontSize: 11, color: "var(--muted)" }}>
              {rawKind === "ruby"
                ? t.rawHintRuby
                : rawKind === "trans"
                  ? t.rawHintTrans
                  : t.rawHintDefault}
            </span>
            <div style={{ display: "flex", gap: 8, flexShrink: 0 }}>
              <button className="btn" onClick={onReloadRaw}>{t.reloadRaw}</button>
              <button className="btn" onClick={onCopyRawContent}>
                {t.copyAllBtn}
              </button>
              <button className="btn primary" disabled={rawBusy || !rawContent.trim()} onClick={onSaveRawFile}>
                {t.saveAndReloadBtn}
              </button>
            </div>
          </div>
        </div>
      )}

      <div className="card">
        <div className="card-title">
          <span>{t.importCardTitle}</span>
          <label className="btn sm" style={{ cursor: "pointer" }}>
            <Upload size={12} /> {t.pickLocalFileBtn}
            <input
              type="file"
              accept=".lrc,.qrc,.txt"
              style={{ display: "none" }}
              onChange={onFileUpload}
            />
          </label>
        </div>

        <div className="settings-grid" style={{ marginBottom: 10 }}>
          <div className="field">
            <label>{t.importTitleLabel}</label>
            <input
              className="input"
              value={importTitle}
              onChange={(e) => onImportTitleChange(e.target.value)}
              placeholder={player?.title || t.importTitlePlaceholder}
            />
          </div>
          <div className="field">
            <label>{t.importArtistLabel}</label>
            <input
              className="input"
              value={importArtist}
              onChange={(e) => onImportArtistChange(e.target.value)}
              placeholder={player?.artist || t.importArtistPlaceholder}
            />
          </div>
        </div>

        <textarea
          className="textarea"
          rows={8}
          value={importText}
          onChange={(e) => onImportTextChange(e.target.value)}
          placeholder={t.importTextareaPlaceholder}
        />
        <div
          style={{
            display: "flex",
            justifyContent: "flex-end",
            marginTop: 10,
          }}
        >
          <button className="btn primary" onClick={onImportLrc}>
            <Upload size={14} /> {t.importAndSaveBtn}
          </button>
        </div>
      </div>
    </div>
  );
};
