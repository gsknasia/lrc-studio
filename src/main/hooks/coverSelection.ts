// Keep the saved thumbnail as a fallback, including for older libraries.
export function highResCover(url: string): string {
  if (/^https?:\/\/[\w.-]+\.music\.126\.net\//i.test(url)) {
    return url.replace(/([?&]param=)300y300(?=&|#|$)/, (_, prefix) => prefix + "1000y1000");
  }
  if (/^https?:\/\/y\.gtimg\.cn\/music\/photo_new\/T002R300x300M000/i.test(url)) {
    return url.replace("T002R300x300", "T002R1000x1000");
  }
  return url;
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
  lookup: () => Promise<string>,
  measure: (url: string) => Promise<number>,
  active: () => boolean,
): Promise<string> {
  const edge = primary ? await measure(primary) : 0;
  if (!active() || edge >= 600) return edge ? primary : "";
  const fallback = await lookup();
  if (!active() || !fallback) return edge ? primary : "";
  const hd = highResCover(fallback);
  const online = await measure(hd);
  if (!active()) return "";
  if (online > edge) return hd;
  if (edge) return primary;
  return hd !== fallback && await measure(fallback) ? fallback : "";
}
