import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const { app: { security } } = JSON.parse(readFileSync(new URL("../src-tauri/tauri.conf.json", import.meta.url), "utf8"));
const { csp, devCsp } = security;
const sources = (policy, key) => policy[key].split(/\s+/);

test("production CSP permits only packaged scripts, not external or injected scripts", () => {
  assert.deepEqual(sources(csp, "script-src"), ["'self'"]);
  assert.equal(csp["object-src"], "'none'");
  assert.equal(csp["frame-src"], "'none'");
  assert.equal(csp["base-uri"], "'none'");
  assert.equal(csp["form-action"], "'none'");
  assert.notEqual(security.dangerousDisableAssetCspModification, true);
});

test("CSP preserves Windows Tauri IPC, remote and SMTC artwork, and inline lyric styles", () => {
  for (const scheme of ["ipc:", "http://ipc.localhost", "https://ipc.localhost"]) {
    assert.ok(sources(csp, "connect-src").includes(scheme));
  }
  for (const scheme of ["https://y.gtimg.cn", "https://*.music.126.net", "data:", "blob:"]) {
    assert.ok(sources(csp, "img-src").includes(scheme));
  }
  assert.ok(!sources(csp, "img-src").includes("http:"));
  assert.ok(!sources(csp, "img-src").includes("https:"));
  assert.equal(csp["style-src-attr"], "'unsafe-inline'");
  assert.ok(sources(csp, "style-src").includes("'self'"));
  assert.ok(!sources(csp, "connect-src").includes("*"));
});

test("Vite HMR exceptions are restricted to development", () => {
  assert.ok(sources(devCsp, "script-src").includes("'unsafe-inline'"));
  assert.ok(sources(devCsp, "connect-src").includes("ws://localhost:1420"));
  assert.ok(!sources(csp, "connect-src").some(src => src.startsWith("ws:")));
});
