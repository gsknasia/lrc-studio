import test from "node:test";
import assert from "node:assert/strict";
import { build } from "esbuild";
import { isCurrentSettingsRevision } from "../src/shared/queuedWrites.ts";
const { outputFiles } = await build({
  entryPoints: ["src/main/utils/playerHelpers.ts"], bundle: true,
  write: false, format: "esm", platform: "node",
});
const { playerTrackKey, matchesPlayingTrack, buildLyricSearchBoxText } = await import(
  "data:text/javascript;base64," + Buffer.from(outputFiles[0].text).toString("base64")
);
test("stale startup revision zero cannot replace a newer settings snapshot", () => {
  assert.ok(isCurrentSettingsRevision(0, 0));
  assert.ok(!isCurrentSettingsRevision(0, 2));
  assert.ok(!isCurrentSettingsRevision(1, 2));
  assert.ok(isCurrentSettingsRevision(2, 2));
  assert.ok(isCurrentSettingsRevision(3, 2));
});
test("different player, connection state and album invalidate recording selections", () => {
  const base = { title: "Song", artist: "Artist", album: "Studio", app_id: "QQMusic", connected: true, duration_ms: 180000 };
  for (const patch of [{ album: "Live" }, { app_id: "NetEase" }, { connected: false }]) {
    assert.notEqual(playerTrackKey(base), playerTrackKey({ ...base, ...patch }));
  }
  assert.ok(!matchesPlayingTrack(base, { ...base, album: "Live" }));
  assert.ok(!matchesPlayingTrack(base, { ...base, duration_ms: 220000 }));
  assert.ok(matchesPlayingTrack(base, { title: "Song", artist: "Artist" }));
});

test("lyric search prefill keeps literal translated and version titles", () => {
  assert.equal(buildLyricSearchBoxText("夜に駆ける (向夜晚奔去)", "YOASOBI/Other"), "夜に駆ける (向夜晚奔去) YOASOBI");
  assert.equal(buildLyricSearchBoxText("Song (Part 2)", "Alice"), "Song (Part 2) Alice");
  assert.equal(buildLyricSearchBoxText("Song (feat. Bob)", "Alice／Bob"), "Song (feat. Bob) Alice");
});

test("FPS slider maps legacy unlimited to far right and accepts 30–400", async () => {
  const { normalizeFpsLimit, fpsSliderPosition, fpsLimitFromSlider, fpsLimitFromInput, FPS_TICK_MARKS } = await import("../src/shared/fpsLimit.ts");
  for (const fps of [30, 60, 90, 120, 240, 377, 400]) {
    assert.equal(normalizeFpsLimit(fps), fps);
    assert.equal(fpsLimitFromSlider(fpsSliderPosition(fps)), fps);
  }
  assert.equal(fpsSliderPosition(0), 401);
  assert.equal(fpsLimitFromSlider(401), 0);
  assert.equal(normalizeFpsLimit(401), 0);
  assert.equal(normalizeFpsLimit(4), 30);
  assert.equal(normalizeFpsLimit(NaN), 120);
  assert.equal(normalizeFpsLimit(-1), 120);
  assert.deepEqual(FPS_TICK_MARKS, [30, 60, 90, 120, 144, 180, 200, 240, 280, 300, 360, 400]);
  assert.equal(fpsLimitFromInput("400"), 400);
  assert.equal(fpsLimitFromInput("401"), 0);
  assert.equal(fpsLimitFromInput("400.1"), 0);
  assert.equal(fpsLimitFromInput("9999"), 0);
  assert.equal(fpsLimitFromInput("144"), 144);
  assert.equal(fpsLimitFromInput("1"), 30);
  assert.equal(fpsLimitFromInput("0"), 0);
  assert.equal(fpsLimitFromInput(""), 0);
  assert.equal(fpsLimitFromInput("-1"), undefined);
  for (const incomplete of ["-", ".", "1.", "foo", "Infinity"]) {
    assert.equal(fpsLimitFromInput(incomplete), undefined);
  }
});

test("offset queue retains acknowledged value until UI observes it", async () => {
  const { offsetQueue } = await import("../src/shared/queuedWrites.ts");
  const writes = [];
  const writer = offsetQueue(async job => { writes.push(job.value); }, () => {}, error => { throw error; });
  writer.add("song", 0, 100);
  await writer.flush();
  assert.equal(writer.value("song", 0), 100);
  writer.add("song", 0, 100);
  await writer.flush();
  assert.deepEqual(writes, [100, 200]);
  assert.equal(writer.value("song", 200), null);
  writer.add("song", 300, 100);
  await writer.flush();
  assert.equal(writes.at(-1), 400);
});
