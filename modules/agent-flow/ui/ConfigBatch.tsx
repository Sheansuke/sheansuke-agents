import React,{useEffect,useState} from "react";
import type {Language} from "../../../web/types";
import {configApply,configDismiss,configEdit,configUndo} from "./api";
import {originOf} from "./agentOrigin";
import {dependentsOf,toggleChange} from "./batchTicks";
import type {ConfigAgentMeta,ConfigPending} from "./types";
import type {FlowState} from "./Flow";
import {flowErrorText} from "./Flow";

/** The batch of configuration changes the coordinator proposed (engine: modules/orchestration/config_batch.rs). One row per change with a
 * checkbox and the FULL text that would be written; one Apply for the ticked ones; one Undo per applied batch. Nothing runs by itself:
 * Apply, Undo and Dismiss are this card's buttons. */
const copy={
  es:{
    title:"Propuesta de configuración",intro:"El coordinador propone estos cambios. Marca los que quieras y pulsa Aplicar; no se borra nada.",
    keep:"Incluir este cambio",replaces:"Reemplaza:",writes:"Se escribirá:",noText:"No se puede mostrar este tipo de cambio.",
    needs:(n:number)=>n===1?"Desmarcarlo desmarca 1 cambio que depende de él.":`Desmarcarlo desmarca ${n} cambios que dependen de él.`,
    belongs:"Depende de otro cambio.",
    count:(n:number,t:number)=>`${n} de ${t} marcados`,apply:"Aplicar los marcados",working:"Aplicando…",dismiss:"Descartar",
    stale:"El equipo cambió desde que se escribió esta propuesta: no se puede aplicar. Descártala y pídela de nuevo.",
    locked:"Hay un flujo sin terminar: espera a que termine para aplicar.",
    provider:"Proveedor",model:"Modelo",effort:"Pensamiento",byDefault:"Por defecto",copies:(n:string,isNew:boolean)=>isNew?`Copia la configuración de ${n}, otro agente nuevo de esta propuesta.`:`Copia la configuración de ${n}.`,scratch:"Creado desde cero (no hay agente que copiar): elige su proveedor, modelo y nivel de pensamiento.",suggested:"Sugerido por el coordinador:",
    blocked:"No se puede aplicar mientras haya un problema.",
    problem:(p:string)=>({providerUnavailable:"Este proveedor no está disponible en tu equipo.",modelUnavailable:"Este modelo no está entre los que elegiste para el proveedor.",effortNeedsModel:"El nivel de pensamiento necesita un modelo.",effortInvalid:"Ese nivel de pensamiento no existe para este proveedor."} as Record<string,string>)[p]??p,
    appliedTitle:"Lote de configuración aplicado",undo:"Deshacer",undoNote:"Deshace todo el lote. Se rechaza si algo cambió después de aplicarlo, para no pisar tus cambios.",
  },
  en:{
    title:"Configuration proposal",intro:"The coordinator proposes these changes. Tick the ones you want and press Apply; nothing is deleted.",
    keep:"Include this change",replaces:"Replaces:",writes:"Will write:",noText:"This kind of change cannot be shown.",
    needs:(n:number)=>n===1?"Unticking it unticks 1 change that depends on it.":`Unticking it unticks ${n} changes that depend on it.`,
    belongs:"Depends on another change.",
    count:(n:number,t:number)=>`${n} of ${t} ticked`,apply:"Apply ticked changes",working:"Applying…",dismiss:"Dismiss",
    stale:"The team changed since this proposal was written: it cannot be applied. Dismiss it and ask again.",
    locked:"A flow is unfinished: wait for it to end before applying.",
    provider:"Provider",model:"Model",effort:"Thinking level",byDefault:"Default",copies:(n:string,isNew:boolean)=>isNew?`Copies the configuration of ${n}, another new agent of this proposal.`:`Copies the configuration of ${n}.`,scratch:"Created from scratch (there is no agent to copy): choose its provider, model and thinking level.",suggested:"Suggested by the coordinator:",
    blocked:"It cannot be applied while there is a problem.",
    problem:(p:string)=>({providerUnavailable:"This provider is not available on your PC.",modelUnavailable:"This model is not among the ones you selected for the provider.",effortNeedsModel:"The thinking level needs a model.",effortInvalid:"That thinking level does not exist for this provider."} as Record<string,string>)[p]??p,
    appliedTitle:"Configuration batch applied",undo:"Undo",undoNote:"Undoes the whole batch. Refused if anything changed after it was applied, so your changes are not overwritten.",
  },
};
const errorText=(e:unknown,language:Language)=>flowErrorText(e instanceof Error?e.message:String(e),language);

/** Editable provider, model and thinking level of a new agent. The coordinator only suggests; the options are what the user enabled. */
function AgentEditor({meta,disabled,language,onPatch}:{meta:ConfigAgentMeta;disabled:boolean;language:Language;onPatch:(p:Record<string,string|null>)=>void}){
  const c=copy[language];
  const current=meta.available.find(p=>p.id===meta.provider);
  const models=current?.models??null;
  const asked=meta.suggested;
  const origin=originOf(meta);
  return <div className="config-editor">
    <small className="advice-small">{origin.kind==="copy"?c.copies(origin.from,origin.isNew):c.scratch}</small>
    {(asked.provider||asked.model||asked.effort)&&<small className="advice-small">{c.suggested} {[asked.provider,asked.model,asked.effort].filter(Boolean).join(" · ")}</small>}
    <label>{c.provider} <select value={meta.provider} disabled={disabled} onChange={e=>onPatch({provider:e.target.value,model:null,effort:null})}>
      {!current&&<option value={meta.provider}>{meta.provider} ⚠</option>}
      {meta.available.map(p=><option key={p.id} value={p.id}>{p.id}</option>)}
    </select></label>
    <label>{c.model} {models?
      <select value={meta.model??""} disabled={disabled} onChange={e=>onPatch({model:e.target.value||null,effort:null})}>
        <option value="">{c.byDefault}</option>
        {meta.model&&!models.includes(meta.model)&&<option value={meta.model}>{meta.model} ⚠</option>}
        {models.map(m=><option key={m} value={m}>{m}</option>)}
      </select>:
      <input type="text" defaultValue={meta.model??""} disabled={disabled} maxLength={100} aria-label={c.model} onBlur={e=>{const v=e.target.value.trim();if(v!==(meta.model??""))onPatch({model:v||null,effort:null})}}/>}
    </label>
    <label>{c.effort} <select value={meta.effort??""} disabled={disabled||!meta.model} onChange={e=>onPatch({effort:e.target.value||null})}>
      <option value="">{c.byDefault}</option>
      {(current?.efforts??[]).map(x=><option key={x} value={x}>{x}</option>)}
    </select></label>
  </div>;
}

function Pending({pending,state,language,departmentId}:{pending:ConfigPending;state:FlowState;language:Language;departmentId:string}){
  const c=copy[language];
  const all=pending.changes.map(ch=>ch.id);
  const [ticked,setTicked]=useState<Set<string>>(new Set(all));
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState("");
  // A new draft (a different batch) starts with everything ticked.
  useEffect(()=>{setTicked(new Set(pending.changes.map(ch=>ch.id)));setError("")},[pending.id]);
  const locked=state.unfinished||!!state.coordinator?.configBatches?.locked;
  // A ticked change with a problem (an unavailable provider or model) blocks Apply until the user picks another.
  const blocked=pending.changes.some(ch=>ticked.has(ch.id)&&ch.problems.length>0);
  const run=async(f:()=>Promise<unknown>)=>{setBusy(true);setError("");try{await f();await state.refresh()}catch(e){setError(errorText(e,language))}finally{setBusy(false)}};
  return <section className="advice-notice config-batch" aria-label={c.title}>
    <p className="advice-head"><strong>{c.title}</strong></p>
    <small className="advice-small">{c.intro}</small>
    <ul className="config-changes">
      {pending.changes.map(ch=>{
        const downstream=dependentsOf(pending.changes,ch.id).length;
        return <li key={ch.id} className="config-change">
          <label className="config-change-head"><input type="checkbox" checked={ticked.has(ch.id)} disabled={busy} aria-label={`${c.keep}: ${ch.label}`}
            onChange={()=>setTicked(t=>toggleChange(pending.changes,t,ch.id))}/> <strong>{ch.label}</strong>{ch.problems.length>0&&<span role="img" aria-label={c.problem(ch.problems[0])}> ⚠</span>}</label>
          {ch.problems.map(p=><small key={p} role="alert" className="error">{c.problem(p)}</small>)}
          {ch.dependsOn.length>0&&<small className="advice-small">{c.belongs}</small>}
          {downstream>0&&<small className="advice-small">{c.needs(downstream)}</small>}
          <details className="config-details" open={ch.problems.length>0}>
            <summary>{ch.kind}</summary>
            {ch.kind==="agent.create"&&!!ch.meta&&<AgentEditor meta={ch.meta as ConfigAgentMeta} disabled={busy} language={language} onPatch={patch=>void run(()=>configEdit(departmentId,pending.id,ch.id,patch))}/>}
            {ch.text===null?<small className="advice-small">{c.noText}</small>:<>
              {ch.before!==null&&<><small className="advice-small">{c.replaces}</small><pre className="config-text is-before" tabIndex={0}>{ch.before}</pre></>}
              <small className="advice-small">{c.writes}</small><pre className="config-text" tabIndex={0}>{ch.text}</pre></>}
          </details>
        </li>;
      })}
    </ul>
    {pending.stale&&<small role="status">{c.stale}</small>}
    {locked&&<small role="status">{c.locked}</small>}
    {blocked&&<small role="status">{c.blocked}</small>}
    <small className="advice-small">{c.count(ticked.size,pending.changes.length)}</small>
    <span className="inline-actions">
      <button type="button" className="compact" disabled={busy||locked||pending.stale||ticked.size===0||blocked} onClick={()=>void run(()=>configApply(departmentId,pending.id,pending.changes.filter(ch=>ticked.has(ch.id)).map(ch=>ch.id)))}>{busy?c.working:c.apply}</button>
      <button type="button" className="alt compact" disabled={busy} onClick={()=>void run(()=>configDismiss(departmentId,pending.id))}>{c.dismiss}</button>
    </span>
    {error&&<small role="alert" className="error">{error}</small>}
  </section>;
}

/** The pending proposal and the applied batches that can still be undone. Nothing is shown unless the engine has one. */
export function ConfigBatches({state,language,departmentId}:{state:FlowState;language:Language;departmentId:string}){
  const c=copy[language];
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState("");
  const batches=state.coordinator?.configBatches;
  if(!batches)return null;
  async function undo(id:string){setBusy(true);setError("");try{await configUndo(id);await state.refresh()}catch(e){setError(errorText(e,language))}finally{setBusy(false)}}
  return <>
    {batches.pending&&<Pending pending={batches.pending} state={state} language={language} departmentId={departmentId}/>}
    {batches.applied.map(b=><section key={b.id} className="advice-notice is-applied" aria-label={c.appliedTitle}>
      <p className="advice-head"><strong>{c.appliedTitle}</strong> <small>{b.labels.join(" · ")}</small></p>
      <small className="advice-small">{c.undoNote}</small>
      <span className="inline-actions"><button type="button" className="alt compact" disabled={busy||state.unfinished} onClick={()=>void undo(b.id)}>{c.undo}</button></span>
      {error&&<small role="alert" className="error">{error}</small>}
    </section>)}
  </>;
}

/** Whether there is anything for the card to show (the dock must stay on screen for a pending proposal). */
export const hasConfigBatches=(state:FlowState)=>{const b=state.coordinator?.configBatches;return !!b&&(!!b.pending||b.applied.length>0)};
