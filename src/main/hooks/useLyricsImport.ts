import React, { useEffect, useRef, useState } from "react";
import { confirm as confirmImport } from "@tauri-apps/plugin-dialog";
import { invoke } from "@tauri-apps/api/core";

import { fmt, type Messages } from "../../shared/i18n";
import type { LoadedSong, PlayerSnapshot } from "../../shared/types";
import type { TabId } from "../components/Sidebar";
import {
  classifyImportFileKind,
  matchesPlayingTrack,
  parseFileNameMeta,
  type ImportSlotKind,
} from "../utils/playerHelpers";

interface Options {
  t: Messages;
  player: PlayerSnapshot | null;
  setEditingSong: React.Dispatch<React.SetStateAction<LoadedSong | null>>;
  setManualPlayingOverride: (value: boolean) => void;
  selectionId: React.MutableRefObject<number>;
  setTab: (tab: TabId) => void;
  showToast: (message: string) => void;
}

export function useLyricsImport({
  t, player, setEditingSong, setManualPlayingOverride, selectionId,
  setTab, showToast,
}: Options) {
  const [importSlot, setImportSlot] = useState<ImportSlotKind>("lyric");
  const [importText, setImportText] = useState("");
  const [importRoma, setImportRoma] = useState("");
  const [importTrans, setImportTrans] = useState("");
  const [importTitle, setImportTitleRaw] = useState("");
  const [importArtist, setImportArtistRaw] = useState("");
  const [importBusy, setImportBusy] = useState(false);

  // Track whether the user explicitly typed title/artist vs. auto-prefilled from SMTC player,
  // so uploaded file / QRC metadata overrides auto-prefill while explicit manual edits always win.
  const titleEditedManually = useRef(false);
  const artistEditedManually = useRef(false);

  const setImportTitle = (val: string) => {
    titleEditedManually.current = val.trim().length > 0;
    setImportTitleRaw(val);
  };
  const setImportArtist = (val: string) => {
    artistEditedManually.current = val.trim().length > 0;
    setImportArtistRaw(val);
  };


  const importing = useRef(false);
  const uploadId = useRef(0);
  const handleImportLrc = async () => {
    if (importing.current) return;
    if (!importText.trim()) {
      showToast(t.toastPasteLrcFirst);
      return;
    }
    const activeTitle = player?.connected ? player.title : "";
    const activeArtist = player?.connected ? player.artist : "";
    const title =
      importTitle.trim() || activeTitle || t.manualImportDefaultTitle;
    const artist = importArtist.trim() || (title.trim().toLocaleLowerCase() === activeTitle.trim().toLocaleLowerCase() ? activeArtist : "");
    const request = ++selectionId.current;
    importing.current = true;
    setImportBusy(true);
    try {
      const args = {
        rawContent: importText,
        title,
        artist,
        rawRoma: importRoma.trim() ? importRoma : null,
        rawTrans: importTrans.trim() ? importTrans : null,
      };
      type ImportResult = { song: LoadedSong; published: boolean };
      let result: ImportResult;
      try {
        result = await invoke<ImportResult>("import_local_lrc", { ...args, allowPartial: false });
      } catch (err) {
        const message = String(err);
        if (message.startsWith("NO_MATCH:")) {
          showToast(fmt(t.noMatchingRows, { file: message.slice(9) }));
          return;
        }
        if (!message.startsWith("PARTIAL:")) throw err;
        if (!await confirmImport(fmt(t.partialImport, { rows: message.slice(8) }), { kind: "warning" })) return;
        if (request !== selectionId.current) return;
        result = await invoke<ImportResult>("import_local_lrc", { ...args, allowPartial: true });
      }
      const selectionStillCurrent = request === selectionId.current;
      const { song: loaded, published } = result;
      setImportText("");
      setImportRoma("");
      setImportTrans("");
      setImportSlot("lyric");
      setImportTitleRaw(activeTitle);
      setImportArtistRaw(activeArtist);
      titleEditedManually.current = false;
      artistEditedManually.current = false;
      if (selectionStillCurrent) {
        setEditingSong(published ? null : loaded);
        if (published) setManualPlayingOverride(Boolean(player?.connected && player.title && !matchesPlayingTrack(player, loaded.meta)));
        setTab("lyrics");
      } // A competing selection must not hide the fact that the import was saved.
      if (loaded.read_warnings?.length) {
        showToast(`${t.toastImported}（${loaded.read_warnings.join("；")}）`);
      } else {
        showToast(t.toastImported);
      }
    } catch (e) {
      if (request === selectionId.current) showToast(fmt(t.toastImportFailed, { err: String(e) }));
    } finally {
      importing.current = false;
      setImportBusy(false);
    }
  };

  const handleFileUpload = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const picked = Array.from(e.target.files ?? []);
    e.target.value = "";
    if (picked.length === 0) return;

    if (importing.current) return;
    importing.current = true;
    setImportBusy(true);
    const request = ++uploadId.current;
    const staged = new Map<ImportSlotKind, string>();
    let nextTitle = importTitle;
    let nextArtist = importArtist;
    let fileInferredTitle = false;
    let fileInferredArtist = false;
    const loadedLabels: string[] = [];
    let lastLoadedSlot: ImportSlotKind | null = null;

    try {
      if (picked.length > 3) throw new Error(t.duplicateSlot);
      for (const file of picked) {
        if (file.size > 4 * 1024 * 1024) {
          throw new Error(`${file.name}: File exceeds 4 MiB`);
        }
        const guessed = parseFileNameMeta(file.name);
        const classified = classifyImportFileKind(file.name);
        const targetSlot: ImportSlotKind =
          classified.explicit || picked.length > 1
            ? classified.kind
            : importSlot;

        if (staged.has(targetSlot)) throw new Error(t.duplicateSlot);
        const isQrc = /\.qrc$/i.test(file.name);
        const buf = await file.arrayBuffer();
        const bytes = new Uint8Array(buf);
        let hasBinary = false;
        for (let i = 0; i < Math.min(bytes.length, 256); i++) {
          const b = bytes[i];
          if (b === 0 || b < 0x09 || (b > 0x0d && b < 0x20)) {
            hasBinary = true;
            break;
          }
        }

        const utf16 =
          bytes[0] === 0xff && bytes[1] === 0xfe
            ? "utf-16le"
            : bytes[0] === 0xfe && bytes[1] === 0xff
              ? "utf-16be"
              : null;

        let contentText = "";
        let metaTitle: string | undefined = guessed.title;
        let metaArtist: string | undefined = guessed.artist;

        if (!utf16 && (isQrc || hasBinary)) {
          const res = await invoke<{
            content: string;
            title?: string | null;
            artist?: string | null;
            album?: string | null;
            line_count: number;
            is_verbatim: boolean;
          }>("decrypt_local_qrc", { bytes: Array.from(bytes) });
          contentText = res.content;
          if (res.title) metaTitle = res.title;
          if (res.artist) metaArtist = res.artist;
        } else {
          contentText = new TextDecoder(utf16 ?? "utf-8", {
            fatal: true,
          }).decode(bytes);
        }

        if (request !== uploadId.current) return;
        staged.set(targetSlot, contentText);
        loadedLabels.push(targetSlot === "roma" ? t.importSlotRoma : targetSlot === "trans" ? t.importSlotTrans : t.importSlotLyric);
        lastLoadedSlot = targetSlot;

        if (!titleEditedManually.current && !fileInferredTitle && metaTitle) {
          nextTitle = metaTitle;
          if (!metaArtist && !artistEditedManually.current && !fileInferredArtist) nextArtist = "";
          fileInferredTitle = true;
        }
        if (!artistEditedManually.current && !fileInferredArtist && metaArtist) {
          nextArtist = metaArtist;
          fileInferredArtist = true;
        }
      }

      if (request !== uploadId.current) return;
      for (const [kind, value] of staged) {
        if (kind === "lyric") setImportText(value);
        else if (kind === "roma") setImportRoma(value);
        else setImportTrans(value);
      }
      setImportTitleRaw(nextTitle);
      setImportArtistRaw(nextArtist);
      if (picked.length > 1) {
        setImportSlot("lyric");
      } else if (lastLoadedSlot) {
        setImportSlot(lastLoadedSlot);
      }

      if (loadedLabels.length > 0) {
        showToast(
          fmt(t.toastQrcMultiLoaded, { summary: loadedLabels.join(" + ") }),
        );
      }
    } catch (err) {
      if (request === uploadId.current) showToast(fmt(t.toastImportFailed, { err: String(err) }));
    } finally {
      importing.current = false;
      if (request === uploadId.current) setImportBusy(false);
    }
  };

  const handleMarkImportNoLyrics = async () => {
    const activeTitle = player?.connected ? player.title : "";
    const activeArtist = player?.connected ? player.artist : "";
    const title = (importTitle.trim() || activeTitle || "").trim();
    const artist = (importArtist.trim() || (title.toLocaleLowerCase() === activeTitle.trim().toLocaleLowerCase() ? activeArtist : "")).trim();
    if (!title || importing.current) return;
    importing.current = true;
    setImportBusy(true);
    const request = ++selectionId.current;
    try {
      const reloaded = await invoke<LoadedSong>("set_song_no_lyrics", {
        noLyrics: true,
        folderPath: null,
        title,
        artist,
      });
      if (request !== selectionId.current) return;
      if (player?.connected && matchesPlayingTrack(player, reloaded.meta)) {
        setEditingSong(null);
        setManualPlayingOverride(false);
      } else {
        setEditingSong(reloaded);
      }
      showToast(t.toastMarkedNoLyrics);
      setTab("lyrics");
    } catch (e) {
      if (request === selectionId.current) showToast(fmt(t.toastNoLyricsFailed, { err: String(e) }));
    } finally {
      importing.current = false;
      setImportBusy(false);
    }
  };

  useEffect(() => {
    if (importText || importTrans || importRoma || importBusy) return;
    const connected = Boolean(player?.connected && player.title);
    if (!titleEditedManually.current) setImportTitleRaw(connected ? player!.title : "");
    if (!artistEditedManually.current) setImportArtistRaw(connected ? player!.artist : "");
  }, [player?.connected, player?.title, player?.artist, importText, importTrans, importRoma, importBusy]);

  return {
    importSlot, setImportSlot, importText, setImportText, importRoma, setImportRoma,
    importTrans, setImportTrans, importTitle, setImportTitle, importArtist,
    setImportArtist, importBusy, handleImportLrc, handleFileUpload,
    handleMarkImportNoLyrics,
  };
}
