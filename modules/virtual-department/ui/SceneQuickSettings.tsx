import React,{useEffect,useRef,useState} from "react";
import type {Language,DepartmentAgent,DepartmentInfo} from "../../../web/types";
import {departmentDisplayName,type UIStrings} from "../../../web/i18n";
import {usePopover} from "../../../web/popover";

import {cleanAgentName,validAgentName,sameAgentName,freeAgentName} from "../../agents-chat";
const LOBBY="__lobby__";
const copy={
  en:{configure:"Configure",configureFor:"Configure department",settingsOf:"Department settings:",close:"Close",name:"Name",rename:"Rename",save:"Save",cancel:"Cancel",
    departmentName:"Department name",departmentNameHint:"1–40 characters, unique.",departmentTaken:"A department with that name already exists.",renameFailed:"The department could not be renamed.",
    more:"More options in Settings",
    organize:"Organize",moveTo:"Move to department",move:"Move",moveFailed:"The agent could not be moved.",
    duplicate:"Duplicate",copyName:"Name of the copy",copyIn:"Create the copy in",thisDepartment:"This department",lobby:"Lobby (no department)",
    duplicateHint:"A new, independent agent with the same provider, default model, thinking level and instructions. Chats are not copied; later changes do not sync.",
    duplicated:(name:string,where:string)=>`Created ${name} in ${where}.`,duplicateFailed:"The agent could not be duplicated.",
    locked:"Wait for the current chat or run to finish to change agents."},
  es:{configure:"Configurar",configureFor:"Configurar departamento",settingsOf:"Configuración del departamento:",close:"Cerrar",name:"Nombre",rename:"Renombrar",save:"Guardar",cancel:"Cancelar",
    departmentName:"Nombre del departamento",departmentNameHint:"De 1 a 40 caracteres, sin repetir.",departmentTaken:"Ya existe un departamento con ese nombre.",renameFailed:"No se pudo renombrar el departamento.",
    more:"Más opciones en Configuración",
    organize:"Organizar",moveTo:"Mover a departamento",move:"Mover",moveFailed:"No se pudo mover el agente.",
    duplicate:"Duplicar",copyName:"Nombre de la copia",copyIn:"Crear la copia en",thisDepartment:"Este departamento",lobby:"Lobby (sin departamento)",
    duplicateHint:"Un agente nuevo e independiente con el mismo proveedor, modelo predeterminado, nivel de razonamiento e instrucciones. No copia los chats; los cambios posteriores no se sincronizan.",
    duplicated:(name:string,where:string)=>`Se creó ${name} en ${where}.`,duplicateFailed:"No se pudo duplicar el agente.",
    locked:"Espera a que termine el chat o la ejecución en curso para cambiar agentes."},
};

/** Sign inside the scene (render it as a direct child of .department-scene) that opens, over the whole scene, the active department's own settings: name, folders and skills (the folder list and the skills editor are passed in by the app). */
export function DepartmentQuickSettings({language,department,departments,disabled,onRename,onManage,onOpen,folders,skills,guardrails,activity,mcps,flow}:{language:Language;department:DepartmentInfo|undefined;departments:DepartmentInfo[];disabled:boolean;onRename:(id:string,name:string)=>Promise<boolean>;onManage:()=>void;onOpen?:()=>void;folders:React.ReactNode;skills?:React.ReactNode;guardrails?:React.ReactNode;
  /** File activity log of the department (agents' file tools). */
  activity?:React.ReactNode;
  /** Summary of the app's MCP servers agents can use (phase C.3). */
  mcps?:React.ReactNode;
  /** Which agents take part in the department's ordered flow and in what order (phase D.1). */
  flow?:React.ReactNode}){
  const c=copy[language];
  const panel=usePopover();
  const [renaming,setRenaming]=useState(false);
  const [draft,setDraft]=useState("");
  const [error,setError]=useState("");
  const renameButton=useRef<HTMLButtonElement>(null);
  const refocus=useRef(false);
  // After the rename form closes, focus returns to its button instead of falling to the page.
  useEffect(()=>{if(!renaming&&refocus.current){refocus.current=false;renameButton.current?.focus()}},[renaming]);
  useEffect(()=>{if(!panel.open){setRenaming(false);setError("")}},[panel.open]);
  if(!department)return null;
  const current=department;
  const label=departmentDisplayName(current,language);
  function startRename(){setDraft(label);setError("");setRenaming(true)}
  function stopRename(){setRenaming(false);setError("");refocus.current=true}
  async function submit(e:React.FormEvent){
    e.preventDefault();
    const clean=draft.trim();
    if(!clean||clean.length>40)return;
    if(clean===label||clean===current.name){stopRename();return}
    if(departments.some(item=>item.id!==current.id&&item.name.toLowerCase()===clean.toLowerCase())){setError(c.departmentTaken);return}
    if(await onRename(current.id,clean))stopRename();else setError(c.renameFailed);
  }
  return <>
    <button ref={panel.trigger} type="button" className="scene-config-toggle" aria-haspopup="dialog" aria-expanded={panel.open} aria-label={`${c.configureFor}: ${label}`} onClick={()=>{if(!panel.open)onOpen?.();panel.setOpen(!panel.open)}}>
      <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>
      <span>{c.configure}</span>
    </button>
    {panel.open&&<div ref={panel.panel} tabIndex={-1} className="agent-menu scene-config" role="dialog" aria-labelledby="scene-settings-title" onKeyDown={panel.onPanelKeyDown}>
      <div className="scene-config-header panel-head"><strong id="scene-settings-title">{c.settingsOf} {label}</strong><button type="button" className="scene-config-close" aria-label={c.close} onClick={()=>panel.close()}>×</button></div>
      <section className="scene-settings-name" aria-label={c.name}>
        {renaming?<form className="space-rename" onSubmit={e=>void submit(e)} onKeyDown={e=>{if(e.key==="Escape"){e.preventDefault();e.stopPropagation();stopRename()}}}>
          <label className="visually-hidden" htmlFor="scene-rename-department">{c.departmentName}</label>
          <input id="scene-rename-department" autoFocus value={draft} maxLength={40} disabled={disabled} onChange={e=>{setDraft(e.target.value);setError("")}} aria-invalid={!!error} aria-describedby="scene-rename-hint"/>
          <span className="inline-actions"><button type="submit" className="compact" disabled={disabled||!draft.trim()}>{c.save}</button><button type="button" className="alt compact" onClick={stopRename}>{c.cancel}</button></span>
          <small id="scene-rename-hint" className={error?"error":undefined} role={error?"alert":undefined}>{error||c.departmentNameHint}</small>
        </form>:<div className="scene-settings-name-row"><span><small>{c.name}</small><strong>{label}</strong></span><button ref={renameButton} type="button" className="alt compact" disabled={disabled} onClick={startRename}>{c.rename}</button></div>}
      </section>
      {flow&&<section className="scene-config-flow">{flow}</section>}
      {folders}
      {skills&&<section className="scene-config-skills">{skills}</section>}
      {guardrails&&<section className="scene-config-skills scene-config-guardrails">{guardrails}</section>}
      {mcps}
      {activity&&<section className="scene-config-activity">{activity}</section>}
      <button type="button" className="scene-config-more" onClick={()=>{panel.close(false);onManage()}}>{c.more} →</button>
    </div>}
  </>;
}

/** Part of an agent's scene menu: move it to another department or duplicate it. Shown only with real destinations. */
export function AgentOrganize({language,t,agent,everyone,departments,activeDepartmentId,disabled,locked,onMove,onDuplicate,onMoved}:{language:Language;t:UIStrings;agent:DepartmentAgent;everyone:DepartmentAgent[];departments:DepartmentInfo[];activeDepartmentId:string;disabled:boolean;locked:boolean;
  onMove:(id:string,departmentId:string|null)=>Promise<boolean>;onDuplicate:(id:string,departmentId:string|null,name:string)=>Promise<boolean>;onMoved:()=>void}){
  const c=copy[language];
  const others=departments.filter(item=>item.id!==activeDepartmentId);
  const nameIn=(target:string|null)=>(value:string)=>everyone.some(item=>item.departmentId===target&&sameAgentName(item.name,value));
  const freeName=(target:string|null)=>freeAgentName(agent.name,nameIn(target));
  const [moveTarget,setMoveTarget]=useState(others[0]?.id??"");
  const [moveError,setMoveError]=useState("");
  const [copyTarget,setCopyTarget]=useState<string>(activeDepartmentId);
  const target=copyTarget===LOBBY?null:copyTarget;
  const [copyName,setCopyName]=useState(()=>freeName(activeDepartmentId));
  const [copyError,setCopyError]=useState("");
  const [done,setDone]=useState("");
  useEffect(()=>{if(!others.some(item=>item.id===moveTarget))setMoveTarget(others[0]?.id??"")},[others.map(item=>item.id).join()]);
  const where=(id:string|null)=>id===null?c.lobby:id===activeDepartmentId?c.thisDepartment:departmentDisplayName(departments.find(item=>item.id===id)??{id,name:id},language);
  const moveTaken=moveTarget!==""&&nameIn(moveTarget)(agent.name);
  async function move(e:React.FormEvent){e.preventDefault();if(!moveTarget||moveTaken)return;setMoveError("");if(await onMove(agent.id,moveTarget))onMoved();else setMoveError(c.moveFailed)}
  async function duplicate(e:React.FormEvent){
    e.preventDefault();setDone("");
    const clean=cleanAgentName(copyName);
    if(!validAgentName(clean)||nameIn(target)(clean)){setCopyError(t.agentNameError);return}
    if(await onDuplicate(agent.id,target,clean)){setDone(c.duplicated(clean,target===null?c.lobby:departmentDisplayName(departments.find(item=>item.id===target)??{id:target,name:target},language)));setCopyError("");setCopyName(freeName(target))}
    else setCopyError(c.duplicateFailed);
  }
  // A suggested name follows the chosen destination until the user types their own.
  const [typed,setTyped]=useState(false);
  useEffect(()=>{if(!typed)setCopyName(freeName(target))},[copyTarget,everyone.length]);
  const id=agent.id;
  return <div className="agent-organize" role="group" aria-labelledby={`organize-${id}`}>
    <span className="agent-menu-section" id={`organize-${id}`}>{c.organize}</span>
    {locked&&<small role="note">{c.locked}</small>}
    {others.length>0&&<form className="model-setting" onSubmit={e=>void move(e)}>
      <label htmlFor={`move-${id}`}>{c.moveTo}</label>
      <select id={`move-${id}`} value={moveTarget} disabled={disabled} onChange={e=>{setMoveTarget(e.target.value);setMoveError("")}} aria-describedby={moveTaken||moveError?`move-error-${id}`:undefined}>
        {others.map(item=><option key={item.id} value={item.id}>{departmentDisplayName(item,language)}</option>)}
      </select>
      {(moveTaken||moveError)&&<small className="error" id={`move-error-${id}`} role="alert">{moveError||t.agentNameError}</small>}
      <button type="submit" disabled={disabled||!moveTarget||moveTaken}>{c.move}</button>
    </form>}
    <form className="model-setting" onSubmit={e=>void duplicate(e)}>
      <strong className="model-setting-title">{c.duplicate}</strong>
      <label htmlFor={`copy-name-${id}`}>{c.copyName}</label>
      <input id={`copy-name-${id}`} value={copyName} maxLength={24} disabled={disabled} spellCheck={false} onChange={e=>{setCopyName(e.target.value);setTyped(true);setCopyError("");setDone("")}} aria-invalid={!!copyError} aria-describedby={`copy-hint-${id}`}/>
      <label htmlFor={`copy-in-${id}`}>{c.copyIn}</label>
      <select id={`copy-in-${id}`} value={copyTarget} disabled={disabled} onChange={e=>{setCopyTarget(e.target.value);setCopyError("");setDone("")}}>
        <option value={activeDepartmentId}>{c.thisDepartment}</option>
        {others.map(item=><option key={item.id} value={item.id}>{departmentDisplayName(item,language)}</option>)}
        <option value={LOBBY}>{c.lobby}</option>
      </select>
      <small id={`copy-hint-${id}`} className={copyError?"error":undefined} role={copyError?"alert":undefined}>{copyError||c.duplicateHint}</small>
      {done&&<small className="agent-menu-success" role="status">✓ {done}</small>}
      <button type="submit" disabled={disabled||!copyName.trim()}>{c.duplicate}</button>
    </form>
  </div>;
}
