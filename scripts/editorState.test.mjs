import { build } from "esbuild";
import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
const dir = mkdtempSync(join(tmpdir(), "lrc-editor-state-"));
try {
  await build({
    stdin: { contents: `
      import React from "react";
      import { createRoot } from "react-dom/client";
      import { flushSync } from "react-dom";
      import { useOffsetWriter } from "./src/shared/useQueuedWrites";
      import { useLyricsImport } from "./src/main/hooks/useLyricsImport";
      import { useLyricsEditor } from "./src/main/hooks/useLyricsEditor";
      import { EN } from "./src/shared/locales/en";
      const root=createRoot(document.querySelector("main"));
      const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));
      const assert=(v,msg)=>{if(!v)throw Error(msg)};
      const player={connected:true,app_id:"fixture",title:"Fixture",artist:"Artist",album:"Album",duration_ms:180000};
      let currentPlayer=player, revision=0, replyOffset, result, writer, imports, editor, editing=null, override=null, toasts=[], callbacks=0, calls=[];
      const song={folder_path:"fixture",meta:{title:"Fixture",artist:"Artist",album:"Other album",offset_ms:100},lines:[]};
      const selectionId={current:0};
      window.__TAURI_INTERNALS__={async invoke(cmd,args){
        calls.push([cmd,args]);
        if(cmd==="set_song_offset") return new Promise(resolve=>replyOffset=resolve);
        if(cmd==="import_local_lrc") return result;
        if(cmd==="read_raw_companion_file") return "[00:00.000]test\\r\\n";
        return null;
      }};
      function Fixture(){
        writer=useOffsetWriter("fixture",false,e=>{throw e},undefined,()=>{callbacks++},()=>revision);
        imports=useLyricsImport({t:EN,player:currentPlayer,setEditingSong:v=>{editing=v},setManualPlayingOverride:v=>{override=v},selectionId,setTab:()=>{},showToast:v=>toasts.push(v)});
        editor=useLyricsEditor({t:EN,song,syncAfterEdit:()=>{},tab:"files",setTab:()=>{},showToast:v=>toasts.push(v)});
        return null;
      }
      const render=()=>flushSync(()=>root.render(<Fixture/>));
      async function run(){
        render(); await wait(25);
        assert(imports.importTitle==="Fixture" && imports.importArtist==="Artist","connected prefill");
        currentPlayer={...player,connected:false}; render(); await wait(10);
        assert(imports.importTitle==="" && imports.importArtist==="","disconnect clears auto prefill");
        flushSync(()=>imports.setImportTitle("Manual"));
        currentPlayer=player; render(); await wait(10);
        assert(imports.importTitle==="Manual","manual title preserved");
        flushSync(()=>{imports.setImportTitle("Fixture"); imports.setImportArtist("Artist"); imports.setImportText("[00:00.00]test")});
        result={song,published:false};
        await imports.handleImportLrc(); await wait(10);
        assert(editing===song && override===null,"unpublished import is detached, not live");
        flushSync(()=>imports.setImportText("[00:00.00]test"));
        result={song,published:true};
        await imports.handleImportLrc(); await wait(10);
        assert(editing===null && override===true,"published import compares actual album metadata");

        flushSync(()=>writer.add("fixture",0,100));
        const pending=writer.flush();
        await Promise.resolve();
        assert(typeof replyOffset==="function","offset request started");
        revision++;
        replyOffset(song);
        await pending; await wait(10);
        assert(callbacks===0 && writer.value("fixture",0)===null,"stale offset callback ignored and pending cleared");

        flushSync(()=>writer.add("fixture",0,100));
        const next=writer.flush();
        await Promise.resolve();
        assert(calls.at(-1)[1].offsetMs===100,"reset to zero is honored");
        replyOffset(song);
        await next; await wait(10);
        assert(callbacks===1 && writer.value("fixture")===null,"current reply accepted");

        assert(editor.rawContent.includes("\\r\\n"),"original CRLF text loaded");
        flushSync(()=>editor.setRawContent("[00:00.000]edited\\n"));
        assert(editor.rawContent.includes("edited"),"raw draft tracked");
        flushSync(()=>editor.setRawContent("[00:00.000]test\\n"));
        // Undo should remove the persisted dirty draft despite the textarea's LF normalization.
        const persisted=Object.keys(localStorage).filter(key=>key.startsWith("lrcstudio:draft:"));
        assert(persisted.length===0,"CRLF undo clears dirty draft");
        document.title="PASS";
      }
      run().catch(e=>{document.title="FAIL: "+e.message});
    `, resolveDir: process.cwd(), loader:"tsx" },
    bundle:true, jsx:"automatic", outfile:join(dir,"test.js"), define:{"process.env.NODE_ENV":'"production"'},
  });
  const html=join(dir,"test.html");
  writeFileSync(html,'<title>pending</title><main></main><script src="test.js"></script>');
  const chrome=process.env.CHROME_BIN||join(process.env.ProgramFiles||"","Google/Chrome/Application/chrome.exe");
  const dom=execFileSync(chrome,["--headless","--no-first-run","--disable-background-networking","--user-data-dir="+join(dir,"profile"),"--virtual-time-budget=4000","--dump-dom",pathToFileURL(html).href],{encoding:"utf8",timeout:25000,windowsHide:true});
  if(!dom.includes("<title>PASS</title>")) throw Error(dom.match(/<title>.*?<\/title>/)?.[0]||"No result");
  console.log("Import publication, offset authority, and CRLF draft regressions passed");
} finally { rmSync(dir,{recursive:true,force:true,maxRetries:5}); }
