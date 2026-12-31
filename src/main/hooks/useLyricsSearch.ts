import type { SearchOverrides } from "../components/SearchTab";
import React, { useEffect, useRef, useState } from "react";
import { confirm as confirmBind } from "@tauri-apps/plugin-dialog";
import { invoke } from "@tauri-apps/api/core";

import { fmt, type Messages } from "../../shared/i18n";
import type {
  LoadedSong,
  LyricPreviewPayload,
  PlayerSnapshot,
  SearchCandidate,
} from "../../shared/types";
import type { TabId } from "../components/Sidebar";
import { buildLyricSearchBoxText } from "../utils/playerHelpers";

interface Options {
  t: Messages;
  player: PlayerSnapshot | null;
  setEditingSong: React.Dispatch<React.SetStateAction<LoadedSong | null>>;
  setManualPlayingOverride: (value: boolean) => void;
  selectionId: React.MutableRefObject<number>;
  setTab: (tab: TabId) => void;
  showToast: (message: string) => void;
}

export function useLyricsSearch({
  t, player, setEditingSong, setManualPlayingOverride, selectionId, setTab, showToast,
}: Options) {
  // Search tab state
  const [searchQuery, setSearchQuery] = useState("");
  const [searching, setSearching] = useState(false);
  const [candidates, setCandidates] = useState<SearchCandidate[]>([]);
  const [applyingId, setApplyingId] = useState<string | null>(null);
  const [expandedPreviewKey, setExpandedPreviewKey] = useState<string | null>(
    null,
  );
  const [previewLoadingKey, setPreviewLoadingKey] = useState<string | null>(
    null,
  );
  const [previewCache, setPreviewCache] = useState<
    Record<string, LyricPreviewPayload>
  >({});

  const applying = useRef(false);
  const searchRevision = useRef(0);
  const previewRevision = useRef(0);

  const clearPreview = () => {
    previewRevision.current++;
    setExpandedPreviewKey(null);
    setPreviewLoadingKey(null);
    setPreviewCache({});
  };

  const handleSearch = async () => {
    if (!searchQuery.trim()) return;
    const request = ++searchRevision.current;
    setSearching(true);
    clearPreview();
    try {
      const res = await invoke<SearchCandidate[]>("search_lyrics_online", {
        query: searchQuery.trim(),
      });
      if (request !== searchRevision.current) return;
      setCandidates(res);
      if (res.length === 0) showToast(t.toastNoSearchResults);
    } catch (e) {
      if (request !== searchRevision.current) return;
      showToast(fmt(t.toastSearchFailed, { err: String(e) }));
    } finally {
      if (request === searchRevision.current) setSearching(false);
    }
  };

  const handleTogglePreview = async (cand: SearchCandidate) => {
    const request = ++previewRevision.current;
    setPreviewLoadingKey(null);
    const key = `${cand.source}:${cand.source_id}`;
    if (expandedPreviewKey === key) {
      setExpandedPreviewKey(null);
      return;
    }
    setExpandedPreviewKey(key);
    if (previewCache[key]) return;
    setPreviewLoadingKey(key);
    try {
      const payload = await invoke<LyricPreviewPayload>(
        "preview_search_candidate",
        { candidate: cand },
      );
      if (request !== previewRevision.current) return;
      setPreviewCache((prev) => {
        const next: Record<string, LyricPreviewPayload> = { ...prev, [key]: payload };
        const keys = Object.keys(next);
        if (keys.length > 8) {
          delete next[keys[0]];
        }
        return next;
      });
    } catch (e) {
      if (request !== previewRevision.current) return;
      showToast(fmt(t.toastPreviewFailed, { err: String(e) }));
      setExpandedPreviewKey(null);
    } finally {
      if (request === previewRevision.current) setPreviewLoadingKey(null);
    }
  };

  const handleApplyCandidate = async (
    cand: SearchCandidate,
    overrides: SearchOverrides,
    bindToPlaying?: boolean,
  ) => {
    if (applying.current) return;
    applying.current = true;
    const request = ++selectionId.current;
    const shouldBind =
      bindToPlaying !== undefined
        ? bindToPlaying && Boolean(player?.connected && player?.title)
        : Boolean(player?.connected && player?.title);
    const expectedTrack =
      shouldBind && player?.connected && player.title
        ? {
            app_id: player.app_id,
            title: player.title,
            artist: player.artist,
            album: player.album,
          }
        : null;
    setApplyingId(`${cand.source}:${cand.source_id}`);
    try {
      const args = {
        candidate: cand,
        ...overrides,
        bindToCurrentTrack: shouldBind,
        expectedTrack,
      };
      let loaded: LoadedSong;
      try {
        loaded = await invoke<LoadedSong>("apply_search_candidate", {
          ...args,
          forceBind: false,
        });
      } catch (err) {
        const msg = String(err);
        if (!msg.startsWith("MISMATCH_TARGET:")) throw err;
        const rawMismatch = msg.slice("MISMATCH_TARGET:".length);
        let playingLabel = rawMismatch;
        let reason = "";
        try {
          const mismatch = JSON.parse(rawMismatch);
          if (typeof mismatch.playing === "string") playingLabel = mismatch.playing;
          switch (mismatch.reason) {
            case "version": reason = t.bindMismatchVersion; break;
            case "title": reason = t.bindMismatchTitle; break;
            case "artist": reason = t.bindMismatchArtist; break;
            case "album": reason = fmt(t.bindMismatchAlbum, {
              candidate: String(mismatch.candidate_album ?? ""),
              playing: String(mismatch.playing_album ?? ""),
            }); break;
            case "duration": reason = fmt(t.bindMismatchDuration, {
              candidate: Math.round(Number(mismatch.candidate_duration_ms) / 1000),
              playing: Math.round(Number(mismatch.playing_duration_ms) / 1000),
            }); break;
            case "evidence": reason = t.bindMismatchEvidence; break;
          }
        } catch { /* old backend returned a plain label */ }
        const candLabel = cand.artist ? `${cand.title} — ${cand.artist}` : cand.title;
        const ok = await confirmBind(
          [reason, fmt(t.confirmBindMismatch, { candidate: candLabel, playing: playingLabel })].filter(Boolean).join("\n\n"),
          { kind: "warning" },
        );
        if (!ok || request !== selectionId.current) return;
        loaded = await invoke<LoadedSong>("apply_search_candidate", {
          ...args,
          forceBind: true,
        });
      }
      if (request !== selectionId.current) return;
      if (shouldBind || !player?.connected) {
        setEditingSong(null);
        setManualPlayingOverride(false);
        showToast(fmt(t.toastSwitchedSource, { source: cand.source }));
      } else {
        setEditingSong(loaded);
        showToast(fmt(t.toastSavedToLibraryOnly, { title: loaded.meta.title }));
      }
      setTab("lyrics");
    } catch (e) {
      if (request === selectionId.current) showToast(fmt(t.toastFetchFailed, { err: String(e) }));
    } finally {
      applying.current = false;
      setApplyingId(null);
    }
  };

  useEffect(() => {
    if (player?.title) setSearchQuery(buildLyricSearchBoxText(player.title, player.artist));
    searchRevision.current++;
    setSearching(false);
    setCandidates([]);
    clearPreview();
  }, [player?.connected, player?.app_id, player?.title, player?.artist, player?.album]);

  return {
    searchQuery, setSearchQuery, searching, candidates, applyingId,
    expandedPreviewKey, previewLoadingKey, previewCache, handleSearch,
    handleTogglePreview, handleApplyCandidate,
  };
}
