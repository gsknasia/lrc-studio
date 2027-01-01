import { invoke } from "@tauri-apps/api/core";

const MAX_COVER_CACHE = 24;

// Deduplicate in-flight & recent `resolve_album_cover` calls across rapid SMTC snapshots
// (`player-tick` -> `player-meta-updated` -> `song-loaded`) so lookups never restart mid-flight.
const coverLookupCache = new Map<string, Promise<string[]>>();

export function clearCoverMemoryCache() {
  coverLookupCache.clear();
}

export function fetchCoverCandidates(
  source: string,
  title: string,
  artist: string,
  album: string,
  appId: string,
  hasThumbnail: boolean,
): Promise<string[]> {
  const key = JSON.stringify([hasThumbnail, source, appId, title, artist, album]);
  const cached = coverLookupCache.get(key);
  if (cached) return cached;
  const req = invoke<string[]>("resolve_album_cover", {
    source, title, artist, album, appId, hasThumbnail,
  })
    .then((list) => {
      if (!list?.length && coverLookupCache.get(key) === req) coverLookupCache.delete(key);
      return list ?? [];
    })
    .catch(() => {
      if (coverLookupCache.get(key) === req) coverLookupCache.delete(key);
      return [];
    });
  if (coverLookupCache.size >= MAX_COVER_CACHE) {
    const oldest = coverLookupCache.keys().next().value;
    if (oldest !== undefined) coverLookupCache.delete(oldest);
  }
  coverLookupCache.set(key, req);
  return req;
}
