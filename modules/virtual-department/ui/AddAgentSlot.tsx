import React,{useEffect,useLayoutEffect,useRef,useState} from "react";
import "./AddAgentSlot.css";
import {PROVIDERS,type DepartmentAgent,type Language,type Provider,type Runtime} from "../../../web/types";
import {OllamaChoice,newAgentDraft,canCreateLocal,rememberOllamaModel} from "../../ollama";
import {existingAgents,type Existing} from "./existing";
import {createPortal} from "react-dom";
import {usePopover} from "../../../web/popover";

/** Shortcut to create an agent in the department the scene shows: one dashed, translucent frame at the end of the row of
 * desks (the same retro look as the coordinator's empty space; it reuses its classes). The form is the one of Settings, not a
 * second way of creating agents: `onAdd` is the same action. */
const providerNames:Record<Provider,string>={codex:"Codex",claude:"Claude",antigravity:"Antigravity"};
const copy={
  es:{add:"Agregar agente",hint:"Un escritorio más en este departamento",title:"Agregar un agente a este departamento",menu:"Agregar un agente",name:"Nombre",provider:"Proveedor",create:"Crear agente",cancel:"Cancelar",
    nameHelp:"1 a 24 letras, números, espacios, _ o -.",nameTaken:"Ese nombre ya se usa en este departamento",tabNew:"Nuevo",tabExisting:"Existente",fromLobby:"En el lobby",fromOthers:"En otros departamentos",moveHere:"Mover aquí",duplicateHere:"Duplicar aquí",joinHere:"Agregar aquí",nobody:"No hay agentes existentes para traer.",search:"Buscar agentes",noResults:"No hay agentes que coincidan.",taken:"Ya hay un agente con ese nombre aquí",inDepartment:(n:string)=>`En ${n}`,moveLabel:(n:string)=>`Mover a ${n} a este departamento`,duplicateLabel:(n:string)=>`Duplicar a ${n} en este departamento`,joinLabel:(n:string)=>`Agregar a ${n} a este departamento`,busy:"Hay un flujo sin terminar: espera a que termine para agregar agentes."},
  en:{add:"Add agent",hint:"One more desk in this department",title:"Add an agent to this department",menu:"Add an agent",name:"Name",provider:"Provider",create:"Create agent",cancel:"Cancel",
    nameHelp:"1 to 24 letters, numbers, spaces, _ or -.",nameTaken:"That name is already used in this department",tabNew:"New",tabExisting:"Existing",fromLobby:"In the lobby",fromOthers:"In other departments",moveHere:"Move here",duplicateHere:"Duplicate here",joinHere:"Add here",nobody:"There are no existing agents to bring.",search:"Search agents",noResults:"No matching agents.",taken:"An agent with that name is already here",inDepartment:(n:string)=>`In ${n}`,moveLabel:(n:string)=>`Move ${n} to this department`,duplicateLabel:(n:string)=>`Duplicate ${n} into this department`,joinLabel:(n:string)=>`Add ${n} to this department`,busy:"A flow is unfinished: wait for it to end before adding agents."},
};

export function AddAgentSlot({ollamaEnabled,ollamaPlatform,language,disabled,locked,validName,nameTaken,onAdd,agents,departmentId,departmentName,onMove,onDuplicate}:{ollamaEnabled?:boolean;ollamaPlatform?:Provider;language:Language;disabled?:boolean;locked?:boolean;validName:(name:string)=>boolean;nameTaken:(name:string)=>boolean;onAdd:(name:string,provider:Provider,runtime?:Runtime,model?:string)=>Promise<boolean>;
  /** Every agent of the app, to offer the ones that already exist (lobby and other departments). */agents:DepartmentAgent[];departmentId:string;departmentName:(id:string)=>string;onMove:(id:string)=>Promise<boolean>;onDuplicate:(id:string)=>Promise<boolean>}){
  const c=copy[language];
  const menu=usePopover({preventScroll:true});
  const [name,setName]=useState("");
  const [provider,setProvider]=useState<Provider>("codex");
  /** "Ollama" is a choice next to the providers: the platform picked below then runs a local model. */
  const [local,setLocal]=useState(false);
  const [platform,setPlatform]=useState<Provider>(ollamaPlatform??"claude");
  const [model,setModel]=useState("");
  const [tab,setTab]=useState<"new"|"existing">("new");
  const [search,setSearch]=useState("");
  const [invalid,setInvalid]=useState(false);
  const [working,setWorking]=useState(false);
  const input=useRef<HTMLInputElement>(null);
  const [place,setPlace]=useState<React.CSSProperties>({});
  const blocked=!!disabled||!!locked||working;
  // The scene clips overflow, so keep the picker fixed above the frame and within the viewport.
  useLayoutEffect(()=>{
    if(!menu.open)return;
    function position(){
      const box=menu.trigger.current?.getBoundingClientRect();if(!box)return;
      const left=Math.max(8,Math.min(box.left,window.innerWidth-338));
      const bottom=Math.max(8,window.innerHeight-box.top+4);
      const maxHeight=Math.max(0,Math.min(440,window.innerHeight-bottom-8));
      setPlace(maxHeight<(local?320:200)
        ?{position:"fixed",left,top:8,bottom:"auto",maxHeight:Math.max(0,Math.min(440,window.innerHeight-16))}
        :{position:"fixed",left,top:"auto",bottom,maxHeight});
    }
    position();window.addEventListener("resize",position);window.addEventListener("scroll",position,true);
    return()=>{window.removeEventListener("resize",position);window.removeEventListener("scroll",position,true)};
  },[menu.open,local]);
  useEffect(()=>{if(!menu.open){setInvalid(false);setTab("new");setSearch("")}},[menu.open]);
  const existing=existingAgents(agents,departmentId);
  const totalExisting=existing.lobby.length+existing.elsewhere.length;
  const matches=(x:Existing<DepartmentAgent>)=>[x.agent.name,providerNames[x.agent.provider],x.agent.departmentId?departmentName(x.agent.departmentId):""].some(value=>value.toLocaleLowerCase().includes(search.trim().toLocaleLowerCase()));
  const lobby=existing.lobby.filter(matches),elsewhere=existing.elsewhere.filter(matches);
  useEffect(()=>{if(locked&&menu.open)menu.close(false)},[locked]);
  async function submit(e:React.FormEvent){
    e.preventDefault();if(blocked)return;
    const clean=name.trim();
    if(!validName(clean)||nameTaken(clean)){setInvalid(true);input.current?.focus();return}
    setWorking(true);
    try{const draft=newAgentDraft({local,ollamaEnabled,provider,platform,model});if(await onAdd(clean,draft.provider as Provider,draft.runtime,draft.model)){if(draft.model)rememberOllamaModel(draft.model);setName("");setInvalid(false);menu.close(false)}}finally{setWorking(false)}
  }
  async function bring(action:()=>Promise<boolean>){
    if(blocked)return;setWorking(true);
    try{if(await action())menu.close(false)}finally{setWorking(false)}
  }
  const row=(x:Existing<DepartmentAgent>,inLobby:boolean)=>{
    const a=x.agent,off=blocked||x.nameTaken;
    return <div key={a.id} className="add-agent-existing-row">
      <span className="menu-text">{a.name}</span>
      <small>{[providerNames[a.provider],a.departmentId?c.inDepartment(departmentName(a.departmentId)):""].filter(Boolean).join(" · ")}</small>
      {x.nameTaken&&<small className="error">{c.taken}</small>}
      <span className="inline-actions">
        {inLobby
          ?<button type="button" className="compact" disabled={off} aria-label={c.joinLabel(a.name)} onClick={()=>void bring(()=>onMove(a.id))}>{c.joinHere}</button>
          :<><button type="button" className="compact" disabled={off} aria-label={c.moveLabel(a.name)} onClick={()=>void bring(()=>onMove(a.id))}>{c.moveHere}</button>
            <button type="button" className="alt compact" disabled={off} aria-label={c.duplicateLabel(a.name)} onClick={()=>void bring(()=>onDuplicate(a.id))}>{c.duplicateHere}</button></>}
      </span>
    </div>;
  };
  return <div data-tour="add-agent-slot" className="coordinator-slot add-agent-slot">
    <button ref={menu.trigger} type="button" className="coordinator-slot-button" aria-haspopup="dialog" aria-expanded={menu.open} disabled={locked} title={locked?c.busy:c.title} onClick={()=>menu.setOpen(!menu.open)}>
      <span className="coordinator-slot-plus" aria-hidden="true">+</span>
      <strong>{c.add}</strong>
      <small>{locked?c.busy:c.hint}</small>
    </button>
    {menu.open&&createPortal(<div ref={menu.panel} className="popover-menu coordinator-slot-menu add-agent-menu" role="dialog" style={{...place,zIndex:1000}} aria-label={c.menu} onKeyDown={menu.onPanelKeyDown}>
      <div className="add-agent-tabs" role="group" aria-label={c.menu}>
        <button type="button" className={tab==="new"?"compact":"alt compact"} aria-pressed={tab==="new"} onClick={()=>setTab("new")}>{c.tabNew}</button>
        <button type="button" className={tab==="existing"?"compact":"alt compact"} aria-pressed={tab==="existing"} onClick={()=>setTab("existing")}>{c.tabExisting}</button>
      </div>
      {tab==="existing"&&<div className="coordinator-slot-group add-agent-existing">
        {totalExisting>=5&&<input type="search" className="add-agent-search" aria-label={c.search} placeholder={c.search} value={search} onChange={e=>setSearch(e.target.value)}/>}
        <div className="add-agent-existing-list">
          {lobby.length>0&&<section className="add-agent-existing-group"><strong>{c.fromLobby}</strong>{lobby.map(x=>row(x,true))}</section>}
          {elsewhere.length>0&&<section className="add-agent-existing-group"><strong>{c.fromOthers}</strong>{elsewhere.map(x=>row(x,false))}</section>}
          {totalExisting===0?<small>{c.nobody}</small>:lobby.length+elsewhere.length===0&&<small role="status">{c.noResults}</small>}
        </div>
        <span className="inline-actions"><button type="button" className="alt compact" onClick={()=>menu.close()}>{c.cancel}</button></span>
      </div>}
      {tab==="new"&&<form className="department-switcher-create coordinator-slot-form" onSubmit={e=>void submit(e)}>
        <label htmlFor="add-agent-name">{c.name}</label>
        <input id="add-agent-name" ref={input} data-autofocus value={name} maxLength={24} aria-invalid={invalid} aria-describedby="add-agent-help" onChange={e=>{setName(e.target.value);setInvalid(false)}}/>
        <small id="add-agent-help" className={invalid?"error":undefined}>{invalid?(nameTaken(name.trim())?c.nameTaken:c.nameHelp):c.nameHelp}</small>
        <label className="add-agent-provider">{c.provider}<select value={local?"ollama":provider} onChange={e=>{if(e.target.value==="ollama")setLocal(true);else{setLocal(false);setProvider(e.target.value as Provider)}}}>{PROVIDERS.map(id=><option key={id} value={id}>{providerNames[id]}</option>)}{ollamaEnabled&&<option value="ollama">Ollama (local)</option>}</select></label>
        {local&&ollamaEnabled&&<OllamaChoice language={language} platform={platform} onPlatform={setPlatform} model={model} onModel={setModel}/>}
        <span className="inline-actions"><button type="submit" className="compact" disabled={blocked||!name.trim()||!canCreateLocal({local,ollamaEnabled,model})}>{c.create}</button><button type="button" className="alt compact" onClick={()=>menu.close()}>{c.cancel}</button></span>
      </form>}
    </div>,document.body)}
  </div>;
}
