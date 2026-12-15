import {useEffect,useRef,useState,type ReactNode} from "react";
import type {Language} from "../../../web/types";
import {terminalText} from "./text";
import {Terminals,useTerminals} from "./Terminals";
import {terminalTexts} from "./api";
import {outputLog as buildOutputLog,terminalLog,logFileName,type LogOutputLine} from "./log";
import "./terminal.css";

type Tab="terminal"|"output";
const KEY="bottom-panel";
const MIN=160,MAX=900,DEFAULT=300;
type Saved={tab:Tab;open:boolean;height:number};
function load():Saved{
  try{const v=JSON.parse(localStorage.getItem(KEY)??"{}") as Partial<Saved>;return {tab:v.tab==="output"?"output":"terminal",open:false,height:typeof v.height==="number"&&v.height>=MIN&&v.height<=MAX?v.height:DEFAULT}}
  catch{return {tab:"terminal",open:false,height:DEFAULT}}
}

/** The panel under the department scene: the user's own terminals and the agents' Output log.
 * `outputCount` is the number of Output entries, to show how many arrived while another tab was open. */
export function BottomPanel({language,departmentId,dark,output,outputCount,outputLog,tourOutput=false}:{language:Language;departmentId:string|null;dark:boolean;output:ReactNode;outputCount:number;tourOutput?:boolean;outputLog:()=>{lines:LogOutputLine[];dropped:boolean;scope:string;fileScope:string}}){
  const text=terminalText(language);
  // "Copy log" / "Download .log": the selected tab only (Output, or the selected terminal) as it is at the click.
  const [logNote,setLogNote]=useState("");
  const [logBusy,setLogBusy]=useState(false);
  useEffect(()=>{if(!logNote)return;const timer=window.setTimeout(()=>setLogNote(""),2500);return ()=>clearTimeout(timer)},[logNote]);
  /** null: the Terminal tab has no terminal to export. Throws when the terminal could not be read. */
  async function makeLog():Promise<{content:string;name:string}|null>{
    const now=Date.now(),es=language==="es";
    if(tab==="output"){const {lines,dropped,scope,fileScope}=outputLog();return {content:buildOutputLog({now,es,scope,output:lines,dropped}),name:logFileName("output",fileScope,now)}}
    const all=await terminalTexts();
    const chosen=all.find(t=>t.id===terminals.selected)??all[0];
    if(!chosen)return null;
    return {content:terminalLog({now,es,terminal:chosen}),name:logFileName("terminal",chosen.name,now)};
  }
  async function copyLog(){
    setLogBusy(true);
    try{const log=await makeLog();if(!log){setLogNote(text.noTerminalToExport);return}await navigator.clipboard.writeText(log.content);setLogNote(text.logCopied)}
    catch{setLogNote(text.logFailed)}
    finally{setLogBusy(false)}
  }
  async function downloadLog(){
    setLogBusy(true);
    try{
      const log=await makeLog();
      if(!log){setLogNote(text.noTerminalToExport);return}
      const url=URL.createObjectURL(new Blob([log.content],{type:"text/plain;charset=utf-8"}));
      const link=document.createElement("a");link.href=url;link.download=log.name;document.body.append(link);link.click();link.remove();
      window.setTimeout(()=>URL.revokeObjectURL(url),10_000);
      setLogNote(text.logDownloaded);
    }catch{setLogNote(text.logFailed)}finally{setLogBusy(false)}
  }
  const [saved,setSaved]=useState(load);
  const savedRef=useRef(saved);savedRef.current=saved;
  const beforeTour=useRef<Saved|null>(null);
  useEffect(()=>{
    if(tourOutput){
      if(!beforeTour.current)beforeTour.current=savedRef.current;
      setSaved(current=>({...current,open:true,tab:"output"}));
    }else if(beforeTour.current){
      const previous=beforeTour.current;beforeTour.current=null;setSaved(previous);
    }
  },[tourOutput]);
  const {tab,open,height}=saved;
  useEffect(()=>{try{localStorage.setItem(KEY,JSON.stringify(saved))}catch{/* storage unavailable */}},[saved]);
  const update=(change:Partial<Saved>)=>setSaved(current=>({...current,...change}));
  const terminals=useTerminals();
  // Entries seen while the Output tab was open; the difference is the badge.
  const [seen,setSeen]=useState(outputCount);
  useEffect(()=>{if(open&&tab==="output")setSeen(outputCount)},[open,tab,outputCount]);
  const unseen=Math.max(0,outputCount-seen);
  const drag=useRef<{y:number;height:number}|null>(null);
  const tabs:{id:Tab;label:string}[]=[{id:"terminal",label:text.terminalTab},{id:"output",label:text.outputTab}];
  const tabRefs=useRef<Record<Tab,HTMLButtonElement|null>>({terminal:null,output:null});
  function onTabKey(event:React.KeyboardEvent){
    if(event.key!=="ArrowLeft"&&event.key!=="ArrowRight"&&event.key!=="Home"&&event.key!=="End")return;
    event.preventDefault();
    const index=tabs.findIndex(t=>t.id===tab);
    const next=event.key==="Home"?0:event.key==="End"?tabs.length-1:(index+(event.key==="ArrowRight"?1:-1)+tabs.length)%tabs.length;
    update({tab:tabs[next].id,open:true});tabRefs.current[tabs[next].id]?.focus();
  }
  return <><button type="button" className="sidebar-toggle terminal-toggle" aria-label={unseen>0&&!(open&&tab==="output")?`${text.panel} — ${language==="es"?"hay actividad nueva en Output":"new Output activity"}`:text.panel} title={text.panel} aria-expanded={open} aria-controls="bottom-panel" onClick={()=>update({open:!open})}><svg aria-hidden="true" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><rect x="3" y="4" width="18" height="16" rx="2"/><path d="m7 9 3 3-3 3m5 0h5"/></svg>{unseen>0&&!(open&&tab==="output")&&<span className="terminal-unread-dot" aria-hidden="true"/>}</button>
  <section id="bottom-panel" className="bottom-panel terminal-overlay" aria-label={text.panel} hidden={!open}>
    {open&&<div className="bottom-panel-resize" role="separator" aria-orientation="horizontal" aria-label={text.resize} aria-valuemin={MIN} aria-valuemax={MAX} aria-valuenow={height} tabIndex={0}
      onPointerDown={e=>{e.currentTarget.setPointerCapture(e.pointerId);drag.current={y:e.clientY,height}}}
      onPointerMove={e=>{if(!drag.current||!e.currentTarget.hasPointerCapture(e.pointerId))return;update({height:Math.max(MIN,Math.min(MAX,Math.round(drag.current.height+drag.current.y-e.clientY)))})}}
      onPointerUp={()=>{drag.current=null}}
      onKeyDown={e=>{if(e.key==="ArrowUp"){e.preventDefault();update({height:Math.min(MAX,height+24)})}else if(e.key==="ArrowDown"){e.preventDefault();update({height:Math.max(MIN,height-24)})}}}/>}
    <div className="bottom-panel-bar">
      <div role="tablist" aria-label={text.panel} className="bottom-panel-tabs" onKeyDown={onTabKey}>
        {tabs.map(t=><button key={t.id} data-tour={t.id==="output"?"output":undefined} ref={el=>{tabRefs.current[t.id]=el}} type="button" role="tab" id={`bottom-tab-${t.id}`} aria-controls={`bottom-pane-${t.id}`} aria-selected={open&&tab===t.id} tabIndex={tab===t.id?0:-1}
          onClick={()=>update({tab:t.id,open:true})}>
          {t.label}{t.id==="output"&&unseen>0&&!(open&&tab==="output")&&<><span className="bottom-panel-badge" aria-hidden="true">{unseen>99?"99+":unseen}</span><span className="visually-hidden">{language==="es"?`, ${unseen} nuevas`:`, ${unseen} new`}</span></>}
          {t.id==="terminal"&&!!terminals.list?.length&&<span className="bottom-panel-count" aria-hidden="true">{terminals.list.length}</span>}
        </button>)}
      </div>
      <div className="bottom-panel-actions" role="group" aria-label={text.logActions}>
        <span className="bottom-panel-note" role="status" aria-live="polite">{logNote}</span>
        <button type="button" className="bottom-panel-action" disabled={logBusy} aria-label={text.copyLog} title={`${text.copyLog}. ${text.logHint}`} onClick={()=>void copyLog()}><span aria-hidden="true">⧉</span><span className="bottom-panel-action-label">{text.copyLog}</span></button>
        <button type="button" className="bottom-panel-action" disabled={logBusy} aria-label={text.downloadLog} title={`${text.downloadLog}. ${text.logHint}`} onClick={()=>void downloadLog()}><span aria-hidden="true">⤓</span><span className="bottom-panel-action-label">{text.downloadLog}</span></button>
      <button type="button" className="bottom-panel-toggle" aria-label={text.collapse} title={text.collapse} onClick={()=>{update({open:false});document.querySelector<HTMLButtonElement>(".terminal-toggle")?.focus()}}>×</button>
      </div>
    </div>
    <div className="bottom-panel-body" style={{height}} hidden={!open}>
      <div role="tabpanel" id="bottom-pane-terminal" aria-labelledby="bottom-tab-terminal" hidden={tab!=="terminal"} className="bottom-pane">
        <Terminals state={terminals} departmentId={departmentId} visible={open&&tab==="terminal"} dark={dark} text={text}/>
      </div>
      <div role="tabpanel" id="bottom-pane-output" aria-labelledby="bottom-tab-output" hidden={tab!=="output"} className="bottom-pane">{output}</div>
    </div>
  </section></>;
}
