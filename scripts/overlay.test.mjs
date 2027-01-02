import { build } from "esbuild";
import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
const dir = mkdtempSync(join(tmpdir(), "lrc-overlay-"));
try {
  await build({
    stdin: { contents: `
      import React from "react";
      import { createRoot } from "react-dom/client";
      import { flushSync } from "react-dom";
      import OverlayApp from "./src/overlay/OverlayApp";
      import "./src/overlay/overlay.css";
      let next = 0, frames = new Map(), callbacks = new Map(), handlers = new Map();
      window.requestAnimationFrame = fn => { const id=++next; frames.set(id,fn); return id; };
      window.cancelAnimationFrame = id => frames.delete(id);
      let clockNow = 10000;
      Object.defineProperty(performance, "now", { configurable: true, value: () => clockNow });
      const frame = delta => { clockNow += delta; const pending = [...frames.values()]; frames.clear(); flushSync(()=>pending.forEach(fn=>fn(clockNow))); };
      const wait = ms => new Promise(resolve=>setTimeout(resolve,ms));
      const check=(ok,what)=>{if(!ok)throw Error(what);};
      const line = (i,start,text) => ({index:i,start_ms:start,duration_ms:1000,text,words:[{start_ms:start,duration_ms:1000,text,char_start:0,char_end:text.length}],translation:null,romaji:null,rubies:[],ruby_status:{status:"none"}});
      const song = {folder_path:"mock",meta:{lyric_type:"verbatim",offset_ms:0},lines:[line(0,1000,"First"),line(1,4000,"Second")],raw_files_present:{}};
      const init = {settings:null,connected:true,app_id:"mock",title:"Fixture",artist:"Artist",album:"Album",is_playing:true,position_ms:1000,duration_ms:8000,current_song:song};
      window.__TAURI_INTERNALS__ = {
        transformCallback(fn){const id=++next;callbacks.set(id,fn);return id;},
        unregisterCallback(id){callbacks.delete(id);},
        async invoke(cmd,args){if(cmd==="plugin:event|listen"){handlers.set(args.event,args.handler);return args.handler;} if(cmd==="get_overlay_initial_state")return init; return null;}
      };
      window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {unregisterListener(){}};
      const root=createRoot(document.querySelector("main"));
      async function run(){
        flushSync(()=>root.render(<OverlayApp/>));
        await wait(30);
        frame(20); await wait(20);
        const word=document.querySelector("[data-sweep-start]");
        check(word && word.textContent==="First","first timed word");
        const initial=Number.parseFloat(word.style.getPropertyValue("--sweep"));
        frame(450);
        const middle=Number.parseFloat(word.style.getPropertyValue("--sweep"));
        check(word===document.querySelector("[data-sweep-start]"), "sweep preserves DOM identity");
        check(middle>initial && middle<100, "sweep progress "+initial+" -> "+middle);
        frame(700);
        check(Number.parseFloat(word.style.getPropertyValue("--sweep"))===100,"finish sweep");
        check(frames.size===0,"interlude sleeps until next line");
        document.title="PASS";
      }
      run().catch(err=>{document.title="FAIL: "+err.message;});
    `, resolveDir: process.cwd(), loader: "tsx" },
    bundle: true, jsx: "automatic", outfile: join(dir,"test.js"), define: {"process.env.NODE_ENV":'"production"'},
  });
  const html=join(dir,"test.html");
  writeFileSync(html,'<title>pending</title><link rel="stylesheet" href="test.css"><main></main><script src="test.js"></script>');
  const chrome=process.env.CHROME_BIN||join(process.env.ProgramFiles||"","Google/Chrome/Application/chrome.exe");
  const dom=execFileSync(chrome,["--headless","--no-first-run","--disable-background-networking","--user-data-dir="+join(dir,"profile"),"--window-size=420,220","--virtual-time-budget=3000","--dump-dom",pathToFileURL(html).href],{encoding:"utf8",timeout:25000,windowsHide:true});
  if(!dom.includes("<title>PASS</title>"))throw Error(dom.match(/<title>.*?<\/title>/)?.[0]||"No result");
  console.log("Verbatim overlay sweep and interlude idle regression passed");
} finally {rmSync(dir,{recursive:true,force:true,maxRetries:5});}

