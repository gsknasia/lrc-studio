import { useEffect, useRef, useState } from "react";
import { confirm as confirmDialog } from "@tauri-apps/plugin-dialog";
import { invoke } from "@tauri-apps/api/core";

import { fmt, type Messages } from "../../shared/i18n";
import type { LoadedSong } from "../../shared/types";
import type { RawFileKind } from "../components/FilesTab";
import type { EditingRubyState } from "../components/LyricsTab";
import type { TabId } from "../components/Sidebar";

const normalizeNewlines = (text: string) => text.replace(/\r\n?/g, "\n");

interface Options {
  t: Messages;
  song: LoadedSong | null;
  syncAfterEdit: (song: LoadedSong) => void;
  tab: TabId;
  setTab: (tab: TabId) => void;
  showToast: (message: string) => void;
}

export function useLyricsEditor({
  t, song, syncAfterEdit, tab, setTab, showToast,
}: Options) {
  // Raw file drafts are scoped to the song and companion file.
  const [rawKind, setRawKind] = useState<RawFileKind>("trans");
  const rawKey = JSON.stringify([song?.folder_path, rawKind]);
  type Draft = { original: string; text: string };
  const drafts = useRef(new Map<string, Draft>());
  const draftKey = "lrcstudio:draft:" + rawKey;
  const draftWarning = useRef(false);
  const updateDraft = (value?: Draft) => {
    if (value) drafts.current.set(rawKey, value);
    else drafts.current.delete(rawKey);
    try {
      if (value) localStorage.setItem(draftKey, JSON.stringify(value));
      else localStorage.removeItem(draftKey);
      draftWarning.current = false;
    } catch {
      if (!draftWarning.current) showToast(t.draftUnavailable);
      draftWarning.current = true;
    }
  };
  const [raw, setRaw] = useState<{ key: string; draft: Draft } | null>(null);
  const [reloadToken, setReloadToken] = useState(0);
  const [saving, setSaving] = useState(false);
  const draft = raw?.key === rawKey ? raw.draft : null;
  const rawContent = draft?.text ?? "";
  const setRawContent = (text: string) => {
    if (!draft || saving) return;
    const next = { ...draft, text };
    updateDraft(normalizeNewlines(text) === normalizeNewlines(draft.original) ? undefined : next);
    setRaw({ key: rawKey, draft: next });
  };
  // Ruby inline edit modal
  const [editingRuby, setEditingRuby] = useState<EditingRubyState | null>(null);
  const busy = useRef(false);
  const reloadingRaw = useRef(false);
  const rawKeyRef = useRef(rawKey);
  rawKeyRef.current = rawKey;
  const folder = song?.folder_path;
  const context = useRef({ folder, tab });
  context.current = { folder, tab };
  useEffect(() => {
    setEditingRuby(null);
  }, [folder]);
  useEffect(() => {
    if (tab !== "files" || !song) {
      setRaw(null);
      return;
    }
    setRaw(current => (current?.key === rawKey ? current : null));
    let cached = drafts.current.get(rawKey);
    if (!cached) {
      try {
        const stored = JSON.parse(localStorage.getItem(draftKey) ?? "null");
        if (typeof stored?.text === "string" && typeof stored?.original === "string") {
          if (normalizeNewlines(stored.text) === normalizeNewlines(stored.original)) {
            localStorage.removeItem(draftKey);
          } else {
            cached = { text: stored.text, original: stored.original };
            drafts.current.set(rawKey, cached);
            showToast(t.draftRestored);
          }
        }
      } catch {
        showToast(t.draftUnavailable);
      }
    }
    if (cached) {
      setRaw({ key: rawKey, draft: cached });
      return;
    }
    let active = true;
    invoke<string>("read_raw_companion_file", {
      fileKind: rawKind,
      folderPath: song.folder_path,
    }).then((text) => {
      if (active && !drafts.current.has(rawKey)) setRaw({ key: rawKey, draft: { original: text, text } });
    }).catch((error) => {
      if (active) showToast(String(error));
    });
    return () => { active = false; };
  }, [tab, rawKey, song, reloadToken]);

  const companionWarnings = song?.read_warnings?.join("\n");
  useEffect(() => {
    if (companionWarnings) showToast(fmt(t.companionWarning, { err: companionWarnings }));
  }, [companionWarnings, song?.folder_path]);

  const handleToggleNoLyrics = async (next: boolean) => {
    if (busy.current) return;
    busy.current = true;
    try {
      const reloaded = await invoke<LoadedSong>("set_song_no_lyrics", {
        noLyrics: next,
        folderPath: song?.folder_path ?? null,
        title: null,
        artist: null,
      });
      const sameTarget =
        folder === context.current.folder ||
        (!folder && context.current.folder === reloaded.folder_path);
      if (!sameTarget) return;
      syncAfterEdit(reloaded);
      showToast(next ? t.toastMarkedNoLyrics : t.toastUnmarkedNoLyrics);
    } catch (e) {
      if (folder !== context.current.folder) return;
      showToast(fmt(t.toastNoLyricsFailed, { err: String(e) }));
    } finally {
      busy.current = false;
    }
  };

  const handleSaveRawFile = async () => {
    if (!song || !draft || saving || !rawContent.trim()) return;
    if (busy.current) return;
    setSaving(true);
    busy.current = true;
    try {
      const result = await invoke<{song: LoadedSong | null; reload_warning: string | null}>("save_raw_companion_file", {
        fileKind: rawKind,
        content: rawContent,
        original: draft.original,
        folderPath: song.folder_path,
      });
      updateDraft();
      setRaw(current => current?.key === rawKey
        ? { key: rawKey, draft: { original: rawContent, text: rawContent } }
        : current);
      if (folder !== context.current.folder) return;
      if (result.song) syncAfterEdit(result.song);
      showToast([fmt(t.toastSavedRaw, { kind: rawKind }), result.reload_warning].filter(Boolean).join(" — "));
    } catch (e) {
      if (folder !== context.current.folder) return;
      showToast(fmt(t.toastSaveFailed, { err: String(e) }));
    } finally {
      busy.current = false;
      setSaving(false);
    }
  };

  const handleRegenerateRuby = async (forceJapanese: boolean) => {
    if (!song) return;
    if (busy.current) return;
    busy.current = true;
    try {
      const reloaded = await invoke<LoadedSong>("regenerate_ruby", {
        forceJapanese,
        folderPath: song.folder_path,
      });
      if (folder !== context.current.folder) return;
      syncAfterEdit(reloaded);
      showToast(t.toastRegeneratedRuby);
    } catch (e) {
      if (folder !== context.current.folder) return;
      showToast(fmt(t.toastRegenerateRubyFailed, { err: String(e) }));
    } finally {
      busy.current = false;
    }
  };

  const handleRegenerateRomaji = async () => {
    if (!song) return;
    if (busy.current) return;
    busy.current = true;
    try {
      const reloaded = await invoke<LoadedSong>("regenerate_romaji", {
        folderPath: song.folder_path,
      });
      if (folder !== context.current.folder) return;
      syncAfterEdit(reloaded);
      showToast(t.toastRegeneratedRomaji);
    } catch (e) {
      if (folder !== context.current.folder) return;
      showToast(fmt(t.toastRegenerateRomajiFailed, { err: String(e) }));
    } finally {
      busy.current = false;
    }
  };

  const handleFixMismatchLine = async (lineIndex: number) => {
    if (!song) return;
    if (busy.current) return;
    busy.current = true;
    try {
      const reloaded = await invoke<LoadedSong>("regenerate_single_line_ruby", {
        lineIndex,
        folderPath: song.folder_path,
      });
      if (folder !== context.current.folder) return;
      syncAfterEdit(reloaded);
      showToast(fmt(t.toastFixedLineRuby, { line: lineIndex + 1 }));
    } catch (e) {
      if (folder !== context.current.folder) return;
      showToast(fmt(t.toastFixFailed, { err: String(e) }));
    } finally {
      busy.current = false;
    }
  };

  const handleSaveRubyModal = async () => {
    if (!editingRuby || !song || song.folder_path !== editingRuby.folderPath) return;
    if (song.lines.find(line => line.index === editingRuby.lineIndex)?.text !== editingRuby.lineText) {
      setEditingRuby(null);
      showToast(t.rubyNeedsFixBadge);
      return;
    }
    if (busy.current) return;
    busy.current = true;
    try {
      const reloaded = await invoke<LoadedSong>("update_ruby_span", {
        lineIndex: editingRuby.lineIndex,
        charStart: editingRuby.ruby.char_start,
        charEnd: editingRuby.ruby.char_end,
        newReading: editingRuby.newReading.trim(),
        saveToGlobalDict: editingRuby.saveGlobal,
        folderPath: editingRuby.folderPath,
      });
      if (folder !== context.current.folder) return;
      syncAfterEdit(reloaded);
      setEditingRuby(active => active === editingRuby ? null : active);
      showToast(t.toastUpdatedRuby);
    } catch (e) {
      if (folder !== context.current.folder) return;
      showToast(fmt(t.toastUpdateRubyFailed, { err: String(e) }));
    } finally {
      busy.current = false;
    }
  };

  const handleExportTransTemplate = async () => {
    if (!song) return;
    if (busy.current) return;
    busy.current = true;
    try {
      const res = await invoke<{
        path: string;
        content: string;
        song?: LoadedSong | null;
      }>("export_translation_template", { folderPath: song.folder_path });
      if (folder !== context.current.folder || tab !== context.current.tab) return;
      if (res.song) syncAfterEdit(res.song);
      setTab("files");
      setRawKind("trans");

      let copied = false;
      try {
        await navigator.clipboard.writeText(res.content);
        copied = true;
      } catch {
        copied = false;
      }
      showToast(
        copied
          ? t.toastExportedAndCopied
          : fmt(t.toastExportedPath, { path: res.path }),
      );
    } catch (e) {
      if (folder !== context.current.folder) return;
      showToast(fmt(t.toastExportFailed, { err: String(e) }));
    } finally {
      busy.current = false;
    }
  };

  const handleCopyRawContent = async () => {
    if (!rawContent.trim()) {
      showToast(t.toastEmptyCannotCopy);
      return;
    }
    try {
      await navigator.clipboard.writeText(rawContent);
      showToast(fmt(t.toastCopiedRaw, { kind: rawKind }));
    } catch (e) {
      showToast(fmt(t.toastCopyFailed, { err: String(e) }));
    }
  };

  const reloadRaw = () => {
    if (saving || reloadingRaw.current) return;
    const keyAtStart = rawKeyRef.current;
    reloadingRaw.current = true;
    const run = async () => {
      try {
        if (drafts.current.has(keyAtStart)) {
          const ok = await confirmDialog(t.discardDraft, { kind: "warning" }).catch(() => false);
          if (!ok || keyAtStart !== rawKeyRef.current) return;
        }
        if (keyAtStart !== rawKeyRef.current) return;
        updateDraft();
        setRaw(null);
        setReloadToken(n => n + 1);
      } finally {
        reloadingRaw.current = false;
      }
    };
    void run();
  };

  return {
    rawKind, setRawKind, saving, draft, rawContent, setRawContent, editingRuby,
    setEditingRuby, handleToggleNoLyrics, handleSaveRawFile, handleRegenerateRuby,
    handleRegenerateRomaji, handleFixMismatchLine, handleSaveRubyModal,
    handleExportTransTemplate, handleCopyRawContent, reloadRaw,
  };
}
