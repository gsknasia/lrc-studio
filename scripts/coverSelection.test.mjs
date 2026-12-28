import assert from "node:assert/strict";
import test from "node:test";
import { coverSource, highResCover, selectCover } from "../src/main/hooks/coverSelection.ts";

const thumb = "https://p2.music.126.net/art.jpg?param=300y300";
const hd = "https://p2.music.126.net/art.jpg?param=1000y1000";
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
  const qq = "https://y.gtimg.cn/music/photo_new/T002R300x300M000abc.jpg";
  assert.equal(highResCover(qq), qq.replace("300x300", "1000x1000"));
  const other = "https://example.org/art?param=300y300";
  assert.equal(highResCover(other), other);
});

test("keep native resolution without a lookup", async () => {
  assert.equal(await selectCover("smtc", () => assert.fail(), async () => 3000, active), "smtc");
});

test("only upgrade when the online image is larger, falling back on failure", async () => {
  for (const size of [0, 128, 300, 1000]) {
    const measure = async url => url === hd ? size : 300;
    assert.equal(await selectCover("smtc", async () => thumb, measure, active),
      size > 300 ? hd : "smtc");
    assert.equal(await selectCover("", async () => thumb, measure, active), size ? hd : thumb);
  }
});

test("ignore a late album lookup after a track change", async () => {
  let live = true;
  const lookup = async () => { live = false; return thumb; };
  assert.equal(await selectCover("", lookup, () => assert.fail(), () => live), "");
});
