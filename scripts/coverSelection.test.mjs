import assert from "node:assert/strict";
import test from "node:test";
import {
  canonicalCoverAssetKey,
  chooseBestVisualCandidate,
  chooseVisualCoverCluster,
  coverSource,
  coverVariants,
  formatByteSize,
  highResCover,
  quantizedRgbFingerprint,
  releaseCover,
  rgbMeanAbsoluteError,
  rgbPearsonCorrelation,
  selectCover,
  showCoverInfo,
  thumbCoverUrl,
  visualSimilarityPass,
} from "../src/main/hooks/coverSelection.ts";

const thumb = "https://p2.music.126.net/art.jpg?param=300y300";
const hd = "https://p2.music.126.net/art.jpg";
const active = () => true;

test("player source takes precedence except for Apple Music", () => {
  assert.equal(coverSource("qqmusic", "netease"), "qqmusic");
  assert.equal(coverSource("cloudmusic", "qqmusic"), "netease");
  for (const source of ["qqmusic", "netease"]) {
    assert.equal(coverSource("applemusic", source), source);
  }
  assert.equal(coverSource("other", "qqmusic"), "");
});

test("upgrade only known CDN URLs and preserve album IDs", () => {
  assert.equal(highResCover(thumb), hd);
  const qq300 = "https://y.gtimg.cn/music/photo_new/T002R300x300M000abc.jpg";
  assert.equal(highResCover(qq300), qq300.replace("300x300", "800x800"));
  const qq500 = "https://y.gtimg.cn/music/photo_new/T002R500x500M000abc.jpg";
  assert.equal(highResCover(qq500), qq500.replace("500x500", "800x800"));
  const other = "https://example.org/art?param=300y300";
  assert.equal(highResCover(other), other);
});

test("keep native resolution without a lookup", async () => {
  assert.equal(await selectCover("smtc", () => assert.fail(), async () => 3000, active), "smtc");
});

test("only upgrade when the online image is larger, falling back on failure", async () => {
  for (const size of [0, 128, 300, 1000]) {
    const measure = async url => url === hd ? size : url === thumb || url === "smtc" ? 300 : 0;
    assert.equal(await selectCover("smtc", async () => thumb, measure, active),
      size > 300 ? hd : "smtc");
    assert.equal(await selectCover("", async () => thumb, measure, active), size >= 300 ? hd : thumb);
  }
});

test("ignore a late album lookup after a track change", async () => {
  let live = true;
  const lookup = async () => { live = false; return thumb; };
  assert.equal(await selectCover("", lookup, () => assert.fail(), () => live), "");
});

test("visual thumbnail matcher selects exact matching release and rejects mismatches", () => {
  assert.equal(thumbCoverUrl(thumb), "https://p2.music.126.net/art.jpg?param=64y64");
  const a = new Uint8ClampedArray([200, 100, 120, 255, 220, 110, 130, 255]);
  const similar = new Uint8ClampedArray([205, 96, 118, 255, 214, 115, 134, 255]);
  const different = new Uint8ClampedArray([10, 20, 40, 255, 25, 30, 55, 255]);
  const closeMae = rgbMeanAbsoluteError(a, similar);
  const farMae = rgbMeanAbsoluteError(a, different);
  assert.ok(closeMae < 10);
  assert.ok(farMae > 100);
  assert.equal(
    chooseBestVisualCandidate([
      { url: "single", mae: farMae },
      { url: "arcaea-ost", mae: closeMae },
    ]),
    "arcaea-ost",
  );
  assert.equal(
    chooseBestVisualCandidate([{ url: "wrong", mae: farMae }]),
    "",
  );
});

test("visual conflicts override metadata and missing images use only a unique verified result", async () => {
  const reject = async () => "";
  assert.equal(await releaseCover(["other"], false, "smtc", reject), "");
  assert.equal(await releaseCover(["verified"], false, "", assert.fail), "verified");
  assert.equal(await releaseCover(["single","album"], false, "", assert.fail), "");
  assert.equal(await releaseCover(["verified"], true, "", assert.fail), "verified");
  for (const mae of [4, 4.5]) {
    assert.equal(chooseBestVisualCandidate([{ url: "a", mae: 4 }, { url: "b", mae }]), "");
  }
});

test("600 and 799 pixel SMTC art still upgrades to the same QQ album", async () => {
  const small = "https://y.gtimg.cn/music/photo_new/T002R300x300M000abc.jpg";
  const large = small.replace("300x300", "800x800");
  for (const edge of [600, 640, 799]) {
    const measure = async url => url === large ? 800 : edge;
    assert.equal(await selectCover("smtc", async () => small, measure, active, "qqmusic"), large);
  }
  assert.equal(await selectCover("smtc", () => assert.fail(), async () => 800, active, "qqmusic"), "smtc");
});

test("NetEase compares decoded size instead of trusting URL dimensions", async () => {
  for (const size of [300, 800, 1000]) {
    const measure = async url => url === hd ? size : 800;
    assert.equal(await selectCover("smtc", async () => thumb, measure, active, "netease"),
      size > 800 ? hd : "smtc");
  }
  const image = { currentSrc: hd, naturalWidth: 640, naturalHeight: 640 };
  showCoverInfo({ currentTarget: image });
  assert.equal(image.title, "NetEase · 640 × 640");
});

test("a broken HD URL still allows a better original without reviving stale art", async () => {
  const measure = async url => url === hd ? 0 : url === thumb ? 300 : 96;
  assert.equal(await selectCover("smtc", async () => thumb, measure, active), thumb);
  let live = true;
  const cancelled = async url => {
    if (url === thumb) live = false;
    return measure(url);
  };
  assert.equal(await selectCover("smtc", async () => thumb, cancelled, () => live), "");
});

test("NetEase tries the original then bounded sizes on the same release", async () => {
  const sizes = [1600, 1080, 800].map(n => hd + "?param=" + n + "y" + n);
  assert.deepEqual(coverVariants(thumb), [hd, ...sizes, thumb]);
  assert.equal(highResCover(thumb + "&token=abc"), hd + "?token=abc");
  const requests = [];
  const result = await selectCover("smtc", async () => thumb, async url => {
    requests.push(url);
    return url === "smtc" ? 162 : url === hd ? 100 : url === sizes[2] ? 800 : 0;
  }, active, "netease");
  assert.equal(result, sizes[2]);
  assert.deepEqual(requests, ["smtc", hd, ...sizes]);
  assert.equal(await selectCover("smtc", async () => thumb,
    async url => url === "smtc" ? 1200 : 2400, active, "netease"), hd);
  assert.equal(await selectCover("smtc", () => assert.fail(), async () => 2000, active, "netease"), "smtc");
});

test("reject transparent samples and uncertain release matches", () => {
  const a = new Uint8ClampedArray(16);
  assert.equal(rgbMeanAbsoluteError(a, a), Infinity);
  assert.equal(chooseBestVisualCandidate([{url:"a",mae:18},{url:"b",mae:21}]), "");
  assert.equal(chooseBestVisualCandidate([{url:"a",mae:31}]), "");
});

test("search without lyrics, album, or a decodable thumbnail can still load art", async () => {
  for (const primary of ["", "invalid"]) {
    const result = await selectCover(primary, async hasThumbnail => {
      assert.equal(hasThumbnail, false);
      return releaseCover([thumb], false, "", assert.fail);
    }, async url => url === hd ? 1600 : 0, active, "netease");
    assert.equal(result, hd);
  }
});

test("QQ fallback keeps the album image ID through missing or undersized CDN variants", async () => {
  const prefix = "https://y.gtimg.cn/music/photo_new/T002";
  const suffix = "M000picture2.jpg";
  const small = prefix + "R300x300" + suffix;
  const original = prefix + suffix;
  const medium = prefix + "R500x500" + suffix;
  assert.deepEqual(coverVariants(small), [highResCover(small), original, medium, small]);
  for (const size of [0, 162, 500]) {
    const measure = async url => url === "smtc" ? 500 : url === original ? 1200 : size;
    assert.equal(await selectCover("smtc", async () => small, measure, active, "qqmusic"), original);
  }
  const measure = async url => url === medium ? 500 : url === "smtc" ? 162 : 0;
  assert.equal(await selectCover("smtc", async () => small, measure, active, "qqmusic"), medium);
  assert.equal(await selectCover("smtc", async () => small, async () => 500, active, "qqmusic"), "smtc");
});

test("non-CDN malformed URL and valid NetEase CDN URL never throw", () => {
  const invalid = "://not-a-valid-url";
  assert.equal(highResCover(invalid), invalid);
  assert.equal(coverVariants(invalid)[0], invalid);
  const netease = "http://p1.music.126.net/abc/123.jpg?param=300y300&token=1";
  assert.equal(highResCover(netease), "https://p1.music.126.net/abc/123.jpg?token=1");
});

test("visual cover cluster merges identical cross-CDN artwork and rejects true ties", () => {
  const ncmUrl = "https://p2.music.126.net/abc/123.jpg?param=300y300";
  const qqUrl = "https://y.gtimg.cn/music/photo_new/T002R300x300M000abc_1.jpg";
  const altUrl = "https://p2.music.126.net/xyz/999.jpg?param=300y300";
  const artA = new Uint8ClampedArray([200, 100, 120, 255, 220, 110, 130, 255]);
  const artASimilar = new Uint8ClampedArray([204, 97, 118, 255, 216, 114, 133, 255]);
  const artB = new Uint8ClampedArray([20, 200, 40, 255, 40, 180, 60, 255]);

  // Same artwork on both NetEase and QQ returns BOTH URLs so backend compares actual resolution.
  assert.deepEqual(
    chooseVisualCoverCluster([
      { url: qqUrl, mae: 2.0, pixels: artA },
      { url: ncmUrl, mae: 5.5, pixels: artASimilar },
      { url: altUrl, mae: 95.0, pixels: artB },
    ]),
    [ncmUrl, qqUrl],
  );

  // Two genuinely different artworks with close MAE are still rejected as an ambiguous tie.
  assert.deepEqual(
    chooseVisualCoverCluster([
      { url: ncmUrl, mae: 4.0, pixels: artA },
      { url: altUrl, mae: 4.5, pixels: artB },
    ]),
    [],
  );
});

test("quantized fingerprint, byte formatting, and cached source tooltip labels", () => {
  const solid = (r, g, b) => {
    const arr = new Uint8ClampedArray(16 * 16 * 4);
    for (let i = 0; i < arr.length; i += 4) {
      arr[i] = r; arr[i + 1] = g; arr[i + 2] = b; arr[i + 3] = 255;
    }
    return arr;
  };
  const fp1 = quantizedRgbFingerprint(solid(200, 100, 50));
  const fp1Noisy = quantizedRgbFingerprint(solid(203, 98, 52));
  const fp2 = quantizedRgbFingerprint(solid(20, 210, 180));
  assert.ok(fp1.length === 48);
  assert.equal(fp1, fp1Noisy);
  assert.notEqual(fp1, fp2);

  assert.equal(formatByteSize(0), "0 B");
  assert.equal(formatByteSize(512), "512 B");
  assert.equal(formatByteSize(1536), "1.50 KB");
  assert.equal(formatByteSize(6.5 * 1024 * 1024), "6.50 MB");

  const img = { currentSrc: "data:image/jpeg;base64,abc", naturalWidth: 1600, naturalHeight: 1600 };
  showCoverInfo({ currentTarget: img }, "", "NetEase");
  assert.equal(img.title, "NetEase · 1600 × 1600");
});

test("Pearson spatial correlation catches unrelated dark covers and tolerates CDN brightness shift", () => {
  // Two patterned 2x2 covers: same pattern shifted +28 brighter vs inverted dark pattern.
  const ref = new Uint8ClampedArray([
    10, 20, 30, 255,   80, 90, 100, 255,
    60, 40, 20, 255,   15, 25, 35, 255,
  ]);
  const brighterSame = new Uint8ClampedArray([
    38, 48, 58, 255,   108, 118, 128, 255,
    88, 68, 48, 255,   43, 53, 63, 255,
  ]);
  const invertedDark = new Uint8ClampedArray([
    70, 80, 90, 255,   15, 25, 35, 255,
    15, 25, 35, 255,   65, 55, 45, 255,
  ]);
  const sameCorr = rgbPearsonCorrelation(ref, brighterSame);
  const sameMae = rgbMeanAbsoluteError(ref, brighterSame);
  assert.ok(sameCorr > 0.99);
  assert.equal(sameMae, 28);
  assert.equal(visualSimilarityPass(sameMae, sameCorr), true);

  const wrongCorr = rgbPearsonCorrelation(ref, invertedDark);
  assert.ok(wrongCorr < 0);
  assert.equal(visualSimilarityPass(18, wrongCorr), false);

  // Near-solid flat covers yield NaN correlation and require tight MAE <= 8.
  const flatA = new Uint8ClampedArray([20, 20, 20, 255, 22, 22, 22, 255]);
  const flatB = new Uint8ClampedArray([35, 35, 35, 255, 37, 37, 37, 255]);
  assert.ok(Number.isNaN(rgbPearsonCorrelation(flatA, flatB)));
  assert.equal(visualSimilarityPass(15, NaN), false);
  assert.equal(visualSimilarityPass(5, NaN), true);

  assert.equal(
    canonicalCoverAssetKey("http://p1.music.126.net/abc/123.jpg?param=300y300"),
    canonicalCoverAssetKey("https://p2.music.126.net/abc/123.jpg?param=64y64"),
  );
  assert.equal(
    canonicalCoverAssetKey("https://y.gtimg.cn/music/photo_new/T002R300x300M000002k2G8Z0j3wcO.jpg"),
    canonicalCoverAssetKey("https://y.gtimg.cn/music/photo_new/T002R800x800M000002k2G8Z0j3wcO_1.jpg"),
  );
});

test("per-channel Pearson rejects solid saturated covers and spatially inverted tinted covers (M1/M2)", () => {
  // M1: Solid red (255, 0, 0) has zero spatial variance and MUST yield NaN, not 1.0.
  const solidRed = new Uint8ClampedArray([
    255, 0, 0, 255,   255, 0, 0, 255,
    255, 0, 0, 255,   255, 0, 0, 255,
  ]);
  assert.ok(Number.isNaN(rgbPearsonCorrelation(solidRed, solidRed)));

  // M1: Two red-tinted covers with opposite spatial patterns MUST yield negative correlation.
  const redPatternA = new Uint8ClampedArray([
    255, 30, 30, 255,  255, 30, 30, 255,
    180, 10, 10, 255,  180, 10, 10, 255,
  ]);
  const redPatternInverted = new Uint8ClampedArray([
    180, 10, 10, 255,  180, 10, 10, 255,
    255, 30, 30, 255,  255, 30, 30, 255,
  ]);
  const invertedCorr = rgbPearsonCorrelation(redPatternA, redPatternInverted);
  assert.ok(invertedCorr < -0.9, `expected negative corr, got ${invertedCorr}`);
  assert.equal(visualSimilarityPass(rgbMeanAbsoluteError(redPatternA, redPatternInverted), invertedCorr), false);

  // M2: Failing flat cover (mae=10, corr=NaN) must not outrank a genuine passing cover,
  // and a slightly degraded copy of the SAME artwork (passes=false) must merge into the
  // winning cluster instead of causing a self-tie rejection.
  const ncmUrl = "https://p2.music.126.net/a/1.jpg?param=300y300";
  const qqUrl = "https://y.gtimg.cn/music/photo_new/T002R300x300M000same.jpg";
  const flatUrl = "https://p2.music.126.net/b/2.jpg?param=300y300";
  const sameArtCopy = new Uint8ClampedArray([
    250, 28, 28, 255,  250, 28, 28, 255,
    184, 12, 12, 255,  184, 12, 12, 255,
  ]);
  assert.deepEqual(
    chooseVisualCoverCluster([
      { url: flatUrl, mae: 10, corr: NaN, pixels: solidRed },
      { url: ncmUrl, mae: 8, corr: 0.92, pixels: redPatternA },
      { url: qqUrl, mae: 10, corr: 0.84, pixels: sameArtCopy },
    ]),
    [ncmUrl],
  );
});

test("rejected flat artwork cannot veto a valid high-correlation cover, while close finite rivals still tie", () => {
  const image = (a, b) => Uint8ClampedArray.from(
    Array(128).fill([a, a, a, 255, b, b, b, 255]).flat(),
  );
  const ref = image(90, 110);
  const sample = (url, pixels) => ({
    url, pixels, mae: rgbMeanAbsoluteError(ref, pixels), corr: rgbPearsonCorrelation(ref, pixels),
  });
  const good = sample(hd, image(114, 134));
  const flat = sample("https://p1.music.126.net/flat.jpg", image(100, 100));
  assert.deepEqual(chooseVisualCoverCluster([flat]), []);
  assert.deepEqual(chooseVisualCoverCluster([flat, good]), [hd]);
  assert.deepEqual(chooseVisualCoverCluster([good, flat]), [hd]);

  // Distinct finite-correlation rival barely below corr=0.85 MUST still veto a barely-passing winner.
  const artPass = new Uint8ClampedArray([255, 30, 30, 255, 180, 10, 10, 255]);
  const artRival = new Uint8ClampedArray([30, 255, 30, 255, 10, 180, 10, 255]);
  assert.deepEqual(
    chooseVisualCoverCluster([
      { url: hd, mae: 15, corr: 0.851, pixels: artPass },
      { url: "https://p1.music.126.net/rival.jpg", mae: 14, corr: 0.849, pixels: artRival },
    ]),
    [],
  );
});

test("a rejected copy cannot break a tie between two eligible releases", () => {
  const gray = (values) => Uint8ClampedArray.from(
    Array(32).fill(values.flatMap((x) => [x, x, x, 255])).flat(),
  );
  const ref = gray([88, 88, 112, 112]);
  const samples = [[110, 110, 134, 134], [66, 66, 90, 90], [90, 106, 114, 130]].map((v, i) => {
    const pixels = gray(v);
    return { url: "https://p1.music.126.net/" + i + ".jpg", pixels,
      mae: rgbMeanAbsoluteError(ref, pixels), corr: rgbPearsonCorrelation(ref, pixels) };
  });
  const [a, b, rejected] = samples;
  assert.deepEqual(chooseVisualCoverCluster([a, b]), []);
  assert.deepEqual(chooseVisualCoverCluster([a, rejected]), [a.url]);
  assert.deepEqual(chooseVisualCoverCluster(samples), []);
  assert.deepEqual(chooseVisualCoverCluster([{ ...a, mae: 15, corr: 0.851 },
    { ...b, mae: 14, corr: 0.849 }]), []);
});
