import React,{useCallback,useEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import * as transport from "../../../web/transport";
import {findReferences} from "../../agents-chat";
import type {Flow,FlowOrderEntry,FlowStep,FlowStepStatus} from "./types";
import {flowCommand,flowState,openReference,setFlowOrder,startFlow} from "./api";
import {activate,activateAllInSceneOrder,deactivate,moveTo} from "./turns";
import {backgroundPollAllowed} from "../../notifications/ui/notify";

/** Ordered flow of a department (phase D.1): the engine runs it; this UI shows its progress and sends the user's
 * choices. The scene's turn badges, greyed agents and bubbles (phase D.2) live in Scene.tsx. */
const PROVIDERS:Record<string,string>={codex:"Codex",claude:"Claude",antigravity:"Antigravity",grok:"Grok",cursor:"Cursor"};
const copy={
  es:{
    flow:"Flujo",title:(done:number,total:number)=>`Flujo del departamento · ${done}/${total}`,
    flowStatus:{running:"En curso",failed:"Detenido por un fallo",interrupted:"Interrumpido",done:"Terminado",stopped:"Detenido"},
    stepStatus:{pending:"Pendiente",running:"Trabajando…",waitingApproval:"Espera tu aprobación",done:"Hecho",failed:"Falló",skipped:"Saltado",stopped:"Detenido"} satisfies Record<FlowStepStatus,string>,
    stop:"Detener flujo",stopAll:"Detener todo",retry:"Reintentar paso",skip:"Pasar al siguiente",details:"Ver detalles",hideDetails:"Ocultar detalles",close:"Cerrar",
    failedAt:(n:number,agent:string)=>`Falló el paso ${n} (${agent}).`,interruptedAt:(n:number,agent:string)=>`El motor se cerró durante el paso ${n} (${agent}).`,
    request:"Petición",attempts:(n:number)=>n===1?"1 intento":`${n} intentos`,model:"Modelo",defaultModel:"predeterminado del cliente",indications:"Tus indicaciones",
    skipHint:"«Pasar al siguiente» da al siguiente agente el último resultado disponible.",
    simulated:"simulado",live:"real",
    order:"Orden del flujo",orderHint:"Los mensajes sin @mención en el chat general van a los agentes activos, en este orden: cada uno pasa su resultado al siguiente y el último entrega. Con @nombre hablas solo con ese agente.",
    active:"Activos",inactive:"Inactivos",activate:"Activar",remove:"Quitar",up:"Subir",down:"Bajar",none:"Ningún agente activo: activa al menos uno para usar el flujo.",
    noAgents:"Este departamento no tiene agentes.",locked:"Hay un flujo sin terminar: el orden no se puede cambiar hasta que termine o lo detengas.",saving:"Guardando…",
    hintFlow:(names:string)=>`Flujo: ${names}`,hintSolo:(name:string)=>`Responderá ${name} (único agente activo)`,hintNone:"Sin agentes activos: actívalos en Configurar › Orden del flujo, o menciona a uno con @.",
    hintBusy:"Hay un flujo en curso: usa @nombre para dar indicaciones a un agente.",hintPaused:"El flujo está detenido por un fallo: reintenta, pasa al siguiente o detenlo antes de enviar otro.",
    bubbleFailed:"Mi paso falló.",openRef:"Abrir",refsTitle:"Archivos y carpetas mencionados",openFailed:"No se pudo abrir.",
  },
  en:{
    flow:"Flow",title:(done:number,total:number)=>`Department flow · ${done}/${total}`,
    flowStatus:{running:"Running",failed:"Stopped by a failure",interrupted:"Interrupted",done:"Finished",stopped:"Stopped"},
    stepStatus:{pending:"Pending",running:"Working…",waitingApproval:"Waiting for your approval",done:"Done",failed:"Failed",skipped:"Skipped",stopped:"Stopped"} satisfies Record<FlowStepStatus,string>,
    stop:"Stop flow",stopAll:"Stop all",retry:"Retry step",skip:"Pass to the next",details:"View details",hideDetails:"Hide details",close:"Close",
    failedAt:(n:number,agent:string)=>`Step ${n} (${agent}) failed.`,interruptedAt:(n:number,agent:string)=>`The engine closed during step ${n} (${agent}).`,
    request:"Request",attempts:(n:number)=>n===1?"1 attempt":`${n} attempts`,model:"Model",defaultModel:"client default",indications:"Your indications",
    skipHint:"“Pass to the next” gives the next agent the latest available result.",
    simulated:"simulated",live:"live",
    order:"Flow order",orderHint:"Messages without an @mention in the general chat go to the active agents, in this order: each one hands its result to the next and the last one delivers. With @name you talk to that agent only.",
    active:"Active",inactive:"Inactive",activate:"Activate",remove:"Remove",up:"Move up",down:"Move down",none:"No active agent: activate at least one to use the flow.",
    noAgents:"This department has no agents.",locked:"A flow is unfinished: the order cannot change until it ends or you stop it.",saving:"Saving…",
    hintFlow:(names:string)=>`Flow: ${names}`,hintSolo:(name:string)=>`${name} will answer (only active agent)`,hintNone:"No active agents: activate them in Configure › Flow order, or mention one with @.",
    hintBusy:"A flow is running: use @name to give an agent indications.",hintPaused:"The flow stopped on a failure: retry, pass on or stop it before sending another.",
    bubbleFailed:"My step failed.",openRef:"Open",refsTitle:"Files and folders mentioned",openFailed:"It could not be opened.",
  },
};

/** Engine error codes in the user's language. */
export function flowErrorText(error:string,language:Language):string{
  const es=language==="es";
  const code=error.split(":")[0].trim();
  const known:Record<string,[string,string]>={
    "flow.noAgents":["No hay agentes activos en este departamento. Actívalos en Configurar › Orden del flujo, o menciona a uno con @nombre.","There are no active agents in this department. Activate them in Configure › Flow order, or mention one with @name."],
    "flow.busy":["Ya hay un flujo sin terminar en este departamento. Usa @nombre para dar indicaciones, o espera a que termine.","This department already has an unfinished flow. Use @name to give indications, or wait for it to end."],
    "flow.locked":["Hay un flujo sin terminar: no se puede cambiar el orden ni mover a sus agentes hasta que termine o lo detengas.","A flow is unfinished: the order cannot change and its agents cannot move until it ends or you stop it."],
    "flow.notPaused":["El flujo ya no está esperando esa decisión.","The flow is no longer waiting for that choice."],
    "flow.notRunning":["El flujo ya terminó.","The flow already ended."],
    "flow.interrupted":["El motor se cerró mientras este paso trabajaba.","The engine closed while this step was working."],
    "flow.agentGone":["El agente ya no está en el departamento (se movió, ocultó o borró).","The agent is no longer in the department (moved, hidden or deleted)."],
    "flow.providerDisabled":["El proveedor de este agente está desactivado en Configuración.","This agent's provider is disabled in Settings."],
    "flow.agentNotInDepartment":["Ese agente no está en este departamento.","That agent is not in this department."],
    "flow.duplicateAgent":["Cada agente aparece una sola vez en el flujo. Para repetir un rol, duplica el agente.","Each agent appears once in the flow. To repeat a role, duplicate the agent."],
    "flow.invalidConversation":["El flujo solo se lanza desde el chat general del departamento.","A flow only starts from the department's general chat."],
    "flow.steeringTooLong":["Las indicaciones para este paso son demasiado largas.","The indications for this step are too long."],
    "refs.missing":["Ya no existe en las carpetas del departamento.","It no longer exists in the department folders."],
  };
  const found=known[code];
  if(found)return found[es?0:1];
  return error.startsWith("flow.")?(es?`Error del flujo (${error}).`:`Flow error (${error}).`):error;
}

const unfinished=(flow:Flow|null|undefined)=>!!flow&&["running","failed","interrupted"].includes(flow.status);

/** The department's flow state, read from the engine: polled every second while a flow is unfinished. `onChange`
 * runs when the flow changes (a new revision), so the chat can reload the messages the agents posted. */
export function useFlow(departmentId:string|null,onChange?:()=>void){
  const [order,setOrder]=useState<FlowOrderEntry[]>([]);
  const [flow,setFlow]=useState<Flow|null>(null);
  const [error,setError]=useState("");
  const [busy,setBusy]=useState(false);
  const current=useRef(departmentId);current.current=departmentId;
  const seen=useRef("");
  const changed=useRef(onChange);changed.current=onChange;
  const apply=useCallback((next:Flow|null)=>{setFlow(next);const key=next?`${next.id}:${next.revision}`:"";if(key!==seen.current){const first=seen.current==="";seen.current=key;if(!first||next)changed.current?.()}},[]);
  const refresh=useCallback(async()=>{const id=current.current;if(!id)return;try{const state=await flowState(id);if(current.current===id){setOrder(state.order);apply(state.flow)}}catch{/* engine restarting: keep what is shown */}},[apply]);
  useEffect(()=>{setOrder([]);setFlow(null);seen.current="";setError("");if(departmentId)void refresh()},[departmentId,refresh]);
  const live=unfinished(flow);
  useEffect(()=>{if(!departmentId)return;const timer=setInterval(()=>{if(backgroundPollAllowed())void refresh()},live?1000:5000);return()=>clearInterval(timer)},[departmentId,live,refresh]);
  async function run<T>(work:()=>Promise<T>):Promise<T|undefined>{setBusy(true);setError("");try{return await work()}catch(e){setError(e instanceof Error?e.message:String(e));return undefined}finally{setBusy(false)}}
  return {order,flow,error,setError,busy,unfinished:live,refresh,
    active:order.filter(e=>e.position!==null),
    runningAgent:flow&&flow.status==="running"?flow.steps.find(s=>s.status==="running"||s.status==="waitingApproval")?.agentId??null:null,
    /** Shows the new order at once (D.2: badges and drag feel immediate) and puts back the engine's order if it refuses. */
    async saveOrder(agentIds:string[]){if(!current.current)return;const id=current.current;const before=order;
      setOrder(order.map(e=>{const i=agentIds.indexOf(e.agentId);return {...e,position:i<0?null:i+1}}).sort((a,b)=>(a.position??1e9)-(b.position??1e9)));
      await run(async()=>{try{const r=await setFlowOrder(id,agentIds);if(current.current===id)setOrder(r.order)}catch(e){if(current.current===id)setOrder(before);throw e}})},
    /** Throws the engine's error (the chat shows it where the message was typed). */
    async start(body:{conversationId:string;text:string;references:string[];mode:"simulated"|"live";language:Language}){if(!current.current)throw Error("flow.invalidRequest");const r=await startFlow({departmentId:current.current,...body});apply(r.flow);void refresh();return r.flow},
    async command(kind:"stop"|"retry"|"skip"){if(!flow)return;const id=flow.id;await run(async()=>{const r=await flowCommand(kind,id);apply(r.flow)});void refresh()},
  };
}
export type FlowState=ReturnType<typeof useFlow>;

function stepIcon(status:FlowStepStatus){return {pending:"○",running:"◐",waitingApproval:"🔐",done:"✓",failed:"✕",skipped:"↷",stopped:"■"}[status]}

/** Progress of the department's flow above the chat composer, with its actions. Finished flows can be closed. */
export function FlowPanel({state,language,isDeletedAgent}:{state:FlowState;language:Language;
  /** Phase E: steps of agents deleted later keep their name and provider and are labelled "deleted agent". */
  isDeletedAgent?:(id:string)=>boolean}){
  const c=copy[language];
  const {flow}=state;
  const [closed,setClosed]=useState<string|null>(null);
  const [details,setDetails]=useState(false);
  useEffect(()=>{setDetails(false)},[flow?.id]);
  if(!flow||(!state.unfinished&&closed===flow.id))return null;
  const done=flow.steps.filter(s=>s.status==="done").length;
  const failed=flow.steps.find(s=>s.status==="failed");
  const paused=flow.status==="failed"||flow.status==="interrupted";
  return <section className={`flow-panel is-${flow.status}`} aria-label={c.flow} aria-live="polite">
    <div className="flow-panel-head"><strong>{c.title(done,flow.steps.length)}</strong><span className={`flow-badge is-${flow.status}`}>{c.flowStatus[flow.status]} · {flow.mode==="live"?c.live:c.simulated}</span></div>
    <ol className="flow-steps">{flow.steps.map(s=><li key={s.position} className={`flow-step is-${s.status}`} aria-current={s.status==="running"||s.status==="waitingApproval"?"step":undefined}>
      <span className="flow-step-number" aria-hidden="true">{s.position}</span>
      <span className="flow-step-name"><b>{s.agentName}</b> <small className={`provider-${s.provider}`}>{PROVIDERS[s.provider]??s.provider}</small>{isDeletedAgent?.(s.agentId)&&<small className="deleted-agent-tag"> · {language==="es"?"agente eliminado":"deleted agent"}</small>}</span>
      <span className="flow-step-status"><span aria-hidden="true">{stepIcon(s.status)}</span> {c.stepStatus[s.status]}</span>
    </li>)}</ol>
    {paused&&failed&&<p className="flow-panel-error" role="alert">{flow.status==="interrupted"?c.interruptedAt(failed.position,failed.agentName):c.failedAt(failed.position,failed.agentName)} {failed.error&&failed.error!=="flow.interrupted"&&<span>{flowErrorText(failed.error,language)}</span>}</p>}
    {details&&<div className="flow-panel-details">
      <p><small>{c.request}</small><br/>{flow.request}</p>
      {flow.steps.filter(s=>s.attempts>0||s.error||s.steering).map(s=><p key={s.position}><b>{s.position}. {s.agentName}</b> · {c.attempts(s.attempts)} · {c.model}: {s.snapshot?.model??c.defaultModel}{s.error&&<><br/><code>{flowErrorText(s.error,language)}</code></>}{s.steering&&<><br/><small>{c.indications}:</small> {s.steering}</>}</p>)}
      {paused&&<small>{c.skipHint}</small>}
    </div>}
    {state.error&&<small role="alert" className="error">{flowErrorText(state.error,language)}</small>}
    <div className="flow-panel-actions">
      {flow.status==="running"&&<button type="button" className="compact danger" disabled={state.busy} onClick={()=>void state.command("stop")}>{c.stop}</button>}
      {paused&&<><button type="button" className="compact" disabled={state.busy} onClick={()=>void state.command("retry")}>{c.retry}</button><button type="button" className="alt compact" disabled={state.busy} onClick={()=>void state.command("skip")}>{c.skip}</button><button type="button" className="alt compact danger" disabled={state.busy} onClick={()=>void state.command("stop")}>{c.stopAll}</button></>}
      <button type="button" className="alt compact" aria-expanded={details} onClick={()=>setDetails(!details)}>{details?c.hideDetails:c.details}</button>
      {!state.unfinished&&<button type="button" className="alt compact" onClick={()=>setClosed(flow.id)}>{c.close}</button>}
    </div>
  </section>;
}

/** Bubble over the desk of the agent whose step failed (instead of its thought bubble). */
export function FlowFailureBubble({state,agentId,language}:{state:FlowState;agentId:string;language:Language}){
  const c=copy[language];
  const flow=state.flow;
  if(!flow||!(flow.status==="failed"||flow.status==="interrupted"))return null;
  const step=flow.steps.find(s=>s.status==="failed");
  if(!step||step.agentId!==agentId)return null;
  return <span className="thought file-approval-bubble flow-failure-bubble" role="group" aria-label={c.bubbleFailed}>
    <span>{c.bubbleFailed}</span>
    <span className="file-approval-bubble-op" title={step.error??""}>{step.error?flowErrorText(step.error,language):""}</span>
    <span className="file-approval-bubble-actions"><button type="button" disabled={state.busy} onClick={()=>void state.command("retry")}>{c.retry}</button><button type="button" className="alt" disabled={state.busy} onClick={()=>void state.command("skip")}>{c.skip}</button><button type="button" className="alt" disabled={state.busy} onClick={()=>void state.command("stop")}>{c.stopAll}</button></span>
  </span>;
}

const orderCopy={
  es:{handle:(name:string,n:number)=>`Turno ${n}: ${name}. Arrastra, o usa las flechas arriba y abajo para moverlo`,moved:(name:string,n:number)=>`${name} ahora tiene el turno ${n}.`,
    activateAll:"Activar todos (de izquierda a derecha)",lockedTitle:"Hay un flujo en curso",lockedBody:"La activación y el orden se desbloquean cuando termine o lo detengas (también si está detenido por un fallo).",dragHint:"Arrastra las filas por el asa ⠿ (o enfócala y usa ↑ ↓) para cambiar el orden. Activar añade al agente al final."},
  en:{handle:(name:string,n:number)=>`Turn ${n}: ${name}. Drag, or use the up and down arrows to move it`,moved:(name:string,n:number)=>`${name} now has turn ${n}.`,
    activateAll:"Activate all (left to right)",lockedTitle:"A flow is running",lockedBody:"Activation and order unlock when it ends or you stop it (also while it is stopped by a failure).",dragHint:"Drag rows by the ⠿ handle (or focus it and use ↑ ↓) to change the order. Activating adds the agent at the end."},
};

/** Active agents and their order, with drag-and-drop, keyboard and ↑↓ (inside Configure and in Settings, phase D.2).
 * sceneOrder: the agents left to right in the scene, for "activate all". */
export function FlowOrder({state,language,disabled,sceneOrder}:{state:FlowState;language:Language;disabled?:boolean;sceneOrder?:string[]}){
  const c=copy[language];const o=orderCopy[language];
  const active=state.order.filter(e=>e.position!==null);
  const inactive=state.order.filter(e=>e.position===null);
  const locked=state.unfinished||!!disabled;
  const ids=active.map(e=>e.agentId);
  const [dragging,setDragging]=useState<string|null>(null);
  const [over,setOver]=useState<number|null>(null);
  const [announce,setAnnounce]=useState("");
  const refocus=useRef<string|null>(null);
  const list=useRef<HTMLOListElement>(null);
  useEffect(()=>{if(refocus.current){const id=refocus.current;refocus.current=null;list.current?.querySelector<HTMLButtonElement>(`[data-flow-handle="${CSS.escape(id)}"]`)?.focus()}});
  const save=(next:string[])=>void state.saveOrder(next);
  const reorder=(from:number,to:number,keepFocus?:boolean)=>{const next=moveTo(ids,from,to);if(next.join()===ids.join())return;const name=active[from]?.name??"";if(keepFocus)refocus.current=ids[from];setAnnounce(o.moved(name,to+1));save(next)};
  const move=(i:number,delta:number)=>reorder(i,i+delta,true);
  const blocked=locked||state.busy;
  return <section className={"flow-order"+(state.unfinished?" is-locked":"")} aria-labelledby="flow-order-title">
    <div className="space-folders-heading"><strong id="flow-order-title">{c.order}</strong><small>{c.orderHint}</small></div>
    {state.unfinished&&<p className="flow-order-locked" role="status"><span aria-hidden="true">🔒</span> <b>{o.lockedTitle}.</b> {o.lockedBody}</p>}
    {state.order.length===0?<small>{c.noAgents}</small>:<>
      <small className="flow-order-label">{c.active}</small>
      {active.length===0&&<small>{c.none}</small>}
      {active.length>1&&!locked&&<small className="flow-order-hint">{o.dragHint}</small>}
      <ol ref={list} className="flow-order-list" onDragLeave={e=>{if(!e.currentTarget.contains(e.relatedTarget as Node))setOver(null)}}>{active.map((e,i)=><li key={e.agentId}
        className={"flow-order-row is-active"+(dragging===e.agentId?" is-dragging":"")+(over===i&&dragging&&dragging!==e.agentId?" is-drop-target":"")}
        draggable={!blocked} onDragStart={ev=>{setDragging(e.agentId);ev.dataTransfer.effectAllowed="move";ev.dataTransfer.setData("text/plain",e.agentId)}}
        onDragOver={ev=>{if(!dragging)return;ev.preventDefault();ev.dataTransfer.dropEffect="move";if(over!==i)setOver(i)}}
        onDrop={ev=>{ev.preventDefault();const from=ids.indexOf(dragging??ev.dataTransfer.getData("text/plain"));setDragging(null);setOver(null);if(from>=0)reorder(from,i)}}
        onDragEnd={()=>{setDragging(null);setOver(null)}}>
        <button type="button" className="flow-order-handle" data-flow-handle={e.agentId} aria-disabled={blocked||undefined} aria-label={o.handle(e.name,e.position??i+1)} title={blocked&&state.unfinished?o.lockedTitle:o.handle(e.name,e.position??i+1)}
          onKeyDown={ev=>{if(blocked)return;if(ev.key==="ArrowUp"){ev.preventDefault();move(i,-1)}else if(ev.key==="ArrowDown"){ev.preventDefault();move(i,1)}else if(ev.key==="Home"){ev.preventDefault();reorder(i,0,true)}else if(ev.key==="End"){ev.preventDefault();reorder(i,active.length-1,true)}}}><span aria-hidden="true">⠿</span></button>
        <span className="flow-order-number" aria-hidden="true">{e.position}</span>
        <span className="flow-order-name"><b>{e.name}</b> <small>{PROVIDERS[e.provider]??e.provider}</small></span>
        <span className="flow-order-actions">
          <button type="button" className="alt compact" disabled={blocked||i===0} aria-label={`${c.up}: ${e.name}`} title={c.up} onClick={()=>move(i,-1)}>↑</button>
          <button type="button" className="alt compact" disabled={blocked||i===active.length-1} aria-label={`${c.down}: ${e.name}`} title={c.down} onClick={()=>move(i,1)}>↓</button>
          <button type="button" className="alt compact" disabled={blocked} aria-label={`${c.remove}: ${e.name}`} onClick={()=>{setAnnounce("");save(deactivate(ids,e.agentId))}}>{c.remove}</button>
        </span>
      </li>)}</ol>
      {inactive.length>0&&<><small className="flow-order-label">{c.inactive}</small>
      <ul className="flow-order-list">{inactive.map(e=><li key={e.agentId} className="flow-order-row is-inactive">
        <span className="flow-order-handle is-empty" aria-hidden="true"/>
        <span className="flow-order-number" aria-hidden="true">–</span>
        <span className="flow-order-name"><b>{e.name}</b> <small>{PROVIDERS[e.provider]??e.provider}</small></span>
        <span className="flow-order-actions"><button type="button" className="compact" disabled={blocked} aria-label={`${c.activate}: ${e.name}`} onClick={()=>save(activate(ids,e.agentId))}>{c.activate}</button></span>
      </li>)}</ul>
      {inactive.length>1&&sceneOrder&&<button type="button" className="alt compact flow-order-all" disabled={blocked} onClick={()=>save(activateAllInSceneOrder(ids,sceneOrder.filter(id=>state.order.some(e=>e.agentId===id))))}>{o.activateAll}</button>}</>}
    </>}
    <span className="visually-hidden" role="status" aria-live="polite">{announce}</span>
    {state.busy&&<small>{c.saving}</small>}
    {state.error&&<small role="alert" className="error">{flowErrorText(state.error,language)}</small>}
  </section>;
}

/** FlowOrder for any department (Settings lists every department, not only the one in the scene). */
export function FlowOrderFor({departmentId,language,disabled}:{departmentId:string;language:Language;disabled?:boolean}){
  const state=useFlow(departmentId);
  return <FlowOrder state={state} language={language} disabled={disabled}/>;
}

/** Discreet line under the composer: who a message without @mention goes to. */
export function FlowHint({state,language}:{state:FlowState;language:Language}){
  const c=copy[language];
  const flow=state.flow;
  let text:string;
  if(flow&&flow.status==="running")text=c.hintBusy;
  else if(flow&&(flow.status==="failed"||flow.status==="interrupted"))text=c.hintPaused;
  else if(state.active.length===0)text=c.hintNone;
  else if(state.active.length===1)text=c.hintSolo(state.active[0].name);
  else text=c.hintFlow(state.active.map(e=>e.name).join(" → "));
  return <small className="flow-hint" aria-live="polite">⇢ {text}</small>;
}

/** The "#" references written in a text that exist in the department (files and folders), checked by the engine. */
export function useFoundReferences(text:string,departmentId:string):transport.ReferenceCheck[]{
  const refs=findReferences(text).slice(0,10);
  const key=refs.join("\n");
  const [found,setFound]=useState<transport.ReferenceCheck[]>([]);
  useEffect(()=>{let alive=true;setFound([]);if(!refs.length||!departmentId)return;transport.checkReferences(departmentId,refs).then(list=>{if(alive)setFound(list.filter(r=>r.status==="file"||r.status==="dir"))}).catch(()=>{});return()=>{alive=false}},[key,departmentId]);
  return found;
}

/** Under an agent's reply: the "#" references it wrote that exist in the department, with a button that shows each
 * one in the system file browser (a file is selected in its folder, never opened or run). */
export function ReplyReferences({text,departmentId,language}:{text:string;departmentId:string;language:Language}){
  const c=copy[language];
  const found=useFoundReferences(text,departmentId);
  const [problem,setProblem]=useState("");
  if(!found.length)return null;
  return <div className="reply-references" role="group" aria-label={c.refsTitle}>
    {found.map(r=><button key={r.ref} type="button" className="alt compact reply-reference" title={r.path} onClick={()=>{setProblem("");openReference(departmentId,r.ref).catch(e=>setProblem(flowErrorText(e instanceof Error?e.message:String(e),language)||c.openFailed))}}><span aria-hidden="true">{r.status==="dir"?"📁":"📄"}</span> {r.ref} <small>· {c.openRef}</small></button>)}
    {problem&&<small role="alert" className="error">{problem}</small>}
  </div>;
}

export type {Flow,FlowStep};
