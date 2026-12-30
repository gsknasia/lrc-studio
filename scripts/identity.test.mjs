import test from "node:test";
import assert from "node:assert/strict";
import { build } from "esbuild";
import { isCurrentSettingsRevision } from "../src/shared/queuedWrites.ts";
const { outputFiles } = await build({
  entryPoints: ["src/main/utils/playerHelpers.ts"], bundle: true,
  write: false, format: "esm", platform: "node",
});
const { playerTrackKey, matchesPlayingTrack } = await import(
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
