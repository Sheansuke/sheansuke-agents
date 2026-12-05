import {useEffect,useRef,useState,type ReactNode} from "react";
import type {Language} from "../../../web/types";
import {terminalText} from "./text";
import {Terminals,useTerminals} from "./Terminals";
import "./terminal.css";

type Tab="terminal"|"output";
const KEY="bottom-panel";
const MIN=160,MAX=900,DEFAULT=300;
type Saved={tab:Tab;open:boolean;height:number};
function load():Saved{
  try{const v=JSON.parse(localStorage.getItem(KEY)??"{}") as Partial<Saved>;return {tab:v.tab==="output"?"output":"terminal",open:v.open!==false,height:typeof v.height==="number"&&v.height>=MIN&&v.height<=MAX?v.height:DEFAULT}}
  catch{return {tab:"terminal",open:true,height:DEFAULT}}
}

/** The panel under the department scene: the user's own terminals and the agents' Output log.
 * `outputCount` is the number of Output entries, to show how many arrived while another tab was open. */
export function BottomPanel({language,departmentId,dark,output,outputCount}:{language:Language;departmentId:string|null;dark:boolean;output:ReactNode;outputCount:number}){
  const text=terminalText(language);
  const [saved,setSaved]=useState(load);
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
  return <section className={"bottom-panel"+(open?"":" collapsed")} aria-label={text.panel}>
    {open&&<div className="bottom-panel-resize" role="separator" aria-orientation="horizontal" aria-label={text.resize} aria-valuemin={MIN} aria-valuemax={MAX} aria-valuenow={height} tabIndex={0}
      onPointerDown={e=>{e.currentTarget.setPointerCapture(e.pointerId);drag.current={y:e.clientY,height}}}
      onPointerMove={e=>{if(!drag.current||!e.currentTarget.hasPointerCapture(e.pointerId))return;update({height:Math.max(MIN,Math.min(MAX,Math.round(drag.current.height+drag.current.y-e.clientY)))})}}
      onPointerUp={()=>{drag.current=null}}
      onKeyDown={e=>{if(e.key==="ArrowUp"){e.preventDefault();update({height:Math.min(MAX,height+24)})}else if(e.key==="ArrowDown"){e.preventDefault();update({height:Math.max(MIN,height-24)})}}}/>}
    <div className="bottom-panel-bar">
      <div role="tablist" aria-label={text.panel} className="bottom-panel-tabs" onKeyDown={onTabKey}>
        {tabs.map(t=><button key={t.id} ref={el=>{tabRefs.current[t.id]=el}} type="button" role="tab" id={`bottom-tab-${t.id}`} aria-controls={`bottom-pane-${t.id}`} aria-selected={open&&tab===t.id} tabIndex={tab===t.id?0:-1}
          onClick={()=>update(open&&tab===t.id?{open:false}:{tab:t.id,open:true})}>
          {t.label}{t.id==="output"&&unseen>0&&!(open&&tab==="output")&&<><span className="bottom-panel-badge" aria-hidden="true">{unseen>99?"99+":unseen}</span><span className="visually-hidden">{language==="es"?`, ${unseen} nuevas`:`, ${unseen} new`}</span></>}
          {t.id==="terminal"&&!!terminals.list?.length&&<span className="bottom-panel-count" aria-hidden="true">{terminals.list.length}</span>}
        </button>)}
      </div>
      <button type="button" className="bottom-panel-toggle" aria-expanded={open} aria-label={open?text.collapse:text.expand} title={open?text.collapse:text.expand} onClick={()=>update({open:!open})}>{open?"▾":"▴"}</button>
    </div>
    <div className="bottom-panel-body" style={{height}} hidden={!open}>
      <div role="tabpanel" id="bottom-pane-terminal" aria-labelledby="bottom-tab-terminal" hidden={tab!=="terminal"} className="bottom-pane">
        <Terminals state={terminals} departmentId={departmentId} visible={open&&tab==="terminal"} dark={dark} text={text}/>
      </div>
      <div role="tabpanel" id="bottom-pane-output" aria-labelledby="bottom-tab-output" hidden={tab!=="output"} className="bottom-pane">{output}</div>
    </div>
  </section>;
}
