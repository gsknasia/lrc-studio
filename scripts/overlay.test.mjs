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
      const firstLine = {...line(0,1000,"日本語"),rubies:[{char_start:0,char_end:3,base:"日本語",reading:"にほんご"}],ruby_status:{status:"verified"}};
      const secondLine = {...line(1,4000,"中国語"),words:[{start_ms:4200,duration_ms:800,text:"中国語",char_start:0,char_end:3}],rubies:[{char_start:0,char_end:3,base:"中国語",reading:"ちゅうごくご"}],ruby_status:{status:"verified"}};
      const song = {folder_path:"mock",meta:{lyric_type:"verbatim",offset_ms:0},lines:[firstLine,secondLine],raw_files_present:{}};
      const init = {settings:null,connected:true,app_id:"mock",title:"Fixture",artist:"Artist",album:"Album",is_playing:true,position_ms:1000,duration_ms:8000,current_song:song};
      window.__TAURI_INTERNALS__ = {
        transformCallback(fn){const id=++next;callbacks.set(id,fn);return id;},
        unregisterCallback(id){callbacks.delete(id);},
        async invoke(cmd,args){if(cmd==="plugin:event|listen"){handlers.set(args.event,args.handler);return args.handler;} if(cmd==="get_overlay_initial_state")return init; return null;}
      };
      window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {unregisterListener(){}};
      const root=createRoot(document.querySelector("main"));
      const emit = (event,payload) => flushSync(() => callbacks.get(handlers.get(event))({event,id:0,payload}));
      const tick = (pos,playing=false) => emit("player-tick",{...init,position_ms:pos,is_playing:playing,effective_offset_ms:0});
      const lyric=()=>document.querySelector(".lyric-main-line");
      const sweep=()=>Array.from(lyric().querySelectorAll("[data-sweep]"),el=>Number.parseFloat(el.style.getPropertyValue("--sweep")));
      const all=(v)=>sweep().length>0 && sweep().every(p=>Math.abs(p-v)<.1);
      const seek=(pos,playing=false)=>{tick(pos,playing); frame(20);};
      async function run(){
        flushSync(()=>root.render(<OverlayApp/>));
        await wait(30);
        frame(20); await wait(20);
        const toolbar=document.querySelector(".overlay-toolbar");
        const shell=document.querySelector(".overlay-shell");
        const toolbarRect=toolbar.getBoundingClientRect(), shellRect=shell.getBoundingClientRect();
        check(toolbarRect.width>shellRect.width/2,"toolbar uses more than half of available width");
        check(toolbarRect.left>=shellRect.left+6&&toolbarRect.right<=shellRect.right-6,"toolbar remains inside narrow shell");
        toolbar.querySelector("button").focus();
        check(getComputedStyle(toolbar).pointerEvents==="auto","keyboard focus reveals toolbar");
        const word=document.querySelector("[data-sweep-start]");
        check(word && word.textContent==="日本語","first timed word");
        const rt=document.querySelector(".lyric-rt.karaoke-chunk");
        const base=document.querySelector(".lyric-ruby-base");
        const strut=document.querySelector(".lyric-ruby-strut");
        check(rt && base && strut,"ruby fixture rendered");
        const expectedRubyHeight=Number.parseFloat(getComputedStyle(rt).getPropertyValue("--ov-ruby-lh"));
        check(Math.abs(rt.getBoundingClientRect().height-expectedRubyHeight)<1,"ruby height "+rt.getBoundingClientRect().height+" != "+expectedRubyHeight);
        check(Math.abs(base.getBoundingClientRect().top-rt.getBoundingClientRect().bottom-1)<1,"ruby must sit directly above base");
        check(Math.abs(rt.parentElement.getBoundingClientRect().height-strut.getBoundingClientRect().height)<1,"ruby must fit reserved height");
        const initial=Number.parseFloat(word.style.getPropertyValue("--sweep"));
        frame(450);
        const middle=Number.parseFloat(word.style.getPropertyValue("--sweep"));
        check(word===document.querySelector("[data-sweep-start]"), "sweep preserves DOM identity");
        check(middle>initial && middle<100, "sweep progress "+initial+" -> "+middle);
        frame(700);
        check(Number.parseFloat(word.style.getPropertyValue("--sweep"))===100,"finish sweep");
        check(frames.size===0,"interlude sleeps until next line");
        // A data-sweep element may have been mutated to 100% by the
        // animation clock. The new commit must reset it, even if React
        // reuses exactly the same ruby/base nodes.
        seek(500);
        check(lyric().textContent.includes("日本語")&&all(0),"seek back to prelude resets old line");
        seek(1500);
        check(all(50),"paused seek within line updates base and ruby");
        seek(4000);
        check(lyric().textContent.includes("中国語")&&all(0),"paused new line with delayed first word remains inactive");
        seek(4600);
        check(all(50),"paused seek on second line");
        seek(5100);
        check(all(100),"completed second line");
        seek(1000);
        check(lyric().textContent.includes("日本語")&&all(0),"backward seek changes line and sweep atomically");

        // Actual rendered timing includes a compound ruby over word gaps,
        // and an uncovered suffix inherits its line interval.
        const gapLine = {...line(0,1000,"世界!"),duration_ms:1000,words:[
          {start_ms:1800,duration_ms:0,text:"界",char_start:1,char_end:2},
          {start_ms:1000,duration_ms:100,text:"世",char_start:0,char_end:1}
        ],rubies:[{char_start:0,char_end:2,base:"世界",reading:"せかい"}],ruby_status:{status:"verified"}};
        tick(1300,true);
        emit("song-loaded",{...song,folder_path:"gap",lines:[gapLine]});
        check(lyric().textContent.includes("世界"),"song replacement commits current clock");
        frame(20);
        const gapRuby=document.querySelector(".lyric-rt");
        const tail=[...lyric().querySelectorAll("[data-sweep]")].find(el=>el.textContent==="!");
        const gapInitial=Number.parseFloat(gapRuby.style.getPropertyValue("--sweep"));
        const tailInitial=Number.parseFloat(tail.style.getPropertyValue("--sweep"));
        check(frames.size===1,"ruby and uncovered suffix animate even between raw words");
        frame(100);
        check(Number.parseFloat(gapRuby.style.getPropertyValue("--sweep"))>gapInitial&&Number.parseFloat(tail.style.getPropertyValue("--sweep"))>tailInitial,"sweep crosses timing gap");
        seek(1800,true);
        check(frames.size===1,"zero-duration word retains paint frame");
        frame(10);
        const instant=[...lyric().querySelectorAll("[data-sweep]")].find(el=>el.textContent==="界");
        check(Number.parseFloat(instant.style.getPropertyValue("--sweep"))===100,"zero-duration word completes");
        frame(250);
        check(all(100)&&frames.size===0,"suffix and compound reading finish before sleeping");

        // With unsorted raw words and no ruby/untimed suffix, sleep until
        // the actual earliest future interval, never the first array item.
        const unsorted={...line(0,1000,"ABC"),words:[
          {start_ms:1900,duration_ms:50,text:"C",char_start:2,char_end:3},
          {start_ms:1500,duration_ms:50,text:"B",char_start:1,char_end:2},
          {start_ms:1000,duration_ms:50,text:"A",char_start:0,char_end:1},
        ]};
        tick(1400,true);
        emit("song-loaded",{...song,folder_path:"unsorted",lines:[unsorted]});
        frame(20);
        check(frames.size===0,"unsorted interlude sleeps");
        await wait(100);
        check(frames.size===1,"wakes for earliest upcoming timing");

        // Verbatim children reused by an untimed song must not keep 100%.
        tick(0);
        emit("song-loaded",{...song,folder_path:"line-song",meta:{lyric_type:"line",offset_ms:0},lines:[{...firstLine,words:[]}]});
        check(all(0),"untimed new song shows inactive first line in prelude");
        seek(1000);
        check(all(100),"untimed line highlights on activation");
        seek(0);
        check(all(0),"untimed line clears when returning to prelude");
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
  console.log("Overlay ruby layout, responsive toolbar, DOM sweep, seek, song replacement and timing gaps passed");
} finally {rmSync(dir,{recursive:true,force:true,maxRetries:5});}

