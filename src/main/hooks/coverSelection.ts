const neteaseCdn = /^https?:\/\/[\w.-]+\.music\.126\.net\//i;

// Preserve the exact release path and any unrelated CDN query parameters.
function neteaseImage(url: string, size?: number): string {
  try {
    const parsed = new URL(url);
    parsed.protocol = "https:";
    parsed.searchParams.delete("param");
    if (size) parsed.searchParams.set("param", size + "y" + size);
    return parsed.href;
  } catch {
    return url;
  }
}

export function highResCover(url: string): string {
  if (neteaseCdn.test(url)) return neteaseImage(url);
  if (/^https?:\/\/y\.gtimg\.cn\/music\/photo_new\/T002R(?:300x300|500x500)M000/i.test(url)) {
    return url.replace(/T002R(?:300x300|500x500)/i, "T002R800x800");
  }
  return url;
}

export function coverVariants(url: string): string[] {
  const variants = [highResCover(url)];
  if (neteaseCdn.test(url)) {
    for (const size of [1600, 1080, 800]) variants.push(neteaseImage(url, size));
  }
  if (/^https?:\/\/y\.gtimg\.cn\/music\/photo_new\/T002R(?:300x300|500x500|800x800)M000/i.test(url)) {
    // Keep the same QQ picture ID even when the resized object is absent.
    variants.push(url.replace(/T002R\d+x\d+M000/i, "T002M000"));
    variants.push(url.replace(/T002R\d+x\d+M000/i, "T002R500x500M000"));
  }
  variants.push(url);
  return [...new Set(variants)];
}

export function thumbCoverUrl(url: string): string {
  return neteaseCdn.test(url) ? neteaseImage(url, 64) : url;
}

export function rgbMeanAbsoluteError(a: Uint8ClampedArray, b: Uint8ClampedArray): number {
  const len = a.length;
  if (len !== b.length || len < 4 || len % 4) return Infinity;
  let sum = 0;
  let count = 0;
  for (let i = 0; i < len; i += 4) {
    if (a[i + 3] < 128 || b[i + 3] < 128) continue;
    sum += Math.abs(a[i] - b[i]) + Math.abs(a[i + 1] - b[i + 1]) + Math.abs(a[i + 2] - b[i + 2]);
    count += 3;
  }
  return count >= len * 3 / 8 ? sum / count : Infinity;
}

export interface VisualCandidateSample {
  url: string;
  mae: number;
  pixels: Uint8ClampedArray;
  /** Pearson RGB spatial correlation in [-1, 1], or NaN for near-solid flat images. */
  corr?: number;
}

/**
 * Computes normalized per-channel Pearson correlation across all opaque RGB pixels.
 * Centering R, G, and B independently ensures flat saturated covers (e.g. solid red) yield `NaN`
 * rather than a spurious `+1.0`, and spatially inverted color covers yield negative correlation.
 * Returns `NaN` if either image has very low spatial variance (near-solid minimalist cover),
 * letting callers enforce tighter MAE for flat covers while catching false dark/tinted matches.
 */
export function rgbPearsonCorrelation(a: Uint8ClampedArray, b: Uint8ClampedArray): number {
  const len = a.length;
  if (len !== b.length || len < 4 || len % 4) return NaN;
  let sumAR = 0, sumAG = 0, sumAB = 0;
  let sumBR = 0, sumBG = 0, sumBB = 0;
  let pixCount = 0;
  for (let i = 0; i < len; i += 4) {
    if (a[i + 3] < 128 || b[i + 3] < 128) continue;
    sumAR += a[i];
    sumAG += a[i + 1];
    sumAB += a[i + 2];
    sumBR += b[i];
    sumBG += b[i + 1];
    sumBB += b[i + 2];
    pixCount++;
  }
  if (pixCount < len / 8) return NaN;
  const meanAR = sumAR / pixCount;
  const meanAG = sumAG / pixCount;
  const meanAB = sumAB / pixCount;
  const meanBR = sumBR / pixCount;
  const meanBG = sumBG / pixCount;
  const meanBB = sumBB / pixCount;
  let num = 0;
  let varA = 0;
  let varB = 0;
  for (let i = 0; i < len; i += 4) {
    if (a[i + 3] < 128 || b[i + 3] < 128) continue;
    const daR = a[i] - meanAR, dbR = b[i] - meanBR;
    const daG = a[i + 1] - meanAG, dbG = b[i + 1] - meanBG;
    const daB = a[i + 2] - meanAB, dbB = b[i + 2] - meanBB;
    num += daR * dbR + daG * dbG + daB * dbB;
    varA += daR * daR + daG * daG + daB * daB;
    varB += dbR * dbR + dbG * dbG + dbB * dbB;
  }
  // Low-contrast / near-solid covers have unreliable spatial correlation.
  const minVar = pixCount * 3 * 36; // per-channel RMS stddev < 6
  if (varA < minVar || varB < minVar) return NaN;
  return num / Math.sqrt(varA * varB);
}

/**
 * High-precision visual similarity gate combining absolute RGB error and spatial correlation:
 * - Normal artwork: requires strong structural correlation (`corr >= 0.85` with `mae <= maxMae`,
 *   or `corr >= 0.94` with `mae <= 34` to tolerate minor CDN brightness/gamma shifts).
 * - Near-solid flat artwork (`corr` is `NaN`): requires ultra-tight `mae <= 8`.
 */
export function visualSimilarityPass(mae: number, corr: number | undefined, maxMae = 26): boolean {
  if (!Number.isFinite(mae)) return false;
  if (corr === undefined) return mae <= maxMae;
  if (!Number.isFinite(corr)) return mae <= Math.min(8, maxMae);
  if (corr >= 0.94 && mae <= Math.max(maxMae, 34)) return true;
  return mae <= maxMae && corr >= 0.85;
}

function visualRankDistance(mae: number, corr: number | undefined): number {
  if (corr === undefined) return mae;
  // Flat/near-solid covers have undefined spatial correlation; apply an uncertainty penalty
  // so failing flat covers never outrank genuine high-correlation artwork.
  if (!Number.isFinite(corr)) return mae + 12;
  return mae + (1 - Math.max(0, corr)) * 40;
}

function cdnTag(url: string): string {
  if (neteaseCdn.test(url)) return "ncm";
  if (/^https?:\/\/y\.gtimg\.cn\//i.test(url)) return "qq";
  return url;
}

/**
 * Normalizes catalog cover URLs so NetEase CDN shards (`p1`/`p2`, `?param=`) and QQ
 * `mid`/`pmid` (`_1` suffix) map to the same canonical asset key for UI matching.
 */
export function canonicalCoverAssetKey(raw: string): string {
  try {
    const parsed = new URL(raw);
    const host = parsed.hostname.toLowerCase();
    if (host === "y.gtimg.cn") {
      const m = parsed.pathname.match(/^\/music\/photo_new\/T002.*M000([^/.]+)\.jpg$/i);
      if (m) {
        return "qq:" + m[1].replace(/_\d+$/, "").toLowerCase();
      }
    } else if (/^p\d+\.music\.126\.net$/i.test(host)) {
      return "ncm:" + parsed.pathname.toLowerCase();
    }
  } catch {
    // fall through
  }
  return raw.trim().toLowerCase();
}

function depictsSameArt(a: Uint8ClampedArray, b: Uint8ClampedArray, sameArtMae: number): boolean {
  const mae = rgbMeanAbsoluteError(a, b);
  if (mae <= sameArtMae) return true;
  if (mae <= 20) {
    const corr = rgbPearsonCorrelation(a, b);
    if (Number.isFinite(corr) && corr >= 0.94) return true;
  }
  return false;
}

/**
 * Groups visually identical cover candidates (e.g. same artwork hosted on both NetEase and
 * QQ Music CDNs, or re-uploaded across editions) so cross-CDN matches never produce a false tie,
 * and returns up to one verified URL per CDN from the unambiguously winning artwork cluster so
 * the caller can download and keep the highest-resolution source.
 */
export function chooseVisualCoverCluster(
  samples: ReadonlyArray<VisualCandidateSample>,
  maxMae = 26,
  sameArtMae = 12,
): string[] {
  const valid = samples
    .filter((s) => Number.isFinite(s.mae))
    .map((s) => {
      const passes = visualSimilarityPass(s.mae, s.corr, maxMae);
      return {
        ...s,
        passes,
        rank: visualRankDistance(s.mae, s.corr),
      };
    })
    // Drop rejected flat/uncorrelated covers (`corr = NaN`) so a flat cover can never veto a
    // genuinely correlated match, while retaining finite-correlation near-threshold rivals so
    // ambiguous artwork pairs still trigger the tie-margin check and same-art copies still merge.
    .filter((s) => s.passes || Number.isFinite(s.corr))
    .sort((a, b) => a.rank - b.rank);

  const clusters: Array<{
    anchor: Uint8ClampedArray;
    bestRank: number;
    passes: boolean;
    byCdn: Map<string, { url: string; rank: number }>;
  }> = [];

  for (const item of valid) {
    const tag = cdnTag(item.url);
    // Cluster strictly by depicted artwork so a slightly compressed copy of the same art
    // on another CDN merges into the same cluster instead of causing a false self-tie.
    const match = clusters.find((c) => depictsSameArt(c.anchor, item.pixels, sameArtMae));
    if (match) {
      if (item.passes) {
        // A failed sample may flag a rival, but cannot improve an accepted cluster.
        if (!match.passes) {
          match.bestRank = item.rank;
          match.anchor = item.pixels;
          match.passes = true;
        }
        const existing = match.byCdn.get(tag);
        if (!existing || item.rank < existing.rank) {
          match.byCdn.set(tag, { url: item.url, rank: item.rank });
        }
      } else if (!match.passes && item.rank < match.bestRank) {
        match.bestRank = item.rank;
      }
    } else {
      clusters.push({
        anchor: item.pixels,
        bestRank: item.rank,
        passes: item.passes,
        byCdn: item.passes ? new Map([[tag, { url: item.url, rank: item.rank }]]) : new Map(),
      });
    }
  }

  if (!clusters.length) return [];
  clusters.sort((a, b) => Number(b.passes) - Number(a.passes) || a.bestRank - b.bestRank);
  const best = clusters[0];
  if (!best.passes) return [];
  const secondRank = clusters.slice(1).reduce((min, c) => Math.min(min, c.bestRank), Infinity);
  if (!(secondRank - best.bestRank > Math.max(2, best.bestRank * 0.25))) {
    return [];
  }
  // Prefer NetEase first, then QQ Music, then any other entry (backend compares actual resolutions).
  const ordered: string[] = [];
  const ncm = best.byCdn.get("ncm");
  if (ncm) ordered.push(ncm.url);
  const qq = best.byCdn.get("qq");
  if (qq) ordered.push(qq.url);
  for (const [tag, entry] of best.byCdn) {
    if (tag !== "ncm" && tag !== "qq") ordered.push(entry.url);
  }
  return ordered;
}

/**
 * Produces a compact coarse RGB fingerprint from a 16x16 RGBA sample so disk cache entries
 * for tracks without an SMTC album name stay separated across releases with distinct covers
 * while tolerating minor JPEG recompression.
 */
export function quantizedRgbFingerprint(pixels: Uint8ClampedArray): string {
  const side = Math.round(Math.sqrt(pixels.length / 4));
  if (side < 4 || side * side * 4 !== pixels.length) return "";
  const grid = 4;
  const step = side / grid;
  let out = "";
  let opaqueBlocks = 0;
  for (let gy = 0; gy < grid; gy++) {
    const y0 = Math.floor(gy * step);
    const y1 = Math.max(y0 + 1, Math.floor((gy + 1) * step));
    for (let gx = 0; gx < grid; gx++) {
      const x0 = Math.floor(gx * step);
      const x1 = Math.max(x0 + 1, Math.floor((gx + 1) * step));
      let r = 0;
      let g = 0;
      let b = 0;
      let n = 0;
      for (let y = y0; y < y1; y++) {
        for (let x = x0; x < x1; x++) {
          const i = (y * side + x) * 4;
          if (pixels[i + 3] < 128) continue;
          r += pixels[i];
          g += pixels[i + 1];
          b += pixels[i + 2];
          n++;
        }
      }
      if (n === 0) {
        out += "000";
        continue;
      }
      opaqueBlocks++;
      const qr = Math.min(7, Math.floor(r / n / 32));
      const qg = Math.min(7, Math.floor(g / n / 32));
      const qb = Math.min(7, Math.floor(b / n / 32));
      out += ((qr << 6) | (qg << 3) | qb).toString(16).padStart(3, "0");
    }
  }
  return opaqueBlocks >= 8 ? out : "";
}

export function formatByteSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let idx = 0;
  while (value >= 1024 && idx < units.length - 1) {
    value /= 1024;
    idx++;
  }
  return idx === 0 ? `${Math.round(value)} B` : `${value.toFixed(value >= 100 ? 0 : value >= 10 ? 1 : 2)} ${units[idx]}`;
}

export function chooseBestVisualCandidate(
  scores: ReadonlyArray<{ url: string; mae: number }>,
  maxMae = 26,
): string {
  let bestUrl = "";
  let bestMae = Infinity;
  let secondMae = Infinity;
  for (const { url, mae } of scores) {
    if (!Number.isFinite(mae)) continue;
    if (mae < bestMae) {
      secondMae = bestMae;
      bestMae = mae;
      bestUrl = url;
    } else {
      secondMae = Math.min(secondMae, mae);
    }
  }
  // A tie cannot establish which release is playing.
  return bestMae <= maxMae && secondMae - bestMae > Math.max(2, bestMae * 0.25) ? bestUrl : "";
}

export function releaseCover(
  urls: string[],
  hasAlbum: boolean,
  primary: string,
  compare: (primary: string, urls: string[]) => Promise<string>,
): string | Promise<string> {
  if (!urls.length) return "";
  if ((hasAlbum || !primary) && urls.length === 1) return urls[0];
  return primary ? compare(primary, urls) : "";
}

export function coverSource(player: string, preferred?: string): string {
  if (player === "qqmusic") return "qqmusic";
  if (player === "cloudmusic") return "netease";
  if (player === "applemusic" && (preferred === "qqmusic" || preferred === "netease")) {
    return preferred;
  }
  return "";
}

export async function selectCover(
  primary: string,
  lookup: (hasThumbnail: boolean) => Promise<string>,
  measure: (url: string) => Promise<number>,
  active: () => boolean,
  source = "",
): Promise<string> {
  const edge = primary ? await measure(primary) : 0;
  if (!active()) return "";
  if (edge >= (source === "netease" ? 1600 : 800)) return primary;
  const fallback = await lookup(edge > 0);
  if (!active()) return "";
  if (!fallback) return edge ? primary : "";
  let best = edge ? primary : "";
  let bestEdge = edge;
  for (const url of coverVariants(fallback)) {
    const size = await measure(url);
    if (!active()) return "";
    if (size > bestEdge) {
      bestEdge = size;
      best = url;
    }
    // A CDN may return a low-resolution placeholder with HTTP 200.
    if (size >= 800) break;
  }
  return best;
}

export function showCoverInfo(
  { currentTarget: image }: { currentTarget: HTMLImageElement },
  note = "",
  sourceLabel = "",
) {
  const url = image.currentSrc || image.src;
  const source = sourceLabel
    || (url.startsWith("data:") ? "SMTC"
      : /^https?:\/\/y\.gtimg\.cn\//i.test(url) ? "QQ Music"
      : /^https?:\/\/[\w.-]+\.music\.126\.net\//i.test(url) ? "NetEase"
      : image.alt);
  image.title = source + " · " + image.naturalWidth + " × " + image.naturalHeight + (note ? " · " + note : "");
}
