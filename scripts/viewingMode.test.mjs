// Run with node scripts/viewingMode.test.mjs, optionally set CHROME_BIN.
import { build } from "esbuild";
import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const dir = mkdtempSync(join(tmpdir(), "lrc-viewing-"));
try {
  await build({
    stdin: { contents: `
      import React from "react";
      import { createRoot } from "react-dom/client";
      import { flushSync } from "react-dom";
      import { ViewingMode } from "./src/main/ViewingMode";
      import { EN } from "./src/shared/locales/en";

      const calls = [];
      window.__TAURI_INTERNALS__ = { invoke: async (cmd, args) => {
        calls.push([cmd, args.appId, args.action].join("/"));
        return true;
      }};
      const root = createRoot(document.querySelector("main"));
      const player = { connected: true, app_id: "mock", is_playing: false };
      const clockRef = { current: { basePosMs: 8500, isPlaying: false, effectiveOffsetMs: 0, durationMs: 20000 }};
      const lines = Array.from({length: 20}, (_, index) => ({
        index, start_ms: index*1000, text: "Row " + index, words: [], rubies: [], ruby_status: {status:"verified"}
      }));
      const song = { meta:{title:"Test"}, folder_path:"a", lines };
      const empty = { meta:{no_lyrics:true}, folder_path:"b", lines:[] };
      const render = song => flushSync(() => root.render(
        <ViewingMode song={song} player={player} settings={{overlay:{}}} t={EN}
          coverSrc="" clockRef={clockRef} showToast={() => {}} />
      ));
      const one = s => document.querySelector(s);
      const check = (ok, label) => { if (!ok) throw Error(label); };
      const wait = ms => new Promise(resolve => setTimeout(resolve,ms));
      const frames = new Map();
      let id = 0;
      window.requestAnimationFrame = f => {frames.set(++id,f); return id};
      window.cancelAnimationFrame = i => frames.delete(i);
      function frame() {
        const jobs = [...frames.values()];
        frames.clear();
        jobs.forEach(f => f(performance.now()));
      }
      async function run() {
        render(empty);
        frame();
        const vp = one(".vm-lyric-viewport");
        const col = one(".vm-left-col");
        check(one(".vm-no-lyrics") && getComputedStyle(vp).opacity === "0", "empty stage");
        const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
        const motion = getComputedStyle(col);
        if (reduced) {
          check(motion.transitionProperty === "none" || motion.transitionDuration === "0s", "reduced motion disables mode transition");
        } else {
          check(motion.transitionProperty.includes("--vm-side"), "mode-only motion");
        }
        check(getComputedStyle(col).transform === "none", "no persistent translated cover layer");
        check(getComputedStyle(one(".vm-icon-btn")).backgroundColor === "rgba(0, 0, 0, 0)", "transparent controls");
        render(song);
        check(getComputedStyle(one(".vm-line")).visibility === "hidden", "first paint");
        frame();
        check(vp.dataset.ready && one(".vm-line.is-active")?.textContent === "Row 8", "paused position");
        check(one(".vm-line.is-active").style.transform.includes("translate3d"), "position before reveal");
        await wait(20);
        render(empty);
        check(vp.ariaHidden === "true" && one(".vm-line.is-active"), "exit keeps rows");
        render(song);
        frame();
        await wait(250);
        check(one(".vm-line.is-active") && vp.ariaHidden === "false", "rapid reversal");
        const shell = one(".vm-shell");
        col.style.transition = "none";
        void col.offsetWidth;
        col.style.removeProperty("transition");
        for (const [w,h] of [[1180,760],[1920,1080],[1180,760]]) {
          shell.style.width = w + "px";
          shell.style.height = h + "px";
          frame();
          const grid = one(".vm-grid");
          const width = parseFloat(getComputedStyle(grid).gridTemplateColumns);
          check(Math.abs(col.offsetWidth - width) <= 1, "cover column at " + w);
          check(!col.getAnimations().length, "no residual movement");
        }
        shell.style.removeProperty("width");
        shell.style.removeProperty("height");
        col.style.removeProperty("transition");
        for (const action of ["previous","play","next","pause"]) {
          player.is_playing = action === "pause";
          render(song);
          const button = [...document.querySelectorAll(".vm-transport button")][{previous:0,play:1,next:2,pause:1}[action]];
          button.click();
          await wait(20);
          check(calls.at(-1) === "control_playback/mock/"+action, "transport " + action);
        }
        player.connected = false;
        render(song); // Deliberately deliver a stale song and clock on disconnect.
        frame();
        await wait(250);
        check(!one(".vm-line") && one(".vm-transport button").disabled, "cleanup and disconnect");
        check(one(".vm-prog-fill").style.width === "0%" && one(".vm-prog-times span").textContent === "--:--", "disconnect resets stale progress");
        check(one(".vm-title-lg").textContent === EN.waitingPlayback, "disconnect hides stale title");
      }
      run().then(() => document.title = "PASS").catch(e => document.title = "FAIL " + e.message);
    `, loader: "tsx", resolveDir: process.cwd() },
    bundle: true, jsx: "automatic", outfile: join(dir,"test.js"),
    define: { "process.env.NODE_ENV": '"production"' },
  });
  const html = join(dir,"test.html");
  writeFileSync(html, '<title>pending</title><link rel="stylesheet" href="test.css"><style>*{box-sizing:border-box}body{margin:0}</style><main></main><script src="test.js"></script>');
  const chrome = process.env.CHROME_BIN || join(process.env.ProgramFiles || "", "Google/Chrome/Application/chrome.exe");
  const dom = execFileSync(chrome, ["--headless","--no-first-run","--disable-background-networking",
    "--user-data-dir="+join(dir,"profile"),"--window-size=1280,800","--virtual-time-budget=3000",
    "--dump-dom",pathToFileURL(html).href], {encoding:"utf8",timeout:25000,windowsHide:true});
  if (!dom.includes("<title>PASS</title>")) throw Error(dom.match(/<title>.*?<\/title>/)?.[0] || "No result");
  console.log("Viewing Mode transitions, paused frame and playback controls passed");
} finally {
  rmSync(dir,{recursive:true,force:true,maxRetries:5});
}
