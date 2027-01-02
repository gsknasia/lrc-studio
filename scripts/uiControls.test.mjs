import { build } from "esbuild";
import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const dir = mkdtempSync(join(tmpdir(), "lrc-ui-controls-"));
try {
  await build({
    stdin: { contents: `
      import React, {useState} from "react";
      import { createRoot } from "react-dom/client";
      import { flushSync } from "react-dom";
      import { FontSizeControl, FpsLimitControl } from "./src/main/components/controls/SettingControls";
      import { RubyEditModal } from "./src/main/components/RubyEditModal";
      import { EN } from "./src/shared/locales/en";
      import "./src/main/styles.css";
      import "./src/main/viewing.css";
      const one = s => document.querySelector(s);
      const check = (ok,label) => { if (!ok) throw Error(label); };
      const wait = ms => new Promise(resolve=>setTimeout(resolve,ms));
      const commits=[];
      const ruby={folderPath:"mock",lineText:"日本語",lineIndex:0,ruby:{char_start:0,char_end:3,base:"日本語",reading:"にほんご"},newReading:"にほんご",saveGlobal:false};
      function Fixture() {
        const [size,setSize]=useState(100);
        const [opened,setOpened]=useState(false);
        return <>
          <div className="main-area" style={{width:240,height:100}}>
            <div className="topbar">
              <span>Title</span>
              <div className="topbar-tools-anchor">
                <button className="topbar-icon-btn">Tools</button>
                <div className="topbar-floating-drawer open">
                  {[0,1,2,3,4].map(i=><button className="topbar-icon-btn" key={i}>A</button>)}
                </div>
              </div>
            </div>
          </div>
          <section className="settings-card" style={{width:270}}>
            <div className="setting-rows">
              <div className="setting-row"><div className="setting-row-info"><span>Frame rate control</span></div>
                <FpsLimitControl label="FPS" value={120} unlimited="Native" onCommit={()=>{}}/>
              </div>
            </div>
            <div className="typo-list"><div className="typo-row">
              <span className="typo-label">UI scale</span>
              <button>Family name</button>
              <FontSizeControl inline commitOnRelease unit="%" min={85} max={180} value={size} onCommit={v=>{commits.push(v);setSize(v);}}/>
            </div></div>
            <div className="color-grid">{[0,1,2].map(i=><label key={i} className="color-swatch-card"><span className="color-swatch-dot"/><span className="color-swatch-meta"><span className="color-swatch-name">Active color</span><span className="color-swatch-hex">#123456</span></span></label>)}</div>
            <div className="lyrics-dir-controls"><input className="input" value="C:/Music" readOnly/><button className="btn">Save and reload</button><button className="btn">Open directory</button><button className="btn">Log</button></div>
          </section>
          <button id="open-ruby" onClick={()=>setOpened(true)}>Edit ruby</button>
          {opened && <RubyEditModal editingRuby={ruby} onChange={()=>{}} onClose={()=>setOpened(false)} onSave={()=>{}} t={EN}/>}
        </>;
      }
      const root=createRoot(one("main"));
      const cross=(outside,inner)=> inner.getBoundingClientRect().left<outside.getBoundingClientRect().left-.5||inner.getBoundingClientRect().right>outside.getBoundingClientRect().right+.5;
      function sendTab(shiftKey=false){
        window.dispatchEvent(new KeyboardEvent("keydown",{key:"Tab",shiftKey,cancelable:true}));
      }
      async function run(){
        flushSync(()=>root.render(<Fixture/>));
        await wait(250);
        const drawer=one(".topbar-floating-drawer"), topbar=one(".topbar");
        check(!cross(topbar,drawer),"narrow drawer lies inside topbar");
        check(drawer.getBoundingClientRect().width>150,"drawer is not constrained to 29px anchor");
        const card=one(".settings-card"), fps=one(".fps-slider-control"), typo=one(".typo-row");
        check(getComputedStyle(fps.parentElement).flexDirection==="column","FPS row stacks");
        check(getComputedStyle(typo).gridTemplateColumns.split(" ").length===1,"typography stacks at narrow container");
        check(getComputedStyle(one(".color-grid")).gridTemplateColumns.split(" ").length===1,"color cards stack");
        for(const el of card.querySelectorAll("input,button,.color-swatch-card"))check(!cross(card,el),"settings controls remain in card: "+el.className);
        check(one(".lyrics-dir-controls").getBoundingClientRect().height>one(".lyrics-dir-controls input").getBoundingClientRect().height,"directory controls wrap");

        const range=one(".inline-size-ctrl input[type=range]"), num=one(".size-num-input");
        range.setPointerCapture=()=>{};
        flushSync(()=>range.dispatchEvent(new PointerEvent("pointerdown",{pointerId:1,bubbles:true})));
        flushSync(()=>{
          Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(range,"155");
          range.dispatchEvent(new Event("input",{bubbles:true}));
        });
        check(num.value==="155"&&commits.length===0,"drag number previews without committing");
        flushSync(()=>range.dispatchEvent(new PointerEvent("pointerup",{pointerId:1,bubbles:true})));
        check(num.value==="155"&&commits.join()==="155","drag commits exactly once on release");

        const open=one("#open-ruby");
        open.focus();
        flushSync(()=>open.click());
        const dialog=one(".modal"), first=dialog.querySelector("input"), last=[...dialog.querySelectorAll("button")].at(-1);
        check(document.activeElement===first,"ruby editor focuses first input");
        first.blur(); sendTab();
        check(document.activeElement===first,"ruby editor traps forward tab from body");
        first.blur(); sendTab(true);
        check(document.activeElement===last,"ruby editor traps reverse tab from body");
        sendTab();
        check(document.activeElement===first,"ruby editor wraps last to first");
        flushSync(()=>window.dispatchEvent(new KeyboardEvent("keydown",{key:"Escape"})));
        check(!one(".modal")&&document.activeElement===open,"ruby close restores initial focus");
        root.unmount();
      }
      run().then(()=>document.title="PASS").catch(e=>document.title="FAIL: "+e.message);
    `, loader: "tsx", resolveDir: process.cwd() },
    bundle: true, jsx: "automatic", outfile: join(dir,"test.js"),
    define: { "process.env.NODE_ENV": '"production"' },
  });
  const html=join(dir,"test.html");
  writeFileSync(html,'<title>pending</title><link rel="stylesheet" href="test.css"><main></main><script src="test.js"></script>');
  const chrome=process.env.CHROME_BIN||join(process.env.ProgramFiles||"","Google/Chrome/Application/chrome.exe");
  const dom=execFileSync(chrome,["--headless","--no-first-run","--disable-background-networking","--user-data-dir="+join(dir,"profile"),"--window-size=420,720","--virtual-time-budget=3000","--dump-dom",pathToFileURL(html).href],{encoding:"utf8",timeout:25000,windowsHide:true});
  if(!dom.includes("<title>PASS</title>"))throw Error(dom.match(/<title>.*?<\/title>/)?.[0]||"No result");
  console.log("Responsive controls, live scale drag preview and ruby dialog keyboard focus passed");
} finally {rmSync(dir,{recursive:true,force:true,maxRetries:5});}
