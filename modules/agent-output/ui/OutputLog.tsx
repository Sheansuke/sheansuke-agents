import {useEffect,useLayoutEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {outputSince,type OutputEntry} from "./api";
import {describe,outputText} from "./text";

const KEEP=2000,POLL_MS=1500;
const SCOPE_KEY="bottom-panel-output-scope";

/** Follows the engine's activity log while the app is open (also while the Output tab is hidden, to count new entries). */
export function useAgentOutput(){
  const [entries,setEntries]=useState<OutputEntry[]>([]);
  const [dropped,setDropped]=useState(false);
  const [failed,setFailed]=useState(false);
  useEffect(()=>{
    let alive=true,after=0,timer=0;
    async function poll(){
      try{
        let page=await outputSince(after);
        const fresh=[...page.entries];
        // A client far behind takes the waiting pages at once.
        for(let i=0;page.more&&i<4;i++){after=page.last;page=await outputSince(after);fresh.push(...page.entries)}
        if(!alive)return;
        // The engine restarted (its sequence went back): start over.
        if(page.last<after){after=0;setEntries([]);timer=window.setTimeout(poll,0);return}
        after=page.last;
        if(page.truncated)setDropped(true);
        if(fresh.length)setEntries(current=>{const all=current.concat(fresh);return all.length>KEEP?all.slice(all.length-KEEP):all});
        setFailed(false);
      }catch{if(alive)setFailed(true)}
      if(alive)timer=window.setTimeout(poll,document.visibilityState==="visible"?POLL_MS:POLL_MS*4);
    }
    void poll();
    return ()=>{alive=false;clearTimeout(timer)};
  },[]);
  return {entries,dropped,failed};
}

const ICON:Record<OutputEntry["level"],string>={info:"•",success:"✓",warning:"!",error:"✕"};

/** The entries the Output tab's scope selects (this department or all; also those hidden with "Clear") as
 * "[Level] Source · Department · text" lines for the .log, and the scope's name for its header and file name. */
export function outputLogLines(state:ReturnType<typeof useAgentOutput>,language:Language,departmentName:(id:string)=>string,departmentId:string|null){
  const t=outputText(language);
  let all=true;try{all=localStorage.getItem(SCOPE_KEY)==="all"}catch{/* storage unavailable */}
  if(!departmentId)all=true;
  const scope=all?(language==="es"?"todos los departamentos":"all departments"):(departmentName(departmentId!)||departmentId!);
  const lines=state.entries.filter(e=>all||!e.departmentId||e.departmentId===departmentId).map(e=>({time:e.time,text:`[${t.levels[e.level]??e.level}] `+[t.sources[e.source]??e.source,e.departmentId?(departmentName(e.departmentId)||e.departmentId):"",describe(e,language)].filter(Boolean).join(" · ")}));
  return {lines,dropped:state.dropped,scope,fileScope:all?"all":scope};
}
const time=(ms:number)=>new Date(ms).toLocaleTimeString([], {hour:"2-digit",minute:"2-digit",second:"2-digit"});

export function OutputLog({state,language,departmentId,departmentName}:{state:ReturnType<typeof useAgentOutput>;language:Language;departmentId:string|null;departmentName:(id:string)=>string}){
  const t=outputText(language);
  const [scope,setScope]=useState<"department"|"all">(()=>{try{return localStorage.getItem(SCOPE_KEY)==="all"?"all":"department"}catch{return "department"}});
  const [clearedAt,setClearedAt]=useState(0);
  const [follow,setFollow]=useState(true);
  const box=useRef<HTMLDivElement>(null);
  useEffect(()=>{try{localStorage.setItem(SCOPE_KEY,scope)}catch{/* storage unavailable */}},[scope]);
  const shown=state.entries.filter(e=>e.seq>clearedAt&&(scope==="all"||!departmentId||!e.departmentId||e.departmentId===departmentId));
  useLayoutEffect(()=>{if(follow&&box.current)box.current.scrollTop=box.current.scrollHeight},[shown.length,follow]);
  return <div className="output-log">
    <div className="output-toolbar">
      <label>{t.scope} <select value={scope} onChange={e=>setScope(e.target.value as "department"|"all")}><option value="department">{t.thisDepartment}</option><option value="all">{t.allDepartments}</option></select></label>
      <label className="output-follow"><input type="checkbox" checked={follow} onChange={e=>setFollow(e.target.checked)}/> {t.follow}</label>
      <button type="button" className="compact alt" disabled={!shown.length} onClick={()=>setClearedAt(state.entries.at(-1)?.seq??0)}>{t.clear}</button>
    </div>
    {state.failed&&<p role="alert" className="output-note">{t.unavailable}</p>}
    {state.dropped&&<p className="output-note">{t.dropped}</p>}
    <div ref={box} className="output-entries" role="log" aria-live="polite" aria-relevant="additions" tabIndex={0} aria-label={t.title}
      onScroll={e=>{const el=e.currentTarget;const atEnd=el.scrollHeight-el.scrollTop-el.clientHeight<8;if(atEnd!==follow)setFollow(atEnd)}}>
      {!shown.length&&<p className="output-empty">{t.empty}</p>}
      {shown.map(e=><div key={e.seq} className={`output-entry level-${e.level}`}>
        <time dateTime={new Date(e.time).toISOString()}>{time(e.time)}</time>
        <span className="output-level" role="img" aria-label={t.levels[e.level]} title={t.levels[e.level]}>{ICON[e.level]}</span>
        <span className="output-source">{t.sources[e.source]??e.source}</span>
        {scope==="all"&&e.departmentId&&<span className="output-department">{departmentName(e.departmentId)||e.departmentId}</span>}
        <span className="output-text">{describe(e,language)}</span>
      </div>)}
    </div>
  </div>;
}
