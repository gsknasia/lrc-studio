const neteaseCdn = /^https?:\/\/[\w.-]+\.music\.126\.net\//i;

// Preserve the exact release path and any unrelated CDN query parameters.
function neteaseImage(url: string, size?: number): string {
  const parsed = new URL(url);
  parsed.protocol = "https:";
  parsed.searchParams.delete("param");
  if (size) parsed.searchParams.set("param", size + "y" + size);
  return parsed.href;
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
    if (size >= 800 || (!neteaseCdn.test(url) && size > 0)) break;
  }
  return best;
}

export function showCoverInfo({ currentTarget: image }: { currentTarget: HTMLImageElement }, note = "") {
  const url = image.currentSrc || image.src;
  const source = url.startsWith("data:") ? "SMTC"
    : /^https?:\/\/y\.gtimg\.cn\//i.test(url) ? "QQ Music"
    : /^https?:\/\/[\w.-]+\.music\.126\.net\//i.test(url) ? "NetEase"
    : image.alt;
  image.title = source + " · " + image.naturalWidth + " × " + image.naturalHeight + (note ? " · " + note : "");
}
