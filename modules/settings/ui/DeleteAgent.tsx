import React,{useCallback,useEffect,useRef,useState} from "react";
import {createPortal} from "react-dom";
import type {DepartmentAgent,Language} from "../../../web/types";
import {departmentDisplayName} from "../../../web/i18n";
import {agentDeletePreview,deleteAgent,deletedAgents,openDeletedAgentsFolder,restoreDeletedAgent,type AgentDeletePreview,type DeletedAgents} from "../../../web/transport";

// Permanent deletion of agents (phase E): the confirmation dialog and the list of deleted agents (the app's trash).
// The engine decides whether the agent can go (busy) and does the work; this only explains and asks.

const copy={
  es:{
    title:(n:string)=>`¿Eliminar a ${n} para siempre?`,intro:"Esto no se puede deshacer desde el departamento.",loading:"Revisando qué se pierde…",
    lostTitle:"Se pierde",keptTitle:"Se conserva",
    instructions:(has:boolean)=>has?"Sus instrucciones":"Sus instrucciones (no tiene)",
    skills:(n:number)=>n===0?"Sus skills propias (no tiene)":n===1?"Su skill propia con sus recursos (1)":`Sus skills propias con sus recursos (${n})`,
    folder:"Su carpeta de agente (agent.json y ajustes de skills)",
    privateChat:(c:number,m:number)=>c===0?"Su chat privado (no tiene)":`Su chat privado y sus mensajes (${c===1?"1 chat":`${c} chats`}, ${m===1?"1 mensaje":`${m} mensajes`})`,
    flow:(p:number|null)=>p===null?"Su lugar en el flujo (no está activo)":`Su turno ${p} en el flujo del departamento (los demás se renumeran)`,
    keptSkills:"Las skills del departamento y de las carpetas asignadas",keptFiles:"Los archivos que creó en las carpetas del departamento",keptLog:"La actividad de archivos registrada",
    keptMessages:(n:number)=>`${n===1?"Su mensaje":`Sus ${n} mensajes`} en el chat general y los pasos de flujos pasados, marcados como «agente eliminado»`,
    safety:(f:string)=>`Por si te arrepientes, su carpeta y una copia de sus ajustes e instrucciones se mueven a la papelera de la app (${f}). Puedes restaurarlo desde Ajustes › Agentes › Agentes eliminados: vuelve al lobby, sin su chat privado.`,
    busy:{chatting:(n:string)=>`${n} está respondiendo en el chat. Espera a que termine para eliminarlo.`,inFlow:(n:string)=>`${n} participa en un flujo sin terminar de este departamento. Termina o detén el flujo antes de eliminarlo.`,approvals:(n:string)=>`${n} tiene aprobaciones de archivos pendientes. Respóndelas antes de eliminarlo.`},
    confirm:(n:string)=>`Escribe ${n} para confirmar`,confirmHint:"Así evitas borrar al agente equivocado.",
    cancel:"Cancelar",remove:"Eliminar para siempre",removing:"Eliminando…",hiddenNote:"Está oculto: no aparece en la escena.",lobbyNote:"Está en el lobby.",
    errors:{chatting:"Está respondiendo en el chat. Espera a que termine.",inFlow:"Participa en un flujo sin terminar.",approvals:"Tiene aprobaciones de archivos pendientes.",notFound:"Este agente ya no existe.",trashFailed:"No se pudo mover su carpeta a la papelera (¿está abierta en otro programa?). No se eliminó nada.",failed:"No se pudo eliminar. No se eliminó nada.",trashNotFound:"Esa entrada ya no está en la papelera.",alreadyExists:"Ya existe un agente con ese id o su carpeta.",nameTaken:"No hay un nombre libre en el lobby.",other:"No se pudo completar la acción."} as Record<string,string>,
    deletedTitle:"Agentes eliminados",deletedHint:"Se guardan en la papelera de la app y no se purgan solos. Restaurar devuelve el agente al lobby con sus ajustes, instrucciones y skills (sin su chat privado).",
    deletedEmpty:"No hay agentes eliminados.",restore:"Restaurar",restoring:"Restaurando…",restored:(n:string)=>`${n} volvió al lobby.`,openFolder:"Abrir carpeta",location:"Ubicación",total:"Tamaño total",
    deletedOn:"Eliminado el",from:"de",lobby:"lobby",withInstructions:"con instrucciones",skillsCount:(n:number)=>n===1?"1 skill":`${n} skills`,show:(n:number)=>`Ver (${n})`,hide:"Ocultar",
  },
  en:{
    title:(n:string)=>`Delete ${n} for good?`,intro:"This cannot be undone from the department.",loading:"Checking what would be lost…",
    lostTitle:"Lost",keptTitle:"Kept",
    instructions:(has:boolean)=>has?"Its instructions":"Its instructions (none)",
    skills:(n:number)=>n===0?"Its own skills (none)":n===1?"Its own skill with its resources (1)":`Its own skills with their resources (${n})`,
    folder:"Its agent folder (agent.json and skill switches)",
    privateChat:(c:number,m:number)=>c===0?"Its private chat (none)":`Its private chat and messages (${c===1?"1 chat":`${c} chats`}, ${m===1?"1 message":`${m} messages`})`,
    flow:(p:number|null)=>p===null?"Its place in the flow (not active)":`Its turn ${p} in the department flow (the others are renumbered)`,
    keptSkills:"Department skills and skills of assigned folders",keptFiles:"Files it created in the department folders",keptLog:"The recorded file activity",
    keptMessages:(n:number)=>`${n===1?"Its message":`Its ${n} messages`} in the general chat and past flow steps, labelled "deleted agent"`,
    safety:(f:string)=>`In case you change your mind, its folder and a copy of its settings and instructions are moved to the app's trash (${f}). You can restore it from Settings › Agents › Deleted agents: it comes back to the lobby, without its private chat.`,
    busy:{chatting:(n:string)=>`${n} is replying in the chat. Wait until it finishes to delete it.`,inFlow:(n:string)=>`${n} takes part in an unfinished flow of this department. Finish or stop the flow before deleting it.`,approvals:(n:string)=>`${n} has file approvals waiting. Answer them before deleting it.`},
    confirm:(n:string)=>`Type ${n} to confirm`,confirmHint:"This avoids deleting the wrong agent.",
    cancel:"Cancel",remove:"Delete for good",removing:"Deleting…",hiddenNote:"It is hidden: it does not appear in the scene.",lobbyNote:"It is in the lobby.",
    errors:{chatting:"It is replying in the chat. Wait until it finishes.",inFlow:"It takes part in an unfinished flow.",approvals:"It has file approvals waiting.",notFound:"This agent no longer exists.",trashFailed:"Its folder could not be moved to the trash (is it open in another program?). Nothing was deleted.",failed:"It could not be deleted. Nothing was deleted.",trashNotFound:"That entry is no longer in the trash.",alreadyExists:"An agent with that id or its folder already exists.",nameTaken:"There is no free name in the lobby.",other:"The action could not be completed."} as Record<string,string>,
    deletedTitle:"Deleted agents",deletedHint:"They stay in the app's trash and are never purged automatically. Restore brings the agent back to the lobby with its settings, instructions and skills (without its private chat).",
    deletedEmpty:"No deleted agents.",restore:"Restore",restoring:"Restoring…",restored:(n:string)=>`${n} is back in the lobby.`,openFolder:"Open folder",location:"Location",total:"Total size",
    deletedOn:"Deleted on",from:"from",lobby:"lobby",withInstructions:"with instructions",skillsCount:(n:number)=>n===1?"1 skill":`${n} skills`,show:(n:number)=>`Show (${n})`,hide:"Hide",
  },
};

/** "agentDelete.x" (engine) to a readable sentence. */
export function deletionErrorText(error:unknown,language:Language){
  const raw=error instanceof Error?error.message:String(error);
  const code=/agentDelete\.([A-Za-z]+)/.exec(raw)?.[1];
  const errors=copy[language].errors;
  return code&&errors[code]?errors[code]:errors.other;
}
function size(bytes:number,language:Language){
  const f=(n:number)=>n.toLocaleString(language,{maximumFractionDigits:1});
  return bytes<1024?`${bytes} B`:bytes<1048576?`${f(bytes/1024)} KB`:`${f(bytes/1048576)} MB`;
}

/** Modal confirmation. Cancel has the focus; deleting needs the agent's name typed and an agent that is not working. */
export function DeleteAgentDialog({agent,language,onClose,onDeleted}:{agent:Pick<DepartmentAgent,"id"|"name">;language:Language;onClose:()=>void;onDeleted:(id:string)=>void}){
  const c=copy[language];
  const dialog=useRef<HTMLDialogElement>(null);
  const cancel=useRef<HTMLButtonElement>(null);
  const [preview,setPreview]=useState<AgentDeletePreview|null>(null);
  const [error,setError]=useState("");
  const [typed,setTyped]=useState("");
  const [working,setWorking]=useState(false);
  const load=useCallback(async()=>{try{setPreview(await agentDeletePreview(agent.id));setError("")}catch(e){setError(deletionErrorText(e,language))}},[agent.id,language]);
  useEffect(()=>{const d=dialog.current;if(d&&!d.open)d.showModal();cancel.current?.focus();void load()},[load]);
  // While the agent is busy, check again now and then: the button enables itself when it finishes.
  useEffect(()=>{if(!preview?.busy)return;const timer=setInterval(()=>void load(),2000);return()=>clearInterval(timer)},[preview?.busy,load]);
  const name=preview?.name??agent.name;
  const matches=typed.trim().toLowerCase()===name.toLowerCase();
  async function confirm(){
    if(!preview||preview.busy||!matches||working)return;
    setWorking(true);setError("");
    try{await deleteAgent(agent.id);dialog.current?.close();onDeleted(agent.id)}
    catch(e){setError(deletionErrorText(e,language));setWorking(false);void load()}
  }
  const titleId=`delete-agent-title-${agent.id}`,descId=`delete-agent-desc-${agent.id}`,inputId=`delete-agent-name-${agent.id}`;
  return createPortal(<dialog ref={dialog} className="delete-agent-dialog" aria-labelledby={titleId} aria-describedby={descId}
    onCancel={e=>{e.preventDefault();if(!working){dialog.current?.close();onClose()}}}>
    <form method="dialog" className="delete-agent-body" onSubmit={e=>{e.preventDefault();void confirm()}}>
      <h2 id={titleId} className="panel-head"><span aria-hidden="true">⚠ </span>{c.title(name)}</h2>
      <p id={descId}>{c.intro}{preview&&!preview.enabled?` ${c.hiddenNote}`:""}{preview&&preview.departmentId===null?` ${c.lobbyNote}`:""}</p>
      {!preview&&!error&&<p role="status">{c.loading}</p>}
      {preview&&<div className="delete-agent-columns">
        <section className="delete-agent-lost" aria-label={c.lostTitle}><h3>✕ {c.lostTitle}</h3><ul>
          <li>{c.instructions(preview.hasInstructions)}</li><li>{c.skills(preview.ownSkills)}</li><li>{c.folder}</li>
          <li>{c.privateChat(preview.privateChats,preview.privateMessages)}</li><li>{c.flow(preview.flowPosition)}</li>
        </ul></section>
        <section className="delete-agent-kept" aria-label={c.keptTitle}><h3>✓ {c.keptTitle}</h3><ul>
          <li>{c.keptSkills}</li><li>{c.keptFiles}</li><li>{c.keptLog}</li>{preview.sharedMessages>0&&<li>{c.keptMessages(preview.sharedMessages)}</li>}
        </ul></section>
      </div>}
      {preview&&<p className="delete-agent-safety"><small>{c.safety(preview.trashFolder)}</small></p>}
      {preview?.busy&&<p className="delete-agent-busy" role="alert">{c.busy[preview.busy](name)}</p>}
      {preview&&!preview.busy&&<label className="delete-agent-confirm" htmlFor={inputId}>{c.confirm(name)}
        <input id={inputId} value={typed} autoComplete="off" spellCheck={false} maxLength={24} disabled={working} aria-describedby={`${inputId}-hint`} onChange={e=>setTyped(e.target.value)}/>
        <small id={`${inputId}-hint`}>{c.confirmHint}</small></label>}
      {error&&<p className="error" role="alert">{error}</p>}
      <div className="delete-agent-actions">
        <button ref={cancel} type="button" className="alt" autoFocus disabled={working} onClick={()=>{dialog.current?.close();onClose()}}>{c.cancel}</button>
        <button type="submit" className="danger" disabled={!preview||!!preview.busy||!matches||working}>{working?c.removing:c.remove}</button>
      </div>
    </form>
  </dialog>,document.body);
}

/** The app's trash of deleted agents, with restore, its location and size. Collapsed by default. */
export function DeletedAgentsPanel({language,disabled,refreshKey,onRestored}:{language:Language;disabled:boolean;refreshKey:number;onRestored:(agent:DepartmentAgent)=>void}){
  const c=copy[language];
  const [data,setData]=useState<DeletedAgents|null>(null);
  const [open,setOpen]=useState(false);
  const [busy,setBusy]=useState<string|null>(null);
  const [note,setNote]=useState("");
  const [error,setError]=useState("");
  const load=useCallback(async()=>{try{setData(await deletedAgents());setError("")}catch(e){setError(deletionErrorText(e,language))}},[language]);
  useEffect(()=>{void load()},[load,refreshKey]);
  async function restore(trashId:string){
    setBusy(trashId);setNote("");setError("");
    try{const agent=await restoreDeletedAgent(trashId);onRestored(agent);setNote(c.restored(agent.name))}catch(e){setError(deletionErrorText(e,language))}
    setBusy(null);void load();
  }
  const count=data?.items.length??0;
  const when=(ms:number)=>new Date(ms).toLocaleString(language,{dateStyle:"medium",timeStyle:"short"});
  return <section className="deleted-agents" aria-labelledby="deleted-agents-title">
    <div className="deleted-agents-head">
      <h3 id="deleted-agents-title">{c.deletedTitle}</h3>
      <button type="button" className="alt compact" aria-expanded={open} aria-controls="deleted-agents-body" onClick={()=>setOpen(v=>!v)}>{open?c.hide:c.show(count)}</button>
    </div>
    {note&&<small role="status">{note}</small>}
    {error&&<p className="error" role="alert">{error}</p>}
    {open&&<div id="deleted-agents-body">
      <small>{c.deletedHint}</small>
      {data&&(data.items.length===0?<p className="deleted-agents-empty">{c.deletedEmpty}</p>:<ul className="deleted-agents-list">{data.items.map(item=><li key={item.trashId}>
        <span className="deleted-agents-identity"><strong>{item.name}</strong><small>{item.provider==="claude"?"Claude":item.provider==="codex"?"Codex":item.provider} · {c.deletedOn} {when(item.deletedAt)} · {c.from} {item.departmentId&&item.departmentName?departmentDisplayName({id:item.departmentId,name:item.departmentName},language):c.lobby}{item.hasInstructions?` · ${c.withInstructions}`:""}{item.ownSkills>0?` · ${c.skillsCount(item.ownSkills)}`:""} · {size(item.bytes,language)}</small></span>
        <button type="button" className="alt compact" disabled={disabled||busy!==null} aria-label={`${c.restore} ${item.name}`} onClick={()=>void restore(item.trashId)}>{busy===item.trashId?c.restoring:c.restore}</button>
      </li>)}</ul>)}
      {data&&<p className="deleted-agents-meta"><small>{c.location}: <code title={data.folder}>{data.folder}</code> · {c.total}: {size(data.totalBytes,language)}</small>
        <button type="button" className="alt compact" onClick={()=>void openDeletedAgentsFolder().catch(e=>setError(deletionErrorText(e,language)))}>{c.openFolder}</button></p>}
    </div>}
  </section>;
}
