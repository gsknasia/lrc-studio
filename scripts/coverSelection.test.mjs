import assert from "node:assert/strict";
import test from "node:test";
import {
  chooseBestVisualCandidate,
  coverSource,
  coverVariants,
  highResCover,
  releaseCover,
  rgbMeanAbsoluteError,
  selectCover,
  showCoverInfo,
  thumbCoverUrl,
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
