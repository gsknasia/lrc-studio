import { invoke } from "@tauri-apps/api/core";

const MAX_COVER_CACHE = 24;

// Deduplicate in-flight & recent `resolve_album_cover` calls across rapid SMTC snapshots
// (`player-tick` -> `player-meta-updated` -> `song-loaded`) so lookups never restart mid-flight.
const coverLookupCache = new Map<string, Promise<string[]>>();
const inFlightLookups = new Set<string>();
export function invalidatePendingCoverLookups() {
  for (const key of inFlightLookups) coverLookupCache.delete(key);
  inFlightLookups.clear();
}

export function clearCoverMemoryCache() {
  coverLookupCache.clear();
  inFlightLookups.clear();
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
      if (coverLookupCache.get(key) === req) {
        inFlightLookups.delete(key);
        if (!list?.length) coverLookupCache.delete(key);
      }
      return list ?? [];
    })
    .catch(() => {
      if (coverLookupCache.get(key) === req) { coverLookupCache.delete(key); inFlightLookups.delete(key); }
      return [];
    });
  if (coverLookupCache.size >= MAX_COVER_CACHE) {
    const oldest = coverLookupCache.keys().next().value;
    if (oldest !== undefined) coverLookupCache.delete(oldest);
  }
  coverLookupCache.set(key, req);
  inFlightLookups.add(key);
  return req;
}
