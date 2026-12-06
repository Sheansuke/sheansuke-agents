import {useCallback,useEffect,useRef,useState} from "react";
import * as api from "./api";
import {errorText,type TerminalText} from "./text";
import {TerminalView} from "./TerminalView";

const SELECTED_KEY="bottom-panel-terminal",SHELL_KEY="bottom-panel-shell";
function stored(key:string):string{try{return localStorage.getItem(key)??""}catch{return ""}}
function store(key:string,value:string){try{localStorage.setItem(key,value)}catch{/* storage unavailable */}}

/** The engine owns the terminals; this keeps a copy of their list for the sidebar and refreshes it after each change. */
export function useTerminals(){
  const [shells,setShells]=useState<api.Shell[]|null>(null);
  const [list,setList]=useState<api.TerminalInfo[]|null>(null);
  const [error,setError]=useState<unknown>(null);
  // The selected terminal lives here so the bottom panel can export it ("Copy log" / "Download .log").
  const [selected,setSelected]=useState(()=>stored(SELECTED_KEY));
  const refresh=useCallback(async()=>{try{setList(await api.terminals())}catch(e){setError(e)}},[]);
  useEffect(()=>{
    let alive=true;
    api.shells().then(found=>{if(alive)setShells(found)}).catch(e=>{if(alive){setShells([]);setError(e)}});
    void refresh();
    // Shells can end by themselves (exit typed); the views report it, and this catches anything they missed.
    const timer=setInterval(()=>{if(document.visibilityState==="visible")void refresh()},10000);
    return ()=>{alive=false;clearInterval(timer)};
  },[refresh]);
  return {shells,list,error,setError,setList,refresh,selected,setSelected};
}

export function Terminals({state,departmentId,visible,dark,text}:{state:ReturnType<typeof useTerminals>;departmentId:string|null;visible:boolean;dark:boolean;text:TerminalText}){
  const {shells,list,error,setError,setList,refresh,selected,setSelected}=state;
  const [shell,setShell]=useState(()=>stored(SHELL_KEY));
  const [busy,setBusy]=useState(false);
  const [renaming,setRenaming]=useState<string|null>(null);
  const [draft,setDraft]=useState("");
  const listRef=useRef<HTMLUListElement>(null);
  const chosenShell=shells?.some(s=>s.id===shell)?shell:shells?.[0]?.id??"";
  const current=list?.find(t=>t.id===selected)??list?.[0]??null;
  useEffect(()=>{if(current&&current.id!==selected)setSelected(current.id)},[current?.id]);
  useEffect(()=>{if(selected)store(SELECTED_KEY,selected)},[selected]);

  async function open(){
    if(!chosenShell||busy)return;
    setBusy(true);setError(null);store(SHELL_KEY,chosenShell);
    try{const created=await api.createTerminal(chosenShell,departmentId,100,24);setList(items=>[...(items??[]),created]);setSelected(created.id)}
    catch(e){setError(e)}finally{setBusy(false)}
  }
  async function close(terminal:api.TerminalInfo){
    setError(null);
    try{
      await api.closeTerminal(terminal.id);
      const rest=(list??[]).filter(t=>t.id!==terminal.id);
      setList(rest);
      if(selected===terminal.id){const index=(list??[]).findIndex(t=>t.id===terminal.id);setSelected(rest[Math.min(index,rest.length-1)]?.id??"")}
      setTimeout(()=>listRef.current?.querySelector<HTMLButtonElement>(".terminal-item[aria-current=true] .terminal-pick, .terminal-new button")?.focus(),0);
    }catch(e){setError(e)}
  }
  function startRename(terminal:api.TerminalInfo){setRenaming(terminal.id);setDraft(terminal.name)}
  async function saveRename(id:string){
    const name=draft.trim();
    const before=list?.find(t=>t.id===id);
    setRenaming(null);
    if(!before||!name||name===before.name)return;
    try{const renamed=await api.renameTerminal(id,name);setList(items=>(items??[]).map(t=>t.id===id?renamed:t));setError(null)}
    catch(e){setError(e)}
    setTimeout(()=>listRef.current?.querySelector<HTMLButtonElement>(`[data-terminal="${id}"] .terminal-pick`)?.focus(),0);
  }

  const picker=<div className="terminal-new">
    <label className="visually-hidden" htmlFor="terminal-shell">{text.shell}</label>
    <select id="terminal-shell" value={chosenShell} disabled={!shells?.length||busy} onChange={e=>{setShell(e.target.value);store(SHELL_KEY,e.target.value)}}>
      {(shells??[]).map(s=><option key={s.id} value={s.id}>{s.name}</option>)}
    </select>
    <button type="button" className="compact" disabled={!chosenShell||busy} onClick={()=>void open()} aria-label={text.newTerminal} title={text.newTerminal}>+</button>
  </div>;

  return <div className="terminals">
    <div className="terminal-stage">
      {list===null&&<p className="terminal-empty">{text.loading}</p>}
      {list?.length===0&&<div className="terminal-empty">
        <p>{shells?.length===0?text.noShells:text.empty}</p>
        {!!shells?.length&&<button type="button" disabled={busy} onClick={()=>void open()}>{text.open} {shells.find(s=>s.id===chosenShell)?.name}</button>}
      </div>}
      {list?.map(t=><TerminalView key={t.id} terminal={t} visible={visible&&current?.id===t.id} dark={dark} text={text} label={`${text.terminalTab}: ${t.name}`} onEnded={()=>void refresh()}/>)}
    </div>
    <aside className="terminal-sidebar" aria-label={text.terminals}>
      {picker}
      {error!==null&&<p role="alert" className="terminal-error">{errorText(error,text)}</p>}
      <ul ref={listRef} className="terminal-list">
        {list?.map(t=><li key={t.id} data-terminal={t.id} className="terminal-item" aria-current={current?.id===t.id}>
          {renaming===t.id
            ?<input className="terminal-rename" autoFocus value={draft} maxLength={40} aria-label={text.rename} onChange={e=>setDraft(e.target.value)} onBlur={()=>void saveRename(t.id)} onKeyDown={e=>{if(e.key==="Enter"){e.preventDefault();void saveRename(t.id)}else if(e.key==="Escape"){e.preventDefault();setRenaming(null);setTimeout(()=>listRef.current?.querySelector<HTMLButtonElement>(`[data-terminal="${t.id}"] .terminal-pick`)?.focus(),0)}}}/>
            :<button type="button" className="terminal-pick" aria-pressed={current?.id===t.id} onClick={()=>setSelected(t.id)} onDoubleClick={()=>startRename(t)} onKeyDown={e=>{if(e.key==="F2"){e.preventDefault();startRename(t)}}}>
              <span className="terminal-name" title={`${t.cwd}\n${text.renameHint}`}>{t.name}</span>
              <small>{t.shellName}{!t.running&&<> · <span className="terminal-ended">{text.ended(t.exitCode)}</span></>}</small>
            </button>}
          {renaming!==t.id&&<button type="button" className="terminal-icon" aria-label={`${text.rename}: ${t.name}`} title={text.rename} onClick={()=>startRename(t)}>✎</button>}
          <button type="button" className="terminal-icon" aria-label={text.closeNamed(t.name)} title={text.close} onClick={()=>void close(t)}>×</button>
        </li>)}
      </ul>
    </aside>
  </div>;
}
