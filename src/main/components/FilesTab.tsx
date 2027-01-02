import React from "react";
import { invokeAction } from "../invokeAction";
import { Ban, FolderOpen, Upload, X } from "lucide-react";

import { fmt, type Messages } from "../../shared/i18n";
import type { LoadedSong, PlayerSnapshot } from "../../shared/types";
import type { ImportSlotKind } from "../utils/playerHelpers";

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
  importSlot: ImportSlotKind;
  onImportSlotChange: (slot: ImportSlotKind) => void;
  importText: string;
  onImportTextChange: (v: string) => void;
  importRoma: string;
  onImportRomaChange: (v: string) => void;
  importTrans: string;
  onImportTransChange: (v: string) => void;
  onFileUpload: (e: React.ChangeEvent<HTMLInputElement>) => void;
  importBusy: boolean;
  onImportLrc: () => void;
  onMarkImportNoLyrics: () => void;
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
  importSlot,
  onImportSlotChange,
  importText,
  onImportTextChange,
  importRoma,
  onImportRomaChange,
  importTrans,
  onImportTransChange,
  onFileUpload,
  importBusy,
  onImportLrc,
  onMarkImportNoLyrics,
  t,
}) => {
  const fileInputRef = React.useRef<HTMLInputElement | null>(null);
  const activeImportVal =
    importSlot === "roma"
      ? importRoma
      : importSlot === "trans"
        ? importTrans
        : importText;
  const setActiveImportVal =
    importSlot === "roma"
      ? onImportRomaChange
      : importSlot === "trans"
        ? onImportTransChange
        : onImportTextChange;
  const activeImportPlaceholder =
    importSlot === "roma"
      ? t.importRomaPlaceholder
      : importSlot === "trans"
        ? t.importTransPlaceholder
        : t.importTextareaPlaceholder;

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
                  invokeAction("open_path_in_explorer", {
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
              <button className="btn" onClick={onReloadRaw}>
                {t.reloadRaw}
              </button>
              <button className="btn" onClick={onCopyRawContent}>
                {t.copyAllBtn}
              </button>
              <button
                className="btn primary"
                disabled={rawBusy || !rawContent.trim()}
                onClick={onSaveRawFile}
              >
                {t.saveAndReloadBtn}
              </button>
            </div>
          </div>
        </div>
      )}

      <fieldset disabled={importBusy} className="card" style={{ minWidth: 0, marginInline: 0 }}>
        <div className="card-title">
          <span>{t.importCardTitle}</span>
          <button className="btn sm" type="button" onClick={() => fileInputRef.current?.click()}>
            <Upload size={12} /> {t.pickLocalFileBtn}
          </button>
          <input
            ref={fileInputRef}
            type="file"
            multiple
            accept=".lrc,.qrc,.txt"
            hidden
            onChange={onFileUpload}
          />
        </div>

        <div className="settings-grid" style={{ marginBottom: 10 }}>
          <div className="field">
            <label>{t.importTitleLabel}</label>
            <input
              className="input"
              value={importTitle}
              onChange={(e) => onImportTitleChange(e.target.value)}
              placeholder={(player?.connected ? player.title : "") || t.importTitlePlaceholder}
            />
          </div>
          <div className="field">
            <label>{t.importArtistLabel}</label>
            <input
              className="input"
              value={importArtist}
              onChange={(e) => onImportArtistChange(e.target.value)}
              placeholder={(player?.connected ? player.artist : "") || t.importArtistPlaceholder}
            />
          </div>
        </div>

        <div
          className="file-tabs"
          style={{ justifyContent: "space-between", alignItems: "center" }}
        >
          <div style={{ display: "flex", gap: 6, flexWrap: "wrap" }}>
            {(
              [
                ["lyric", t.importSlotLyric, Boolean(importText.trim())],
                ["roma", t.importSlotRoma, Boolean(importRoma.trim())],
                ["trans", t.importSlotTrans, Boolean(importTrans.trim())],
              ] as [ImportSlotKind, string, boolean][]
            ).map(([slot, label, hasData]) => (
              <button
                key={slot}
                type="button"
                className={`btn sm ${importSlot === slot ? "primary" : ""}`}
                onClick={() => onImportSlotChange(slot)}
              >
                {label}
                {hasData ? " ✓" : ""}
              </button>
            ))}
          </div>
          {activeImportVal.trim() && (
            <button
              type="button"
              className="btn sm"
              onClick={() => setActiveImportVal("")}
            >
              <X size={12} /> {t.importClearSlot}
            </button>
          )}
        </div>

        <textarea
          className="textarea"
          rows={8}
          value={activeImportVal}
          onChange={(e) => setActiveImportVal(e.target.value)}
          placeholder={activeImportPlaceholder}
        />
        <div
          style={{
            display: "flex",
            justifyContent: "flex-end",
            gap: 8,
            marginTop: 10,
          }}
        >
          <button
            type="button"
            className="btn"
            disabled={!(importTitle.trim() || (player?.connected && player.title))}
            onClick={onMarkImportNoLyrics}
          >
            <Ban size={14} /> {t.markNoLyricsBtn}
          </button>
          <button className="btn primary" onClick={onImportLrc}>
            <Upload size={14} /> {t.importAndSaveBtn}
          </button>
        </div>
      </fieldset>
    </div>
  );
};
