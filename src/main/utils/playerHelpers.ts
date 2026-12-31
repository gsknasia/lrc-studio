export { detectPlayerKeyClient, getPlayerOffsetFromSettings } from "../../shared/player";

// Keep the same ASCII case folding and missing-artist fallback as Rust.
function trackPart(text: string): string {
  return text.trim().replace(/[A-Z]/g, c => c.toLowerCase());
}

type Track = { title: string; artist: string; album?: string; duration_ms?: number; app_id?: string; connected?: boolean };

export function playerTrackKey(track: Track): string {
  // Keep the same recording identity as Rust's RecordingKey, with the
  // connection state too so disconnect/reconnect invalidates old selections.
  return JSON.stringify([track.connected ?? true, track.app_id ?? "", track.title, track.artist, track.album ?? ""]);
}

export function matchesPlayingTrack(player: Track | null, track: Track): boolean {
  if (!player?.title.trim() || trackPart(player.title) !== trackPart(track.title)) {
    return false;
  }
  const a = trackPart(player.artist);
  const b = trackPart(track.artist);
  if (a && b && a !== b) return false;
  const albumA = trackPart(player.album ?? "");
  const albumB = trackPart(track.album ?? "");
  if (albumA && albumB && albumA !== albumB) return false;
  const durationA = player.duration_ms ?? 0;
  const durationB = track.duration_ms ?? 0;
  return durationA <= 0 || durationB <= 0 || Math.abs(durationA - durationB) <= 15000;
}

const GENERIC_ARTIST_RE =
  /^(?:various\s*artists?|various|v\.?\s*a\.?|unknown(?:\s*artist)?|群星|华语群星|欧美群星|日本群星|日韩群星|韩国群星|纯音乐群星|网络群星|动漫群星|影视群星|合辑|未知歌手|未知艺术家|佚名)$/i;

export function buildLyricSearchBoxText(title: string, artist: string): string {
  const primary = artist.split(/[/／、&,＆;×]/).map(part => part.trim())
    .find(part => part.length > 0 && !GENERIC_ARTIST_RE.test(part));
  return primary ? `${title.trim()} ${primary}` : title.trim();
}

export function buildCleanSearchBoxText(title: string, artist: string): string {
  let cleanTitle = title
    .replace(
      /\s*[(\[（【]\s*(?:feat\.?|ft\.?|featuring|prod\.?|cv\s*[:：]|with\s+)[^)\]）】]*[)\]）】]/gi,
      "",
    )
    .replace(/\s*[(（][^()（）]{3,}[)）]\s*$/, "")
    .trim();
  if (!cleanTitle) cleanTitle = title.trim();

  const firstArtist = artist
    .split(/[/、&,;×]/)
    .map((part) =>
      part.replace(/\s*[(\[（【][^)\]）】]*[)\]）】]/g, "").trim(),
    )
    .find((t) => t.length > 0 && !GENERIC_ARTIST_RE.test(t));

  return firstArtist ? `${cleanTitle} ${firstArtist}` : cleanTitle;
}

export type ImportSlotKind = "lyric" | "roma" | "trans";

/**
 * Auto-classify QQ Music local cache QRC / LRC filenames:
 * - `*_qmRoma.qrc` / `*qmRoma.qrc` -> `"roma"` (romaji / transliteration)
 * - `*_qmts.qrc` / `*qmts.qrc` -> `"trans"` (translation)
 * - `*_qm.qrc` / `*qm.qrc` / other -> `"lyric"` (main verbatim/line lyrics)
 */
export function classifyImportFileKind(
  fileName: string,
): { kind: ImportSlotKind; explicit: boolean } {
  const stem = fileName.replace(/\.(lrc|qrc|txt)$/i, "").trim();
  if (/(?:^|[_\-\s])qmroma$/i.test(stem) || /qmroma$/i.test(stem)) {
    return { kind: "roma", explicit: true };
  }
  if (/(?:^|[_\-\s])qmts$/i.test(stem) || /qmts$/i.test(stem)) {
    return { kind: "trans", explicit: true };
  }
  if (/(?:^|[_\-\s])qm$/i.test(stem)) {
    return { kind: "lyric", explicit: true };
  }
  return { kind: "lyric", explicit: false };
}

export function parseFileNameMeta(fileName: string): {
  artist?: string;
  title?: string;
} {
  const stem = fileName
    .replace(/\.(lrc|qrc|txt)$/i, "")
    .replace(/\s*-\s*_?qm(?:roma|ts)?$/i, "")
    .replace(/_?qm(?:roma|ts)$/i, "")
    .replace(/_qm$/i, "")
    .replace(/\s*-\s*\d+\s*$/i, "")
    .trim();
  if (!stem) return {};
  const sepIdx = stem.indexOf(" - ");
  if (sepIdx > 0) {
    const artist = stem.slice(0, sepIdx).trim();
    const title = stem.slice(sepIdx + 3).trim();
    return { artist: artist || undefined, title: title || undefined };
  }
  return { title: stem };
}
