import React,{useState} from "react";
import type {Language} from "../../../web/types";
import {adviceApply,advicePreview,adviceUndo,adviceDismiss} from "./api";
import type {AdviceGroup,AdvicePreview} from "./types";
import type {FlowState} from "./Flow";
import {flowErrorText} from "./Flow";

/** The coordinator's advice about redundant agents (rule R3, a judgment). Advisory: nothing changes until the user confirms a
 * preview, and every change can be undone. The engine finds the groups (advice.rs); this shows them and sends the user's choices. */
const copy={
  es:{
    title:"Aviso del coordinador",judgment:"Juicio",judgmentHint:"Es una opinión basada en principios de diseño, no una medición de tu caso.",
    text:(names:string)=>`${names} comparten proveedor, modelo y esfuerzo, y solo se diferencian en las instrucciones. Podría simplificarse en un solo agente con una Skill por rol; tú decides.`,
    lost:"Al fusionarlos pierdes un turno propio para cada rol y el contexto aislado de cada uno.",
    cost:"Más agentes suelen significar más llamadas y más tokens, pero en tu caso puede variar y no se promete ningún ahorro. Se puede deshacer.",
    source:"Fuente: Anthropic, Agent Skills",
    review:"Ver cambios",dismiss:"No avisar de esto",ignore:"Ignorar",close:"Cerrar",
    locked:"Hay un flujo sin terminar: espera a que termine para aplicar.",
    previewTitle:"Esto es lo que haría (no se borra nada)",name:"Nombre del agente nuevo",
    create:(n:string)=>`Crea el agente «${n}» con el mismo proveedor, modelo, esfuerzo y guardrails.`,
    skills:"Una skill por rol, con las instrucciones de cada agente:",inherited:"Skills que ya tenían y se copian:",
    deactivate:(names:string)=>`Saca del flujo a ${names}: quedan en el departamento, inactivos, con sus chats y carpetas.`,
    before:"Flujo ahora",after:"Flujo después",apply:"Aplicar",cancel:"Cancelar",working:"Aplicando…",
    undoTitle:"Cambio aplicado",undone:(n:string)=>`Se creó «${n}».`,undo:"Deshacer",undoNote:"Restaura el flujo anterior y manda el agente creado a la papelera (se puede restaurar desde Configuración › Agentes eliminados).",
    skipped:(n:string)=>`No se copiaron por nombre repetido: ${n}.`,
  },
  en:{
    title:"Coordinator notice",judgment:"Judgment",judgmentHint:"This is an opinion based on design principles, not a measurement of your case.",
    text:(names:string)=>`${names} share provider, model and effort and differ only in their instructions. It could be simplified into one agent with one Skill per role; you decide.`,
    lost:"Merging them loses a turn of their own for each role and each one's isolated context.",
    cost:"More agents usually mean more calls and more tokens, but your case may vary and no savings are promised. It can be undone.",
    source:"Source: Anthropic, Agent Skills",
    review:"Review changes",dismiss:"Don't warn about this",ignore:"Ignore",close:"Close",
    locked:"A flow is unfinished: wait for it to end before applying.",
    previewTitle:"This is what it would do (nothing is deleted)",name:"Name of the new agent",
    create:(n:string)=>`Creates the agent "${n}" with the same provider, model, effort and guardrails.`,
    skills:"One skill per role, holding each agent's instructions:",inherited:"Skills they already had, copied over:",
    deactivate:(names:string)=>`Takes ${names} out of the flow: they stay in the department, inactive, with their chats and folders.`,
    before:"Flow now",after:"Flow after",apply:"Apply",cancel:"Cancel",working:"Applying…",
    undoTitle:"Change applied",undone:(n:string)=>`"${n}" was created.`,undo:"Undo",undoNote:"Restores the previous flow and sends the created agent to the trash (restorable from Settings › Deleted agents).",
    skipped:(n:string)=>`Not copied because of a repeated name: ${n}.`,
  },
};
const errorText=(e:unknown,language:Language)=>flowErrorText(e instanceof Error?e.message:String(e),language);
const stagesText=(stages:string[][])=>stages.map(s=>s.join(" + ")).join(" → ")||"—";

function Notice({group,state,language,departmentId}:{group:AdviceGroup;state:FlowState;language:Language;departmentId:string}){
  const c=copy[language];
  const [preview,setPreview]=useState<AdvicePreview|null>(null);
  const [name,setName]=useState("");
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState("");
  const [hidden,setHidden]=useState(false);
  const locked=state.unfinished||!!state.coordinator?.advice?.locked;
  if(hidden)return null;
  async function review(){
    setBusy(true);setError("");
    try{const {preview}=await advicePreview(departmentId,group.signature,language);setPreview(preview);setName(preview.name)}catch(e){setError(errorText(e,language))}finally{setBusy(false)}
  }
  async function apply(){
    setBusy(true);setError("");
    try{await adviceApply(departmentId,group.signature,name,language);setPreview(null);await state.refresh()}catch(e){setError(errorText(e,language))}finally{setBusy(false)}
  }
  async function dismiss(){
    setBusy(true);setError("");
    try{await adviceDismiss(departmentId,group.signature);await state.refresh()}catch(e){setError(errorText(e,language))}finally{setBusy(false)}
  }
  return <section className="advice-notice" aria-label={c.title}>
    <p className="advice-head"><strong>{c.title}</strong> <span className="flow-badge advice-badge" title={c.judgmentHint}>{c.judgment}</span></p>
    <p>{c.text(group.members.map(m=>m.name).join(", "))}</p>
    <small className="advice-small">{c.lost}</small>
    <small className="advice-small">{c.cost}</small>
    <small className="advice-small"><a href={group.source} target="_blank" rel="noopener noreferrer">{c.source}</a></small>
    {preview&&<div className="advice-preview" role="group" aria-label={c.previewTitle}>
      <strong>{c.previewTitle}</strong>
      <label>{c.name}<input value={name} maxLength={24} onChange={e=>setName(e.target.value)}/></label>
      <ul>
        <li>{c.create(name||preview.name)}</li>
        <li>{c.skills}<ul>{preview.roleSkills.map(s=><li key={s.name}><code>{s.name}</code> <small>({s.from})</small></li>)}</ul></li>
        {preview.inheritedSkills.length>0&&<li>{c.inherited} {preview.inheritedSkills.map(s=>s.name).join(", ")}</li>}
        <li>{c.deactivate(preview.deactivate.join(", "))}</li>
      </ul>
      <small>{c.before}: {stagesText(preview.stagesBefore)}</small>
      <small>{c.after}: {stagesText(preview.stagesAfter.map(s=>s.map(n=>n===preview.name?(name||preview.name):n)))}</small>
      {locked&&<small role="status">{c.locked}</small>}
      <span className="inline-actions">
        <button type="button" className="compact" disabled={busy||locked||!name.trim()} onClick={()=>void apply()}>{busy?c.working:c.apply}</button>
        <button type="button" className="alt compact" disabled={busy} onClick={()=>{setPreview(null);setError("")}}>{c.cancel}</button>
      </span>
    </div>}
    {!preview&&<span className="inline-actions">
      <button type="button" className="compact" disabled={busy} onClick={()=>void review()}>{c.review}</button>
      <button type="button" className="alt compact" disabled={busy} onClick={()=>setHidden(true)}>{c.ignore}</button>
      <button type="button" className="alt compact" disabled={busy} onClick={()=>void dismiss()}>{c.dismiss}</button>
    </span>}
    {error&&<small role="alert" className="error">{error}</small>}
  </section>;
}

/** Notices for the department (inside the draft plan card). Nothing is shown unless the engine found a group. */
export function AdviceNotices({state,language,departmentId}:{state:FlowState;language:Language;departmentId:string}){
  const groups=state.coordinator?.advice?.groups??[];
  return <>{groups.map(g=><Notice key={g.signature} group={g} state={state} language={language} departmentId={departmentId}/>)}</>;
}

/** The changes the user can still undo (shown in the status dock, whether or not there is a plan on screen). */
export function AdviceUndo({state,language}:{state:FlowState;language:Language}){
  const c=copy[language];
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState("");
  const changes=state.coordinator?.advice?.changes??[];
  if(!changes.length)return null;
  async function undo(id:string){
    setBusy(true);setError("");
    try{await adviceUndo(id);await state.refresh()}catch(e){setError(errorText(e,language))}finally{setBusy(false)}
  }
  return <>{changes.map(ch=><section key={ch.id} className="advice-notice is-applied" aria-label={c.undoTitle}>
    <p className="advice-head"><strong>{c.undoTitle}</strong> <small>{c.undone(ch.agentName)}</small></p>
    <small className="advice-small">{c.undoNote}</small>
    <span className="inline-actions"><button type="button" className="alt compact" disabled={busy||state.unfinished} onClick={()=>void undo(ch.id)}>{c.undo}</button></span>
    {error&&<small role="alert" className="error">{error}</small>}
  </section>)}</>;
}
