import React,{useEffect,useState} from "react";
import type {Language} from "../../../web/types";
import * as transport from "../../../web/transport";
import type {FlowState} from "./Flow";
import {flowErrorText,useFoundReferences} from "./Flow";
import {openReference} from "./api";
import type {FlowStepStatus} from "./types";
import {UndoButton} from "../../agent-files/ui/UndoDialog";
import {finalDeliveries,flowProgress,rememberDismissed,sceneTurns,stageOfStep,summarize,toggleStage,type SceneTurn} from "./turns";

/** Phase D.2: the ordered flow inside the retro scene: turn badges, greyed agents, the flow banner and the
 * failure / final delivery bubbles. The engine (phase D.1) is the source of truth; this only shows and sends. */
const copy={
  es:{
    turn:(n:number)=>`Turno ${n}`,off:"Sin turno",offLong:"No participa en el flujo",
    activateAs:(name:string,n:number)=>`Activar a ${name} en el flujo (turno ${n})`,deactivate:(name:string,n:number)=>`Turno ${n}: ${name}. Quitar del flujo (los demás se renumeran)`,
    menuActivate:(n:number)=>`Activar en el flujo · turno ${n}`,menuDeactivate:(n:number)=>`Quitar del flujo · turno ${n}`,menuTitle:"Flujo del departamento",
    locked:"Hay un flujo en curso",lockedLong:"Hay un flujo en curso: la activación y el orden se desbloquean cuando termine o lo detengas.",
    status:{pending:"Espera",running:"Trabajando",waitingApproval:"Espera tu aprobación",done:"Hecho",failed:"Falló",skipped:"Saltado",stopped:"Detenido"} satisfies Record<FlowStepStatus,string>,
    plate:{pending:"Espera",running:"Trabajando",waitingApproval:"Aprobación",done:"Hecho",failed:"Falló",skipped:"Saltado",stopped:"Detenido"} satisfies Record<FlowStepStatus,string>,
    banner:(done:number,total:number)=>`Flujo ${done}/${total}`,bannerNow:(name:string,status:string)=>`${name}: ${status}`,bannerPaused:"Detenido por un fallo",bannerInterrupted:"Interrumpido",
    failed:"Algo falló",noFiles:"Terminó sin archivos",failedStep:(n:number,name:string)=>`Paso ${n} · ${name}`,details:"Detalles",hideDetails:"Ocultar",retry:"Reintentar",accept:"Continuar igual",skip:"Pasar al siguiente",stop:"Detener",
    attempts:(n:number)=>n===1?"1 intento":`${n} intentos`,noDetail:"Sin más detalles del motor.",interrupted:"El motor se cerró durante este paso.",
    delivered:"¡Entregado!",deliveredBy:(name:string)=>`Entrega final de ${name}`,showInFolder:"Mostrar en carpeta",openFolder:"Abrir carpeta",copyPath:"Copiar ruta",copied:"Ruta copiada",
    departmentFolder:"Abrir carpeta del departamento",viewChat:"Ver en el chat",close:"Cerrar",openFailed:"No se pudo abrir.",
    filesNote:"Los archivos se muestran seleccionados en su carpeta; la app no los ejecuta.",
    stack:(n:number)=>`${n} avisos de este agente`,
    parallel:"a la vez con otros",parallelShort:"a la vez",stage:(n:number,k:number)=>`etapa ${n}/${k}`,
  },
  en:{
    turn:(n:number)=>`Turn ${n}`,off:"No turn",offLong:"Not in the flow",
    activateAs:(name:string,n:number)=>`Activate ${name} in the flow (turn ${n})`,deactivate:(name:string,n:number)=>`Turn ${n}: ${name}. Remove from the flow (the others are renumbered)`,
    menuActivate:(n:number)=>`Activate in the flow · turn ${n}`,menuDeactivate:(n:number)=>`Remove from the flow · turn ${n}`,menuTitle:"Department flow",
    locked:"A flow is running",lockedLong:"A flow is running: activation and order unlock when it ends or you stop it.",
    status:{pending:"Waiting",running:"Working",waitingApproval:"Waiting for your approval",done:"Done",failed:"Failed",skipped:"Skipped",stopped:"Stopped"} satisfies Record<FlowStepStatus,string>,
    plate:{pending:"Waiting",running:"Working",waitingApproval:"Approval",done:"Done",failed:"Failed",skipped:"Skipped",stopped:"Stopped"} satisfies Record<FlowStepStatus,string>,
    banner:(done:number,total:number)=>`Flow ${done}/${total}`,bannerNow:(name:string,status:string)=>`${name}: ${status}`,bannerPaused:"Stopped by a failure",bannerInterrupted:"Interrupted",
    failed:"Something failed",noFiles:"Ended without files",failedStep:(n:number,name:string)=>`Step ${n} · ${name}`,details:"Details",hideDetails:"Hide",retry:"Retry",accept:"Continue anyway",skip:"Pass to the next",stop:"Stop",
    attempts:(n:number)=>n===1?"1 attempt":`${n} attempts`,noDetail:"No more details from the engine.",interrupted:"The engine closed during this step.",
    delivered:"Delivered!",deliveredBy:(name:string)=>`Final delivery by ${name}`,showInFolder:"Show in folder",openFolder:"Open folder",copyPath:"Copy path",copied:"Path copied",
    departmentFolder:"Open department folder",viewChat:"View in chat",close:"Close",openFailed:"It could not be opened.",
    filesNote:"Files are shown selected in their folder; the app never runs them.",
    stack:(n:number)=>`${n} notices from this agent`,
    parallel:"at the same time as others",parallelShort:"at once",stage:(n:number,k:number)=>`stage ${n}/${k}`,
  },
};

const STATUS_GLYPH:Record<FlowStepStatus,string>={pending:"",running:"▶",waitingApproval:"?",done:"✓",failed:"!",skipped:"↷",stopped:"■"};
const DISMISSED_KEY="department-flow-dismissed-deliveries";
function readDismissed():string[]{try{const v=JSON.parse(localStorage.getItem(DISMISSED_KEY)??"[]");return Array.isArray(v)?v.filter(x=>typeof x==="string"):[]}catch{return []}}

/** Turns of the department's agents for the scene, plus the toggle the badges and the agent menu use. */
export function useSceneTurns(state:FlowState,agentIds:string[]){
  const turns=sceneTurns(state.order,state.flow,agentIds);
  const stages=state.stages.map(s=>s.filter(id=>agentIds.includes(id))).filter(s=>s.length>0);
  const locked=state.unfinished;
  return {turns,locked,activeCount:stages.flat().length,nextTurn:stages.length+1,
    /** Activating adds the agent as a new last stage; removing renumbers the stages after it. */
    toggle(agentId:string){if(locked||state.busy)return;void state.saveStages(toggleStage(stages,agentId))}};
}
export type SceneTurns=ReturnType<typeof useSceneTurns>;

/** Pixel badge over an agent's desk: its turn (and step state while a flow runs), or an empty slot to activate it. */
export function SceneTurnBadge({turns,agentId,name,language,disabled}:{turns:SceneTurns;agentId:string;name:string;language:Language;disabled?:boolean}){
  const c=copy[language];
  const turn:SceneTurn=turns.turns[agentId]??{position:null};
  const blocked=turns.locked||!!disabled;
  const state=turn.status;
  const label=turn.position===null
    ?(turns.locked?`${name}: ${c.offLong}. ${c.locked}.`:c.activateAs(name,turns.nextTurn))
    :state?`${c.turn(turn.position)}${turn.parallel?` (${c.parallel})`:""}: ${name} · ${c.status[state]}${turns.locked?`. ${c.locked}.`:""}`:`${c.deactivate(name,turn.position)}${turn.parallel?` · ${c.parallel}`:""}`;
  return <button type="button" className={`turn-badge${turn.position===null?" is-off":" is-on"}${state?` is-${state}`:""}${turn.parallel?" is-parallel":""}`} aria-label={label} title={label}
    aria-disabled={blocked||undefined} onClick={e=>{e.stopPropagation();if(!blocked)turns.toggle(agentId)}}>
    {turn.position===null?<span aria-hidden="true">+</span>:<><span aria-hidden="true">{turn.position}</span>{state&&STATUS_GLYPH[state]&&<i aria-hidden="true">{STATUS_GLYPH[state]}</i>}</>}
  </button>;
}

/** Short state for the agent's name plate (text, so the grey is never the only cue). */
export function turnNote(turns:SceneTurns,agentId:string,language:Language):string{
  const c=copy[language];const turn=turns.turns[agentId];
  if(!turn||turn.position===null)return c.off;
  // "Working" already comes from the plate itself while the step runs.
  const base=turn.parallel?`${c.turn(turn.position)} ‖`:c.turn(turn.position);
  return turn.status&&turn.status!=="running"?`${base} · ${c.plate[turn.status]}`:base;
}

/** Control in the agent's scene menu, same action as the badge. */
export function SceneTurnMenuItem({turns,agentId,language,disabled}:{turns:SceneTurns;agentId:string;language:Language;disabled?:boolean}){
  const c=copy[language];
  const turn=turns.turns[agentId]??{position:null};
  const blocked=turns.locked||!!disabled;
  return <div className="agent-menu-turn" role="group" aria-label={c.menuTitle}>
    <button type="button" disabled={blocked} aria-pressed={turn.position!==null} onClick={()=>turns.toggle(agentId)}>
      <span className="turn-badge-mini" aria-hidden="true">{turn.position??"+"}</span>{turn.position===null?c.menuActivate(turns.nextTurn):c.menuDeactivate(turn.position)}
    </button>
    {turns.locked&&<small role="note">{c.lockedLong}</small>}
  </div>;
}

/** Banner at the top of the scene while a flow is unfinished: progress, who is on, and the lock. */
export function FlowSceneBanner({state,language}:{state:FlowState;language:Language}){
  const c=copy[language];
  const flow=state.flow;
  if(!flow||!state.unfinished)return null;
  const {done,total,current,working,stage,stages}=flowProgress(flow);
  const names=working.filter(s=>s.status!=="failed").map(s=>s.agentName).join(", ");
  const now=flow.status==="failed"?c.bannerPaused:flow.status==="interrupted"?c.bannerInterrupted:current?c.bannerNow(names||current.agentName,c.status[current.status]):"";
  return <div className={`flow-scene-banner is-${flow.status}`} role="status" aria-live="polite">
    <span className="flow-scene-banner-lock" aria-hidden="true">🔒</span>
    <span><b>{c.banner(done,total)}</b>{stages<total&&stage!==null&&<> · {c.stage(stage,stages)}</>}{now&&<> · {now}</>}</span>
    <small>{c.locked}</small>
    <span className="flow-scene-banner-steps" aria-hidden="true">{flow.steps.map(s=><i key={s.position} className={`is-${s.status}`}>{stageOfStep(s)}</i>)}</span>
  </div>;
}

/** Failure bubble over the desk of the agent whose step failed: details, retry, pass on, stop (same actions as the chat panel). */
export function FlowSceneFailure({state,agentId,language}:{state:FlowState;agentId:string;language:Language}){
  const c=copy[language];
  const [open,setOpen]=useState(false);
  const flow=state.flow;
  useEffect(()=>setOpen(false),[flow?.id]);
  if(!flow||!(flow.status==="failed"||flow.status==="interrupted"))return null;
  const step=flow.steps.find(s=>s.status==="failed"&&s.agentId===agentId);
  if(!step)return null;
  const detail=step.error==="flow.interrupted"||flow.status==="interrupted"?c.interrupted:step.error?flowErrorText(step.error,language):c.noDetail;
  return <span className="thought scene-bubble flow-failure-bubble" role="group" aria-label={`${c.failed}. ${c.failedStep(step.position,step.agentName)}`}>
    <b>⚠ {step.error==="flow.noFiles"?c.noFiles:c.failed}</b>
    <span className="scene-bubble-sub">{c.failedStep(step.position,step.agentName)}</span>
    {open&&<span className="scene-bubble-details">{detail}<br/><small>{c.attempts(step.attempts)}</small></span>}
    <span className="file-approval-bubble-actions">
      <button type="button" className="alt" aria-expanded={open} onClick={()=>setOpen(!open)}>{open?c.hideDetails:c.details}</button>
      {step.error==="flow.noFiles"&&<button type="button" disabled={state.busy} onClick={()=>void state.command("accept",step.position)}>{c.accept}</button>}
      <button type="button" disabled={state.busy} onClick={()=>void state.command("retry",step.position)}>{c.retry}</button>
      <button type="button" className="alt" disabled={state.busy} onClick={()=>void state.command("skip",step.position)}>{c.skip}</button>
      <button type="button" className="alt" disabled={state.busy} onClick={()=>void state.command("stop")}>{c.stop}</button>
    </span>
  </span>;
}

/** Buttons for what a delivery references: show each file in its folder / open each folder, copy its path; with
 * none, open the department folder. Shared by the scene bubble and the chat message. */
export function DeliveryActions({text,departmentId,language,compact}:{text:string;departmentId:string;language:Language;compact?:boolean}){
  const c=copy[language];
  const found=useFoundReferences(text,departmentId);
  const [note,setNote]=useState("");
  async function copyPath(path:string){try{await navigator.clipboard.writeText(path);setNote(c.copied)}catch{setNote(path)}}
  const fail=(e:unknown)=>setNote(flowErrorText(e instanceof Error?e.message:String(e),language)||c.openFailed);
  return <span className={"delivery-actions"+(compact?" is-compact":"")}>
    {found.slice(0,compact?2:10).map(r=><span key={r.ref} className="delivery-ref">
      <span className="delivery-ref-name" title={r.path}><span aria-hidden="true">{r.status==="dir"?"📁":"📄"}</span> {r.ref}</span>
      <button type="button" onClick={()=>{setNote("");openReference(departmentId,r.ref).catch(fail)}} aria-label={`${r.status==="dir"?c.openFolder:c.showInFolder}: ${r.ref}`}>{r.status==="dir"?c.openFolder:c.showInFolder}</button>
      <button type="button" className="alt" onClick={()=>void copyPath(r.path)} aria-label={`${c.copyPath}: ${r.ref}`}>{c.copyPath}</button>
    </span>)}
    {found.length===0&&<button type="button" className="alt" onClick={()=>{setNote("");transport.openDepartmentFolder(departmentId).catch(fail)}}>{c.departmentFolder}</button>}
    {found.some(r=>r.status==="file")&&!compact&&<small className="delivery-note">{c.filesNote}</small>}
    {note&&<small role="status" className="delivery-note">{note}</small>}
  </span>;
}

/** The finished flow's deliveries (one per agent of a parallel last stage): shown until the user closes them
 * (remembered per flow; closing one bubble closes the flow's delivery). */
export function useDelivery(state:FlowState){
  const deliveries=finalDeliveries(state.flow);
  const delivery=deliveries[0]??null;
  const [dismissed,setDismissed]=useState<string[]>(readDismissed);
  const shown=delivery&&!dismissed.includes(delivery.flowId)?deliveries:[];
  return {delivery,deliveries,visible:shown[0]??null,
    /** The visible delivery of an agent, if it delivered. */
    visibleFor:(agentId:string)=>shown.find(d=>d.agentId===agentId)??null,
    dismiss(){if(!delivery)return;const next=rememberDismissed(dismissed,delivery.flowId);setDismissed(next);try{localStorage.setItem(DISMISSED_KEY,JSON.stringify(next))}catch{/* not kept */}}};
}
export type DeliveryState=ReturnType<typeof useDelivery>;

/** Bubble over the last agent's desk when the flow finished: summary + what it references. */
export function FlowSceneDelivery({delivery,agentId,departmentId,language,onViewChat}:{delivery:DeliveryState;agentId:string;departmentId:string;language:Language;onViewChat:()=>void}){
  const c=copy[language];
  const d=delivery.visibleFor(agentId);
  if(!d)return null;
  return <span className="thought scene-bubble flow-delivery-bubble" role="group" aria-label={`${c.delivered} ${c.deliveredBy(d.agentName)}`}>
    <b>★ {c.delivered}</b>
    <span className="scene-bubble-summary">{summarize(d.result,140)}</span>
    <DeliveryActions text={d.result} departmentId={departmentId} language={language} compact/>
    <span className="file-approval-bubble-actions">
      <button type="button" onClick={onViewChat}>{c.viewChat}</button>
      <UndoButton departmentId={departmentId} scope={{kind:"flow",flowId:d.flowId}} language={language}/>
      <button type="button" className="alt" onClick={delivery.dismiss} aria-label={`${c.close}: ${c.deliveredBy(d.agentName)}`}>{c.close}</button>
    </span>
  </span>;
}

/** Bubbles of one agent stacked (approvals first). With more than one, the stack says how many. */
export function SceneBubbleStack({children,language}:{children:React.ReactNode[];language:Language}){
  const items=children.filter(Boolean);
  if(items.length===0)return null;
  if(items.length===1)return <>{items[0]}</>;
  return <span className="scene-bubble-stack" role="group" aria-label={copy[language].stack(items.length)}>{items.map((item,i)=><React.Fragment key={i}>{item}</React.Fragment>)}</span>;
}

/** Header of the final delivery in the chat (under the last agent's message), with the same buttons as the bubble. */
export function ChatDelivery({state,message,departmentId,language}:{state:FlowState;message:{flowId?:string;flowStep?:number;agent?:string};departmentId:string;language:Language}){
  const c=copy[language];
  const d=finalDeliveries(state.flow).find(x=>message.flowId===x.flowId&&message.flowStep===x.position);
  if(!d)return null;
  return <div className="chat-delivery" role="group" aria-label={c.deliveredBy(d.agentName)}>
    <strong><span aria-hidden="true">★</span> {c.deliveredBy(d.agentName)}</strong>
    <DeliveryActions text={d.result} departmentId={departmentId} language={language}/>
    <UndoButton departmentId={departmentId} scope={{kind:"flow",flowId:d.flowId}} language={language}/>
  </div>;
}

/** Scrolls the chat to its last message (the delivery) and focuses it for keyboard users. */
export function scrollChatToEnd(){
  const view=document.querySelector<HTMLElement>(".chat-messages");
  if(!view)return;
  view.scrollTop=view.scrollHeight;
  const last=Array.from(view.querySelectorAll<HTMLElement>(".chat-message")).pop();
  if(last){last.tabIndex=-1;last.focus({preventScroll:true})}
}

/** True for the last agent's message of the department's finished flow (the chat shows ChatDelivery for it). */
export function isDeliveryMessage(state:FlowState,message:{flowId?:string;flowStep?:number}):boolean{
  return finalDeliveries(state.flow).some(d=>message.flowId===d.flowId&&message.flowStep===d.position);
}

/** Agents whose failed step holds the flow (failure bubble over their desks; several in a parallel stage). */
export function failedStepAgents(state:FlowState):string[]{
  const flow=state.flow;
  if(!flow||!(flow.status==="failed"||flow.status==="interrupted"))return [];
  return flow.steps.filter(s=>s.status==="failed").map(s=>s.agentId);
}
/** The first agent whose failed step holds the flow, or null. */
export function failedStepAgent(state:FlowState):string|null{return failedStepAgents(state)[0]??null}
