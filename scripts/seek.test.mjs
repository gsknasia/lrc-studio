import assert from "node:assert/strict";
import test from "node:test";
import { lyricPosition, pointerPosition } from "../src/main/viewing/seek.ts";

test("seek uses the inverse of the effective lyric offset", () => {
  assert.equal(lyricPosition(3500, 150, 9000), 3350);
  assert.equal(lyricPosition(3500, -150, 9000), 3650);
  assert.equal(lyricPosition(0, 150, 9000), 0);
  assert.equal(lyricPosition(8900, -250, 9000), 9000);
});

test("drag stays on the timeline outside either end of the bar", () => {
  assert.equal(pointerPosition(0, 10, 300, 9000), 0);
  assert.equal(pointerPosition(160, 10, 300, 9000), 4500);
  assert.equal(pointerPosition(500, 10, 300, 9000), 9000);
});
