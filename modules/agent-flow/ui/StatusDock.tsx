import React,{useEffect,useId,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import type {FlowState} from "./Flow";
import {FlowPanel} from "./Flow";
import {PlanCard} from "./Coordinator";
import {AdviceUndo} from "./Advice";
import {ConfigBatches,hasConfigBatches} from "./ConfigBatch";
import {dockSummary,type DockItem,type DockSummary} from "./dock";
import {flowProgress} from "./turns";
import {visiblePlan} from "./plan";
import {coordinatorStepText,elapsedText} from "./coordinatorStep";

/** One status line fixed above the chat composer instead of the status cards that used to stack under the messages
 * (approvals, the flow, failures and pauses, the planning turn, the settled plan). It opens a floating panel that
 * overlays the chat, so the message list keeps its height. The engine owns every state; this only summarises it and
 * hosts the existing cards. A draft plan waiting for approval keeps its own card in the chat. */
const copy={
  es:{
    region:"Estado del flujo",open:"Ver detalles",hide:"Ocultar detalles",title:"Estado del flujo",close:"Cerrar",stop:"Detener",review:"Revisar y aprobar",stopTitle:"Detener el flujo",more:(n:number)=>`${n} más`,
    approvals:(n:number)=>n===1?"1 aprobación pendiente":`${n} aprobaciones pendientes`,
    flow:(done:number,total:number)=>`Flujo ${done}/${total}`,
    failed:(names:string)=>names?`${names} falló`:"detenido por un fallo",noFiles:(names:string)=>names?`${names} terminó sin archivos`:"terminó sin archivos",interrupted:"interrumpido",
    working:(names:string)=>names?`${names} trabajando`:"en curso",
    planning:"Coordinador",elapsedTitle:"Tiempo trabajando",planError:"El coordinador no pudo responder",
    consolidating:(name:string)=>`${name} consolidando entregas…`,
    finished:{done:"terminado",stopped:"detenido"},
    plan:{approved:"Plan aprobado",running:"Plan en curso",done:"Plan terminado",discarded:"Plan descartado",superseded:"Plan reemplazado"},stages:(n:number)=>n===1?"1 etapa":`${n} etapas`,
    tone:{urgent:"Requiere tu atención",busy:"En curso",calm:"Sin pendientes"},
  },
  en:{
    region:"Flow status",open:"View details",hide:"Hide details",title:"Flow status",close:"Close",stop:"Stop",review:"Review and approve",stopTitle:"Stop the flow",more:(n:number)=>`${n} more`,
    approvals:(n:number)=>n===1?"1 approval waiting":`${n} approvals waiting`,
    flow:(done:number,total:number)=>`Flow ${done}/${total}`,
    failed:(names:string)=>names?`${names} failed`:"stopped by a failure",noFiles:(names:string)=>names?`${names} ended without files`:"ended without files",interrupted:"interrupted",
    working:(names:string)=>names?`${names} working`:"running",
    planning:"Coordinator",elapsedTitle:"Time working",planError:"The coordinator could not answer",
    consolidating:(name:string)=>`${name} consolidating deliveries…`,
    finished:{done:"finished",stopped:"stopped"},
    plan:{approved:"Plan approved",running:"Plan running",done:"Plan done",discarded:"Plan discarded",superseded:"Plan superseded"},stages:(n:number)=>n===1?"1 stage":`${n} stages`,
    tone:{urgent:"Needs your attention",busy:"In progress",calm:"Nothing pending"},
  },
};

/** The dock's line for one item. */
export function dockText(item:DockItem,language:Language):string{
  const c=copy[language];
  switch(item.kind){
    case "approvals":return c.approvals(item.count);
    case "failed":{const names=item.agents.join(", ");return `${c.flow(item.done,item.total)} · ${item.interrupted?c.interrupted:item.noFiles?c.noFiles(names):c.failed(names)}`}
    case "running":return `${c.flow(item.done,item.total)} · ${c.working(item.agents.join(", "))}`;
    case "planning":return `${c.planning} · ${coordinatorStepText(item.step,language)}`;
    case "consolidating":return c.consolidating(item.coordinator);
    case "planError":return c.planError;
    case "finished":return `${c.flow(item.done,item.total)} · ${c.finished[item.status]}`;
    case "plan":return `${c.plan[item.status]}${item.stages>0?` · ${c.stages(item.stages)}`:""}`;
  }
}
const GLYPH={urgent:"⚠",busy:"◐",calm:"✓"} as const;

export function StatusDock({state,language,departmentId,isDeletedAgent,approvalCount,approvals,approvalText,onReviewApproval}:{state:FlowState;language:Language;departmentId:string;isDeletedAgent?:(id:string)=>boolean;
  /** Pending file approvals of the department and the notice that lists them (it lives in agent-files). */
  approvalCount:number;approvals?:React.ReactNode;
  /** Plain-words line for the first waiting approval (e.g. "Ana wants to run a command: …") and the way to open its dialog. */
  approvalText?:string;onReviewApproval?:()=>void}){
  const c=copy[language];
  const [open,setOpen]=useState(false);
  const [closedFlow,setClosedFlow]=useState<string|null>(null);
  const [closedPlan,setClosedPlan]=useState<string|null>(null);
  const root=useRef<HTMLDivElement>(null);
  const toggle=useRef<HTMLButtonElement>(null);
  const panelId=useId();
  const summary:DockSummary|null=dockSummary({flow:state.flow,progress:state.flow?flowProgress(state.flow):null,plan:visiblePlan(state.coordinator,closedPlan),coordinator:state.coordinator,planError:state.planError,approvals:approvalCount,closedFlow});
  const visible=summary!==null;
  useEffect(()=>{if(!visible)setOpen(false)},[visible]);
  useEffect(()=>{
    if(!open)return;
    const inDialog=(node:EventTarget|null)=>node instanceof Element&&!!node.closest('[role="dialog"],[role="alertdialog"]');
    // Pointer outside (not inside a dialog opened from the panel, which lives in a portal) and Escape close the panel.
    function outside(e:PointerEvent){if(e.target instanceof Node&&!root.current?.contains(e.target)&&!inDialog(e.target))setOpen(false)}
    function escape(e:KeyboardEvent){if(e.key!=="Escape"||e.defaultPrevented||inDialog(document.activeElement))return;e.preventDefault();setOpen(false);toggle.current?.focus()}
    document.addEventListener("pointerdown",outside);document.addEventListener("keydown",escape);
    return()=>{document.removeEventListener("pointerdown",outside);document.removeEventListener("keydown",escape)};
  },[open]);
  // A pending configuration proposal needs the user even when the flow has nothing to say: it keeps its own card.
  if(!summary)return hasConfigBatches(state)?<div className="status-dock-config"><ConfigBatches state={state} language={language} departmentId={departmentId}/></div>:null;
  const text=summary.primary.kind==="approvals"&&approvalText?(approvalCount>1?`${approvalText} · ${c.more(approvalCount-1)}`:approvalText):dockText(summary.primary,language);
  const running=state.flow?.status==="running";
  const elapsed=summary.primary.kind==="planning"?elapsedText(summary.primary.elapsed):"";
  return <>
  {hasConfigBatches(state)&&<div className="status-dock-config"><ConfigBatches state={state} language={language} departmentId={departmentId}/></div>}
  <div ref={root} className={`status-dock is-${summary.tone}${open?" is-open":""}`}>
    {/* The panel stays mounted (only hidden) so a card keeps its own state, like an edit in progress or an open detail. */}
    <section id={panelId} className="status-dock-panel" aria-label={c.region} hidden={!open}>
      <div className="status-dock-panel-head"><strong>{c.title}</strong><button type="button" className="alt compact" onClick={()=>{setOpen(false);toggle.current?.focus()}}>{c.close}</button></div>
      <div className="status-dock-panel-body">
        {approvals}
        <FlowPanel state={state} language={language} isDeletedAgent={isDeletedAgent} closedId={closedFlow} onClose={setClosedFlow}/>
        <PlanCard state={state} language={language} departmentId={departmentId} view="settled" closedId={closedPlan} onClose={setClosedPlan}/>
        <AdviceUndo state={state} language={language}/>
      </div>
    </section>
    <div className="status-dock-bar">
      <button ref={toggle} type="button" className="status-dock-toggle" aria-expanded={open} aria-controls={panelId} title={open?c.hide:c.open}
        aria-label={`${text}${summary.extra>0?`, ${c.more(summary.extra)}`:""}. ${summary.tone==="calm"&&state.coordinator?.blockers?.length?"":`${c.tone[summary.tone]}. `}${open?c.hide:c.open}`} onClick={()=>setOpen(!open)}>
        <span className="status-dock-glyph" aria-hidden="true">{GLYPH[summary.tone]}</span>
        <span className="status-dock-text" aria-hidden="true">{text}</span>
        {/* Outside the live region below: a clock that ticks every second must not be announced every second. */}
        {elapsed&&<span className="status-dock-elapsed" title={c.elapsedTitle} aria-hidden="true">{elapsed}</span>}
        {summary.extra>0&&<span className="status-dock-extra" aria-hidden="true">+{summary.extra}</span>}
        <span className="status-dock-chevron" aria-hidden="true">{open?"▾":"▴"}</span>
      </button>
      <span className="visually-hidden" role="status" aria-live={summary.tone==="urgent"?"assertive":"polite"} aria-atomic="true">{text}</span>
      {approvalCount>0&&onReviewApproval&&<button type="button" className="compact status-dock-review" onClick={onReviewApproval}>{c.review}</button>}
      {running&&<button type="button" className="compact danger status-dock-stop" disabled={state.busy} title={c.stopTitle} onClick={()=>void state.command("stop")}>{c.stop}</button>}
    </div>
  </div>
  </>;
}
