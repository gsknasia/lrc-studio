import { build } from "esbuild";
import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const dir=mkdtempSync(join(tmpdir(),"lrc-player-sync-"));
try {
  await build({
    stdin: { contents: `
      import React, {useState,useRef} from "react";
      import {createRoot} from "react-dom/client";
      import {flushSync} from "react-dom";
      import {usePlayerSync} from "./src/main/hooks/usePlayerSync";
      import {useCoverArt} from "./src/main/hooks/useCoverArt";
      import {EN} from "./src/shared/locales/en";
      const check=(ok,msg)=>{if(!ok)throw Error(msg);};
      const wait=ms=>new Promise(r=>setTimeout(r,ms));
      let seq=0, callbacks=new Map(), events=new Map(), initialize, pendingManual=[];
      const basePlayer={connected:true,app_id:"qqmusic",title:"Previous",artist:"Artist",album:"Album",is_playing:false,position_ms:1000,duration_ms:15000,has_timeline:true,seek_id:1,thumbnail_data_url:null,smtc_sessions:[],active_session_filter:"auto"};
      const laterPlayer={...basePlayer,title:"Next",position_ms:2000};
      const song=(title,off)=>({meta:{title,artist:"Artist",album:"Album",offset_ms:off,folder_name:title},folder_path:title,lines:[]});
      const settings={global_offset_ms:10};
      window.__TAURI_INTERNALS__={
        transformCallback(fn){const id=++seq;callbacks.set(id,fn);return id;},
        unregisterCallback(id){callbacks.delete(id);},
        invoke(cmd,args){
          if(cmd==="plugin:event|listen"){
            const entries=events.get(args.event)||[];
            entries.push(args.handler);events.set(args.event,entries);
            return Promise.resolve(args.handler);
          }
          if(cmd==="get_initial_state")return new Promise(r=>initialize=r);
          if(cmd==="get_cached_cover")return Promise.resolve(null);
          if(cmd==="resolve_album_cover")return Promise.resolve([]);
          if(cmd==="apply_manual_cover")return new Promise(r=>pendingManual.push(r));
          return Promise.resolve(null);
        }
      };
      window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};
      const emit=(event,payload)=>flushSync(()=>{for(const id of events.get(event)||[])callbacks.get(id)?.({event,payload,id});});
      let sync, cover;
      function SyncFixture(){
        const [current,setSettings]=useState(null);
        const viewModeRef=useRef("edit");
        sync=usePlayerSync({settings:current,setSettings,t:EN,viewModeRef,tab:"lyrics",setTab:()=>{},showToast:()=>{}});
        return null;
      }
      function CoverFixture(){
        cover=useCoverArt(laterPlayer,"qqmusic","");
        return null;
      }
      const root=createRoot(document.querySelector("main"));
      async function startSync(){
        initialize=undefined;
        flushSync(()=>root.render(<SyncFixture/>));
        for(let i=0;i<20&&!initialize;i++)await wait(10);
        check(initialize,"initial request started");
      }
      async function stopSync(){
        flushSync(()=>root.render(null));
        await wait(10);
        callbacks.clear();events.clear();
      }
      const response=()=>({settings,player:basePlayer,current_song:song("Previous",450),local_songs:[],fetch_status:"ready"});
      const payload=(src,width)=>({data_url:src,source_label:"QQ Music",width,height:width,cached:true,manual:true});
      async function run(){
        await startSync();
        emit("player-meta-updated",laterPlayer);
        initialize(response());await wait(30);
        check(sync.player.title==="Next","new player metadata retained");
        check(sync.playingSong===null,"old initial song rejected");
        check(sync.clockRef.current.effectiveOffsetMs===10,"no previous track offset in clock");
        check(sync.clockRef.current.basePosMs===2000,"clock reflects later player");
        await stopSync();

        await startSync();
        emit("player-meta-updated",laterPlayer);
        emit("song-loaded",song("Next",80));
        emit("settings-updated",{global_offset_ms:20});
        const revision=sync.songRevisionRef.current;
        initialize(response());await wait(30);
        check(sync.songRevisionRef.current===revision,"initial snapshot cannot supersede song event");
        check(sync.playingSong.meta.title==="Next","new song retained");
        check(sync.clockRef.current.effectiveOffsetMs===100,"latest song and settings offset");
        // SMTC may still report its previous position and offsets while disconnected.
        emit("player-tick",{...laterPlayer,connected:false,is_playing:true,effective_offset_ms:100});
        await wait(20);
        check(sync.clockRef.current.basePosMs===0 && sync.clockRef.current.durationMs===0
          && sync.clockRef.current.effectiveOffsetMs===0 && !sync.clockRef.current.isPlaying,
          "disconnect clears live clock despite stale SMTC values");
        await stopSync();

        flushSync(()=>root.render(<CoverFixture/>));await wait(20);
        const earlier=cover.applyManualCover("first.jpg");
        const later=cover.applyManualCover("second.jpg");
        check(pendingManual.length===2,"both manual requests dispatched");
        pendingManual[1](payload("data:image/png;base64,SECOND",1000));
        await later; await wait(20);
        check(cover.coverSrc.endsWith("SECOND"),"latest cover published");
        pendingManual[0](payload("data:image/png;base64,FIRST",800));
        await earlier; await wait(20);
        check(cover.coverSrc.endsWith("SECOND"),"late old manual reply ignored");
        root.unmount();
      }
      run().then(()=>{document.title="PASS";}).catch(err=>{document.title="FAIL: "+err.message;});
    `, resolveDir:process.cwd(), loader:"tsx" },
    bundle:true, jsx:"automatic", outfile:join(dir,"test.js"),define:{"process.env.NODE_ENV":'"production"'},
  });
  const html=join(dir,"test.html");
  writeFileSync(html,'<title>pending</title><main></main><script src="test.js"></script>');
  const chrome=process.env.CHROME_BIN||join(process.env.ProgramFiles||"","Google/Chrome/Application/chrome.exe");
  const dom=execFileSync(chrome,["--headless","--no-first-run","--disable-background-networking","--user-data-dir="+join(dir,"profile"),"--window-size=420,220","--virtual-time-budget=3000","--dump-dom",pathToFileURL(html).href],{encoding:"utf8",timeout:25000,windowsHide:true});
  if(!dom.includes("<title>PASS</title>"))throw Error(dom.match(/<title>.*?<\/title>/)?.[0]||"No result");
  console.log("Player initialization race, authoritative revisions and manual-cover order passed");
} finally {rmSync(dir,{recursive:true,force:true,maxRetries:5});}
