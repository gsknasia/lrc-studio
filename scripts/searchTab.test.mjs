// UI regression for the split SearchTab; no real network or player calls.
import { build } from "esbuild";
import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const dir = mkdtempSync(join(tmpdir(), "lrc-search-"));
try {
  await build({
    stdin: { contents: `
      import React from "react";
      import { createRoot } from "react-dom/client";
      import { flushSync } from "react-dom";
      import { SearchTab } from "./src/main/components/SearchTab";
      import { EN } from "./src/shared/locales/en";

      const one = s => document.querySelector(s);
      const check = (ok, label) => { if (!ok) throw Error(label); };
      const wait = ms => new Promise(resolve => setTimeout(resolve, ms));
      const click = el => { check(el, "missing control"); el.click(); };
      const tabs = () => [...document.querySelectorAll('[role="tab"]')];
      const cover = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='20' height='20'%3E%3Crect width='20' height='20' fill='teal'/%3E%3C/svg%3E";
      const candidate = {source:"qqmusic", source_id:"1", title:"Fixture song", artist:"Fixture artist", album:"Fixture album", duration_ms:20000, score:100};
      const coverCandidate = {source:"qqmusic",title:candidate.title,artist:candidate.artist,album:candidate.album,cover_url:cover,kind:"album"};
      const coverInfo = {src:cover,sourceLabel:"SMTC",width:20,height:20,cached:false,manual:false};
      const candidates = [candidate], previewCache = {};
      let generation = 0, searchCount = 0, probeChannel, picked = "", pickCount = 0, previewed = false, applied;
      window.__TAURI_INTERNALS__ = {
        transformCallback: () => 1,
        unregisterCallback: () => {},
        invoke: async (cmd, args) => {
          if (cmd === "cancel_cover_probes") return ++generation;
          if (cmd === "search_covers_online") { searchCount++; return [coverCandidate]; }
          if (cmd === "probe_cover_resolutions") {
            probeChannel = args.onResult;
            probeChannel.onmessage({cover_url:cover,hd_url:cover,width:800,height:800});
          }
          return null;
        },
      };
      let player = {connected:true,app_id:"mock",title:"Fixture song",artist:"Fixture artist",album:"Fixture album"};
      const root = createRoot(one("main"));
      function render() {
        flushSync(() => root.render(
          <SearchTab searchQuery="Fixture" onSearchQueryChange={() => {}} searching={false}
            onSearch={() => {}} candidates={candidates} applyingId={null}
            expandedPreviewKey={null} previewLoadingKey={null} previewCache={previewCache}
            onTogglePreview={() => { previewed = true; }}
            onApplyCandidate={(c, overrides, bind) => { applied = {c, overrides, bind}; }}
            player={player} coverInfo={coverInfo} canBindCover={true}
            onApplyManualCover={async url => { picked = url; pickCount++; return { source_label:"QQ Music", width:800, height:800 }; }}
            onResetTrackCover={async () => {}} onShowToast={() => {}} t={EN} />
        ));
      }
      async function run() {
        render(); await wait(20);
        check(one(".candidate-card"), "lyric result rendered");
        click(one('.search-overrides input')); await wait(20);
        const actions = [...one(".candidate-item").querySelectorAll("button")];
        click(actions[0]); check(previewed, "lyrics preview callback");
        click(actions.at(-1)); check(applied?.bind && applied.overrides.replaceTrans, "apply and override preserved");
        click(tabs()[1]); await wait(20);
        click(one(".search-bar button")); await wait(50);
        check(searchCount === 1 && one(".cover-card"), "cover search result");
        check(one(".cover-res-badge")?.textContent.includes("800"), "cover resolution callback");
        click(one(".cover-card-art")); await wait(30);
        check(one(".cover-lightbox-card") && one(".cover-lightbox-title")?.textContent === candidate.album, "cover portal");
        const close=one(".cover-lightbox-close");
        const apply=one(".cover-lightbox-footer button");
        check(document.activeElement===close,"preview focuses close button");
        close.blur();
        window.dispatchEvent(new KeyboardEvent("keydown",{key:"Tab",cancelable:true}));
        check(document.activeElement===close,"tab from body restores modal focus");
        close.blur();
        window.dispatchEvent(new KeyboardEvent("keydown",{key:"Tab",shiftKey:true,cancelable:true}));
        check(document.activeElement===apply,"shift-tab from body restores last modal action");
        window.dispatchEvent(new KeyboardEvent("keydown",{key:"Tab",cancelable:true}));
        check(document.activeElement===close,"tab wraps from last modal action");
        click(apply); click(apply); await wait(20);
        check(picked === cover && pickCount === 1, "manual cover callback");
        // Opening another preview during its closing animation must refocus.
        window.dispatchEvent(new KeyboardEvent("keydown", {key:"Escape"})); await wait(20);
        click(one(".cover-card-art")); await wait(20);
        check(document.activeElement===one(".cover-lightbox-close"),"reopened preview regains focus");
        window.dispatchEvent(new KeyboardEvent("keydown", {key:"Escape"})); await wait(200);
        check(!one(".cover-lightbox-card"), "escape closes portal");
        click(tabs()[0]); await wait(20);
        check(one('.search-overrides input').checked, "lyrics override persists through mode switches");
        click(tabs()[1]); await wait(20);
        check(one(".cover-card") && searchCount === 1, "cover results persist through mode switches");
        player = {...player,title:"Next fixture song"}; render(); await wait(30);
        check(!one(".cover-card"), "new track clears old cover results");
        probeChannel?.onmessage({cover_url:cover,hd_url:cover,width:999,height:999}); await wait(20);
        check(!one(".cover-card") && !one(".cover-lightbox-card"), "late probe cannot restore stale UI");
        root.unmount();
      }
      run().then(() => document.title="PASS").catch(e => document.title="FAIL "+e.message);
    `, loader: "tsx", resolveDir: process.cwd() },
    bundle: true, jsx: "automatic", outfile: join(dir, "test.js"),
    define: { "process.env.NODE_ENV": '"production"' },
  });
  const html = join(dir, "test.html");
  writeFileSync(html, '<title>pending</title><main></main><script src="test.js"></script>');
  const chrome = process.env.CHROME_BIN || join(process.env.ProgramFiles || "", "Google/Chrome/Application/chrome.exe");
  const dom = execFileSync(chrome, ["--headless", "--no-first-run", "--disable-background-networking",
    "--user-data-dir=" + join(dir, "profile"), "--window-size=1280,800", "--virtual-time-budget=3000",
    "--dump-dom", pathToFileURL(html).href], { encoding: "utf8", timeout: 25000, windowsHide: true });
  if (!dom.includes("<title>PASS</title>")) throw Error(dom.match(/<title>.*?<\/title>/)?.[0] || "No result");
  console.log("SearchTab mode switching, preview, cover probe, and manual selection passed");
} finally {
  rmSync(dir, { recursive: true, force: true, maxRetries: 5 });
}
