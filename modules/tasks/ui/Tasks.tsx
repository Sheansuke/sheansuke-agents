import React,{useCallback,useEffect,useRef,useState} from "react";
import {modelDisplay,providerLabel} from "../../../web/types";
import type {Language} from "../../../web/types";
import {flowCommand,flowErrorText,openReference} from "../../agent-flow";
import {UndoButton,shortPath} from "../../agent-files";
import {shortCommand} from "../../agent-files/ui/FileApprovals";
import {backgroundPollAllowed} from "../../notifications";
import {Inbox,Proposals} from "../../inbound-mcp";
import {RunDetails} from "../../run-details";
import {listTasks,taskDetail} from "./api";
import {PanelResizeHandle} from "../../../web/PanelResizeHandle";
import {Board} from "./Board";
import {Backlog} from "./Backlog";
import {Queue} from "./Queue";
import {useQueueCounts} from "./useQueueCounts";
import backlogStyles from "./Backlog.module.css";
import {TaskReview,reviewable} from "./TaskReview";
import {TaskEvidence} from "./TaskEvidence";
import {TaskFile} from "./TaskFile";
import {TaskImpact} from "./TaskImpact";
import {TaskDelivery} from "./TaskDelivery";
import {DeliveryReview} from "./DeliveryReview";
import {TaskAcceptance} from "./TaskAcceptance";
import {Gutter,TaskTabs} from "./TaskTabs";
import taskDetailStyles from "./TaskTabs.module.css";
import type {TaskTab} from "./taskTabNavigation";
import {FILTERS,PAGE_SIZE,appendPage,isPlanDraft,subtaskSummary,durationMs,fileCounts,firstLine,formatDuration,groupStages,isLive,loadView,mergeFirstPage,parseEngineTime,relativeTime,saveView,statusKey,type StatusKey} from "./logic";
import type {BoardItem,FileChange,InboxCard,StepAction,SubtaskState,TaskDetail,TaskFilter,TaskItem,TaskStep,TaskStepStatus,TasksView} from "./types";

/** The department's Tasks: a read-only history over its plans and flows (engine: modules/orchestration/task_store.rs). Every action
 *  reuses what already exists (flow retry / pass on / continue anyway / stop, the plan card, the approval card, Undo). */
const copy={
  es:{
    open:"Abrir las tareas del departamento",title:"Tareas",close:"Cerrar tareas",refresh:"Actualizar",resizePanel:"Cambiar ancho del panel de tareas",back:"Volver a la lista",backBoard:"Volver al tablero",
    view:{label:"Vista de las tareas",list:"Tareas",board:"Tablero",backlog:"Backlog",queue:"Cola",proposals:"Cambios propuestos"},allDepartments:"Todos los departamentos",
    hint:"Consulta los planes, pasos y archivos modificados de cada tarea.",
    filters:"Filtrar tareas",filter:{all:"Todas",attention:"Necesitan atención",running:"En curso",done:"Hechas"} as Record<TaskFilter,string>,
    loading:"Cargando…",failed:"No se pudieron cargar las tareas.",retryLoad:"Reintentar",refreshFailed:"No se pudo actualizar: se muestra lo último que se cargó.",more:"Cargar más",
    empty:"Todavía no hay tareas. Envía un mensaje en el chat general.",emptyFiltered:"Ninguna tarea coincide con este filtro.",
    directNote:"Los mensajes directos a un agente (@nombre) no son tareas: no aparecen aquí.",
    status:{pending:"Pendiente",running:"En curso",pausedApproval:"En pausa: aprobación",pausedAnswer:"Falta tu respuesta",pausedError:"En pausa: error",pausedNoFiles:"En pausa: sin archivos",pausedInterrupted:"En pausa: interrumpida",done:"Hecha",stopped:"Detenida",notRun:"No se ejecutó"} as Record<StatusKey,string>,
    reason:{
      planDraft:"Esperando que apruebes el plan",needsAnswer:(question:string)=>`Espera tu respuesta: ${question}`,starting:"El plan se aprobó, pero el flujo no llegó a empezar",
      running:(stage:number,stages:number,who:string[])=>`${stages>1?`Etapa ${stage} de ${stages}`:"Trabajando"}${who.length?`: ${who.join(", ")}`:""}`,
      approval:(who:string,verb:string,path:string)=>`${who} quiere ${verb} ${path}`,command:(who:string,cmd:string)=>`${who} quiere ejecutar un comando: ${cmd}`,
      error:(who:string,text:string)=>`${who} falló: ${text}`,noFiles:(who:string)=>`${who} terminó sin crear los archivos que el plan pedía`,interrupted:"La app se cerró mientras esto trabajaba",
      done:(steps:number)=>steps===1?"1 paso":`${steps} pasos`,stopped:"Detenida por ti",discarded:"Plan descartado: no se ejecutó",superseded:"Reemplazado por un plan más nuevo: no se ejecutó",unknown:"Sin estado",
    },
    ops:{list:"ver",read:"leer",find:"buscar en",write:"escribir en",edit:"editar",createFolder:"crear la carpeta",move:"mover",delete:"borrar",restore:"restaurar",mcp:"usar la herramienta",ask:"hacer"} as Record<string,string>,
    action:{retry:"Reintentar",retryAll:"Reintentar todos",skip:"Pasar al siguiente",accept:"Continuar igual",stop:"Detener",openPlan:"Abrir el plan",openQuestion:"Responder en el chat",openApproval:"Revisar y aprobar",reviewPlan:"Revisar y aprobar"},
    actionHint:{retry:"Vuelve a ejecutar este paso con la tarea original y los resultados anteriores. No continúa la conversación del agente.",skip:"Deja este paso sin resultado y sigue con la etapa siguiente.",accept:"Da por bueno lo que entregó, aunque no creó los archivos pedidos, y sigue.",stop:"Termina la tarea: los pasos que faltan no se ejecutan."},
    actionFor:(label:string,agent:string)=>`${label}: ${agent}`,actionFailed:"No se pudo hacer.",
    viewResult:"Ver resultado",shared:(names:string[])=>`También trabaja en ${names.join(", ")}: comparten una carpeta asignada, así que podrían pisarse los archivos.`,
    when:{created:"Pedida",finished:"Terminó",updated:"Última actividad"},live:"Se actualiza sola.",mode:{live:"real",simulated:"simulado"},
    request:"Pedido original",plan:"Plan",risks:"Riesgos potenciales",riskHint:"Posibles problemas identificados durante la planificación. Es posible que nunca hayan ocurrido.",planTasks:"Lo que el plan asignaba",skipped:(reason:string)=>`no participa${reason?`: ${reason}`:""}`,
    steps:"Pasos",stage:(n:number,parallel:boolean)=>`Etapa ${n}${parallel?" (a la vez)":""}`,noSteps:"Esta tarea no llegó a empezar: no hay pasos todavía.",
    stepStatus:{pending:"Sin empezar",running:"Trabajando",waitingApproval:"Espera aprobación",done:"Hecho",failed:"Falló",skipped:"Saltado",stopped:"Detenido"} as Record<TaskStepStatus,string>,
    details:"Detalle",instruction:"Tarea que recibió",expected:"Resultado esperado",result:"Resultado",steering:"Indicaciones tuyas",error:"Error",
    attempts:(n:number)=>`${n} intentos: solo se muestra el último`,noResult:"Sin resultado.",
    files:"Archivos cambiados",noFiles:"Los agentes no cambiaron archivos en esta tarea.",
    fileSummary:(c:{total:number;created:number;edited:number;deleted:number;moved:number;folder:number})=>`${c.total} ${c.total===1?"archivo":"archivos"}${c.total?` (${[c.created&&`${c.created} ${c.created===1?"creado":"creados"}`,c.edited&&`${c.edited} ${c.edited===1?"editado":"editados"}`,c.deleted&&`${c.deleted} ${c.deleted===1?"borrado":"borrados"}`,c.moved&&`${c.moved} ${c.moved===1?"movido":"movidos"}`,c.folder&&`${c.folder} ${c.folder===1?"carpeta":"carpetas"}`].filter(Boolean).join(", ")})`:""}`,
    kind:{created:"creado",edited:"editado",deleted:"borrado",moved:"movido",folder:"carpeta"} as Record<string,string>,undone:"deshecho",stepLabel:(n:number|null)=>n===null?"sin paso":`paso ${n}`,
    filesLimit:"Solo se registran los archivos que los agentes cambiaron con las herramientas de la app: no los comandos de shell ni las herramientas MCP.",
    undoNote:"Deshacer revierte archivos, no la tarea: sigue como «Hecha». Si otra tarea editó después el mismo archivo, Deshacer te lo pregunta.",
    plansFile:"Archivo del plan",showFile:"Mostrar el archivo del plan",showChat:"Ver en el chat",chatMissing:"Ese mensaje no está en el chat que se ve ahora (abre el chat general del departamento).",
    gone:"Esta tarea ya no existe.",
    tabs:{label:"Detalle de la tarea",summary:"Resumen",changes:"Cambios",impact:"Impacto",delivery:"Entrega",acceptance:"Aceptación",execution:"Ejecución"},
    noPlanAcceptance:"Esta tarea no viene de un plan, así que no tiene criterios de aceptación.",
    notYetReviewable:"Esto se puede consultar cuando la tarea termine, se pause o se detenga.",noChangesYet:"Esta tarea todavía no tiene cambios de archivos.",
    subtasks:{title:"Subtareas",summary:(s:{total:number;done:number;failed:number;notReported:number})=>`${s.done} de ${s.total} hechas${s.failed?` · ${s.failed} ${s.failed===1?"falló":"fallaron"}`:""}${s.notReported?` · ${s.notReported} sin informar`:""}`,
      state:{pending:"Sin informar aún",done:"Hecha",failed:"Falló",notReported:"Sin informar"} as Record<SubtaskState,string>,
      note:"Solo se muestra lo que el agente informó: lo que no informó no se da por hecho.",row:(done:number,total:number)=>`${done} de ${total} subtareas informadas como hechas`},
  },
  en:{
    open:"Open the department's tasks",title:"Tasks",close:"Close tasks",refresh:"Refresh",resizePanel:"Resize tasks panel",back:"Back to the list",backBoard:"Back to the board",
    view:{label:"Tasks view",list:"Tasks",board:"Board",backlog:"Backlog",queue:"Queue",proposals:"Proposed changes"},allDepartments:"All departments",
    hint:"Review each task’s plan, steps and changed files.",
    filters:"Filter tasks",filter:{all:"All",attention:"Needs attention",running:"Running",done:"Done"} as Record<TaskFilter,string>,
    loading:"Loading…",failed:"The tasks could not be loaded.",retryLoad:"Retry",refreshFailed:"Could not refresh: showing what was loaded last.",more:"Load more",
    empty:"No tasks yet. Send a message in the general chat.",emptyFiltered:"No task matches this filter.",
    directNote:"Direct messages to one agent (@name) are not tasks: they do not appear here.",
    status:{pending:"Pending",running:"Running",pausedApproval:"Paused: approval",pausedAnswer:"Needs your answer",pausedError:"Paused: error",pausedNoFiles:"Paused: no files",pausedInterrupted:"Paused: interrupted",done:"Done",stopped:"Stopped",notRun:"Not run"} as Record<StatusKey,string>,
    reason:{
      planDraft:"Waiting for your approval of the plan",needsAnswer:(question:string)=>`Waiting for your answer: ${question}`,starting:"The plan was approved, but its flow never started",
      running:(stage:number,stages:number,who:string[])=>`${stages>1?`Stage ${stage} of ${stages}`:"Working"}${who.length?`: ${who.join(", ")}`:""}`,
      approval:(who:string,verb:string,path:string)=>`${who} wants to ${verb} ${path}`,command:(who:string,cmd:string)=>`${who} wants to run a command: ${cmd}`,
      error:(who:string,text:string)=>`${who} failed: ${text}`,noFiles:(who:string)=>`${who} finished without creating the files the plan asked for`,interrupted:"The app was closed while this ran",
      done:(steps:number)=>steps===1?"1 step":`${steps} steps`,stopped:"Stopped by you",discarded:"Plan discarded: it did not run",superseded:"Replaced by a newer plan: it did not run",unknown:"No status",
    },
    ops:{list:"list",read:"read",find:"search in",write:"write to",edit:"edit",createFolder:"create the folder",move:"move",delete:"delete",restore:"restore",mcp:"use the tool",ask:"do"} as Record<string,string>,
    action:{retry:"Retry",retryAll:"Retry all",skip:"Pass to next",accept:"Continue anyway",stop:"Stop",openPlan:"Open the plan",openQuestion:"Answer in the chat",openApproval:"Review and approve",reviewPlan:"Review and approve"},
    actionHint:{retry:"Runs this step again with the original task and the earlier results. It does not continue the agent's conversation.",skip:"Leaves this step without a result and goes on with the next stage.",accept:"Accepts what it delivered, even without the files it was asked to create, and goes on.",stop:"Ends the task: the steps that are left do not run."},
    actionFor:(label:string,agent:string)=>`${label}: ${agent}`,actionFailed:"It could not be done.",
    viewResult:"View result",shared:(names:string[])=>`Also working in ${names.join(", ")}: they share an assigned folder, so their files could overwrite each other.`,
    when:{created:"Asked",finished:"Finished",updated:"Last activity"},live:"It updates by itself.",mode:{live:"live",simulated:"simulated"},
    request:"Original request",plan:"Plan",risks:"Potential risks",riskHint:"Possible issues identified during planning. These may not have occurred.",planTasks:"What the plan assigned",skipped:(reason:string)=>`not taking part${reason?`: ${reason}`:""}`,
    steps:"Steps",stage:(n:number,parallel:boolean)=>`Stage ${n}${parallel?" (at the same time)":""}`,noSteps:"This task never started: there are no steps yet.",
    stepStatus:{pending:"Not started",running:"Working",waitingApproval:"Waiting for approval",done:"Done",failed:"Failed",skipped:"Passed over",stopped:"Stopped"} as Record<TaskStepStatus,string>,
    details:"Details",instruction:"Task it was given",expected:"Expected output",result:"Result",steering:"Your indications",error:"Error",
    attempts:(n:number)=>`${n} attempts: only the last one is shown`,noResult:"No result.",
    files:"Files changed",noFiles:"The agents did not change any file in this task.",
    fileSummary:(c:{total:number;created:number;edited:number;deleted:number;moved:number;folder:number})=>`${c.total} ${c.total===1?"file":"files"}${c.total?` (${[c.created&&`${c.created} created`,c.edited&&`${c.edited} edited`,c.deleted&&`${c.deleted} deleted`,c.moved&&`${c.moved} moved`,c.folder&&`${c.folder} ${c.folder===1?"folder":"folders"}`].filter(Boolean).join(", ")})`:""}`,
    kind:{created:"created",edited:"edited",deleted:"deleted",moved:"moved",folder:"folder"} as Record<string,string>,undone:"undone",stepLabel:(n:number|null)=>n===null?"no step":`step ${n}`,
    filesLimit:"Only the files the agents changed with the app's own tools are recorded: not shell commands or MCP tools.",
    undoNote:"Undo reverts files, not the task: it stays “Done”. If another task edited the same file afterwards, Undo asks you first.",
    plansFile:"Plan file",showFile:"Show the plan file",showChat:"Show in chat",chatMissing:"That message is not in the chat on screen (open the department's general chat).",
    gone:"This task no longer exists.",
    tabs:{label:"Task detail",summary:"Summary",changes:"Changes",impact:"Impact",delivery:"Delivery",acceptance:"Acceptance",execution:"Execution"},
    noPlanAcceptance:"This task does not come from a plan, so it has no acceptance criteria.",
    notYetReviewable:"This can be checked once the task finishes, pauses or is stopped.",noChangesYet:"This task has no file changes yet.",
    subtasks:{title:"Subtasks",summary:(s:{total:number;done:number;failed:number;notReported:number})=>`${s.done} of ${s.total} done${s.failed?` · ${s.failed} failed`:""}${s.notReported?` · ${s.notReported} not reported`:""}`,
      state:{pending:"Not reported yet",done:"Done",failed:"Failed",notReported:"Not reported"} as Record<SubtaskState,string>,
      note:"Only what the agent reported is shown: anything it did not report is never assumed done.",row:(done:number,total:number)=>`${done} of ${total} subtasks reported done`},
  },
};
type Copy=typeof copy.es;
const POLL_MS=3000;
const ICONS:Record<StatusKey,string>={pending:"○",running:"◐",pausedApproval:"⏸",pausedAnswer:"?",pausedError:"⏸",pausedNoFiles:"⏸",pausedInterrupted:"⏸",done:"✓",stopped:"■",notRun:"–"};
const errorOf=(error:unknown)=>String(error instanceof Error?error.message:error).replace(/^Error:\s*/,"").trim();

/** Label for the sidebar button. */
export const tasksLabel=(language:Language)=>copy[language].open;
const Icon=({d}:{d:string})=><svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d={d}/></svg>;
/** The button under the explorer's and the bug report's: a checklist. `attention` puts a dot on it (a plan to approve, a pause). */
export function TasksToggle({language,open,attention,disabled,onClick,buttonRef}:{language:Language;open:boolean;attention:boolean;disabled:boolean;onClick:()=>void;buttonRef:React.RefObject<HTMLButtonElement|null>}){
  const c=copy[language];
  return <button ref={buttonRef} data-tour="tasks-toggle" className="sidebar-toggle tasks-toggle" type="button" aria-label={c.open} title={c.open} aria-expanded={open} aria-controls="tasks-drawer" disabled={disabled} onClick={onClick}>
    <svg aria-hidden="true" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d="M9 6h11M9 12h11M9 18h11"/><path d="m3.5 6 1.2 1.2L6.8 5M3.5 12l1.2 1.2L6.8 11M3.5 18l1.2 1.2L6.8 17"/></svg>
    {attention&&<span className="tasks-toggle-dot" role="img" aria-label={language==="es"?"Hay tareas que te necesitan":"Some tasks need you"}/>}
  </button>;
}

function reasonText(task:TaskItem,c:Copy,language:Language):string{
  const first=task.paused[0];
  switch(task.reason){
    case "running":return c.reason.running(task.currentStage??1,task.stages,task.working);
    case "approval":{const w=task.waiting[0];return w?w.command?c.reason.command(w.agentName,shortCommand(w.command)):c.reason.approval(w.agentName,c.ops[w.op]??w.op,shortPath(w.path)):c.status.pausedApproval}
    case "needsAnswer":return c.reason.needsAnswer(task.question??"");
    case "error":return c.reason.error(first?.agentName??"",errorText(first?.error??task.detail??"",language));
    case "noFiles":return c.reason.noFiles(first?.agentName??"");
    case "interrupted":return c.reason.interrupted;
    case "done":return c.reason.done(task.stepsTotal);
    default:{const text=(c.reason as Record<string,unknown>)[task.reason];return typeof text==="string"?text:c.reason.unknown}
  }
}
const errorText=(error:string,language:Language)=>error?flowErrorText(error,language):"";

function StatusChip({task,c}:{task:Pick<TaskItem,"status"|"pause">;c:Copy}){
  const key=statusKey(task);
  return <span className={`tk-chip is-${key}`}><span aria-hidden="true">{ICONS[key]}</span> {c.status[key]}</span>;
}

type Run=(command:"stop"|StepAction,flowId:string,position?:number)=>void;
/** The actions that continue a task, from what the engine says it accepts. */
function TaskActions({task,c,busy,onRun,onOpenPlan,onOpenQuestion,onOpenApproval,planLabel,hidePlan}:{task:TaskItem;c:Copy;busy:boolean;onRun:Run;onOpenPlan:()=>void;onOpenQuestion:()=>void;onOpenApproval:()=>void;
  /** The plan button reads differently where it leads to the review (another department), and is not needed where the plan's own actions are right there. */
  planLabel?:string;hidePlan?:boolean}){
  const flowId=task.flowId;
  const many=task.paused.length>1;
  const stepButtons=task.paused.map(step=>step.actions.filter(a=>task.actions.includes(a)).map(action=>
    <button key={`${step.position}-${action}`} type="button" className="alt compact" disabled={busy||!flowId} title={c.actionHint[action]} aria-label={c.actionFor(c.action[action],step.agentName)} onClick={()=>flowId&&onRun(action,flowId,step.position)}>{c.action[action]}{many?` · ${step.agentName}`:""}</button>));
  const buttons=[
    task.actions.includes("openPlan")&&!hidePlan&&<button key="plan" type="button" className="compact" onClick={onOpenPlan}>{planLabel??c.action.openPlan}</button>,
    task.actions.includes("openQuestion")&&<button key="question" type="button" className="compact" onClick={onOpenQuestion}>{c.action.openQuestion}</button>,
    task.actions.includes("openApproval")&&<button key="approval" type="button" className="compact" onClick={onOpenApproval}>{c.action.openApproval}</button>,
    many&&flowId&&<button key="retry-all" type="button" className="alt compact" disabled={busy} title={c.actionHint.retry} onClick={()=>onRun("retry",flowId)}>{c.action.retryAll}</button>,
    ...stepButtons.flat(),
    task.actions.includes("stop")&&flowId&&<button key="stop" type="button" className="alt compact tk-stop" disabled={busy} title={c.actionHint.stop} onClick={()=>onRun("stop",flowId)}>{c.action.stop}</button>,
  ].filter(Boolean);
  return buttons.length?<div className="tk-actions" role="group" aria-label={task.title}>{buttons}</div>:null;
}

/** Tasks of the department, one page at a time (newest first), refreshed while the drawer is open. */
function useTaskList(departmentId:string,open:boolean,filter:TaskFilter){
  const [state,setState]=useState<{items:TaskItem[];total:number;hasMore:boolean;status:"loading"|"ready"|"error";error:string;stale:boolean}>({items:[],total:0,hasMore:false,status:"loading",error:"",stale:false});
  const generation=useRef(0);
  const items=useRef<TaskItem[]>([]);items.current=state.items;
  // A new filter or department starts over; an answer for an older one is dropped.
  const reset=useCallback(()=>{
    const mine=++generation.current;
    setState({items:[],total:0,hasMore:false,status:"loading",error:"",stale:false});
    listTasks(departmentId,filter,0,PAGE_SIZE).then(page=>{if(mine===generation.current)setState({items:page.items,total:page.total,hasMore:page.hasMore,status:"ready",error:"",stale:false})})
      .catch(error=>{if(mine===generation.current)setState(s=>({...s,status:"error",error:errorOf(error)}))});
  },[departmentId,filter]);
  const refresh=useCallback(()=>{
    const mine=generation.current;
    listTasks(departmentId,filter,0,PAGE_SIZE).then(page=>{if(mine===generation.current)setState(s=>({items:mergeFirstPage(s.items,page.items),total:page.total,hasMore:s.items.length>page.items.length?s.hasMore:page.hasMore,status:"ready",error:"",stale:false}))})
      .catch(()=>{if(mine===generation.current)setState(s=>s.status==="ready"?{...s,stale:true}:s)});
  },[departmentId,filter]);
  const more=useCallback(()=>{
    const mine=generation.current;
    listTasks(departmentId,filter,items.current.length,PAGE_SIZE).then(page=>{if(mine===generation.current)setState(s=>({...s,items:appendPage(s.items,page.items),total:page.total,hasMore:page.hasMore,stale:false}))})
      .catch(()=>{if(mine===generation.current)setState(s=>({...s,stale:true}))});
  },[departmentId,filter]);
  useEffect(()=>{if(open)reset()},[open,reset]);
  useEffect(()=>{
    if(!open)return;
    const timer=window.setInterval(()=>{if(backgroundPollAllowed()&&document.visibilityState==="visible")refresh()},POLL_MS);
    return()=>window.clearInterval(timer);
  },[open,refresh]);
  return {...state,refresh,more,reset};
}

/** One task with its steps in full; refreshed while it can still change. */
function useTaskDetail(departmentId:string,id:string,open:boolean){
  const [state,setState]=useState<{detail:TaskDetail|null;status:"loading"|"ready"|"gone"|"error";error:string}>({detail:null,status:"loading",error:""});
  const generation=useRef(0);
  const live=useRef(true);
  const load=useCallback((first:boolean)=>{
    const mine=first?++generation.current:generation.current;
    if(first)setState({detail:null,status:"loading",error:""});
    taskDetail(departmentId,id).then(detail=>{if(mine!==generation.current)return;live.current=isLive(detail.task);setState({detail,status:"ready",error:""})})
      .catch(error=>{if(mine!==generation.current)return;const text=errorOf(error);setState(s=>text==="task.notFound"?{detail:null,status:"gone",error:text}:s.detail?{...s,error:text}:{detail:null,status:"error",error:text})});
  },[departmentId,id]);
  useEffect(()=>{live.current=true;if(open)load(true)},[open,load]);
  useEffect(()=>{
    if(!open)return;
    const timer=window.setInterval(()=>{if(live.current&&backgroundPollAllowed()&&document.visibilityState==="visible")load(false)},POLL_MS);
    return()=>window.clearInterval(timer);
  },[open,load]);
  return {...state,refresh:()=>load(false),reload:()=>load(true)};
}

const timeOf=(task:TaskItem)=>parseEngineTime(task.finishedAt)??parseEngineTime(task.updatedAt)??parseEngineTime(task.createdAt);

function Row({task,c,language,now,busy,onOpen,onRun,onOpenPlan,onOpenQuestion,onOpenApproval}:{task:TaskItem;c:Copy;language:Language;now:number;busy:boolean;onOpen:()=>void;onRun:Run;onOpenPlan:()=>void;onOpenQuestion:()=>void;onOpenApproval:()=>void}){
  const key=statusKey(task);
  const progress=task.stepsTotal>0&&task.status!=="notRun"?(language==="es"?`${task.stepsDone} de ${task.stepsTotal} pasos`:`${task.stepsDone} of ${task.stepsTotal} steps`):"";
  const reason=reasonText(task,c,language);
  return <li className={`tk-row is-${key}`}>
    <button type="button" className="tk-row-main" onClick={onOpen} aria-label={`${task.title}. ${c.status[key]}. ${reason}`}>
      <span className="tk-row-top"><StatusChip task={task} c={c}/><span className="tk-time">{relativeTime(timeOf(task),now,language)}</span></span>
      <span className="tk-title">{task.title}</span>
      <span className="tk-reason">{reason}{progress&&task.status!=="done"?` · ${progress}`:""}{task.subtasksTotal>0&&task.status!=="notRun"?` · ${c.subtasks.row(task.subtasksDone,task.subtasksTotal)}`:""}</span>
    </button>
    {task.alsoRunningIn.length>0&&<p className="tk-warn" role="note">{c.shared(task.alsoRunningIn)}</p>}
    {task.status!=="done"&&<TaskActions task={task} c={c} busy={busy} onRun={onRun} onOpenPlan={onOpenPlan} onOpenQuestion={onOpenQuestion} onOpenApproval={onOpenApproval}/>}
  </li>;
}

const SUBTASK_ICONS:Record<SubtaskState,string>={pending:"○",done:"✓",failed:"✕",notReported:"–"};
/** The checklist of a step, folded by default with the counts in its summary. Every state has an icon AND a word. */
function SubtaskList({subtasks,c}:{subtasks:TaskStep["subtasks"];c:Copy}){
  const counts=subtaskSummary(subtasks);
  return <details className="tk-subtasks"><summary>{c.subtasks.title} · {c.subtasks.summary(counts)}</summary>
    <ol>{subtasks.map(s=><li key={s.id} className={`tk-subtask is-${s.state}`}><span className="tk-subtask-icon" aria-hidden="true">{SUBTASK_ICONS[s.state]}</span>
      <span className="tk-subtask-text">{s.text}{s.note&&<small> — {s.note}</small>}</span><small className="tk-subtask-state">{c.subtasks.state[s.state]}</small></li>)}</ol>
    <small className="tk-note">{c.subtasks.note}</small>
  </details>;
}

function StepCard({step,c,language,now}:{step:TaskStep;c:Copy;language:Language;now:number}){
  const took=durationMs(step.startedAt,step.finishedAt);
  const running=step.status==="running"||step.status==="waitingApproval";
  const startedAt=parseEngineTime(step.startedAt);
  const summary=step.summary||firstLine(step.result);
  return <li className={`tk-step is-${step.status}`}>
    <div className="tk-step-head"><b>{step.agentName}</b><small>{step.runtime==="ollama"?providerLabel(step):step.provider}{step.model?` · ${modelDisplay(step.model)}`:""}{step.effort?` · ${step.effort}`:""}</small>
      <span className="tk-step-state">{c.stepStatus[step.status]}{took!==null?` · ${formatDuration(took)}`:running&&startedAt!==null?` · ${formatDuration(Math.max(0,now-startedAt))}`:""}</span></div>
    {step.error&&step.status==="failed"&&<p className="tk-error" role="note">{errorText(step.error,language)}</p>}
    {summary&&<p className="tk-step-summary">{summary}</p>}
    {step.run&&<RunDetails run={step.run} language={language}/>}
    {step.subtasks.length>0&&<SubtaskList subtasks={step.subtasks} c={c}/>}
    <details className="tk-step-more"><summary>{c.details}</summary>
      {step.task&&<><h4>{c.instruction}</h4><p className="tk-text">{step.task.task}</p>{step.task.expectedOutput&&<><h4>{c.expected}</h4><p className="tk-text">{step.task.expectedOutput}</p></>}</>}
      {step.steering&&<><h4>{c.steering}</h4><p className="tk-text">{step.steering}</p></>}
      <h4>{c.result}</h4>{step.result?<pre className="tk-result" tabIndex={0}>{step.result}</pre>:<p className="tk-text">{c.noResult}</p>}
      {step.error&&step.status!=="failed"&&<p className="tk-error">{c.error}: {errorText(step.error,language)}</p>}
      {step.attempts>1&&<p className="tk-note">{c.attempts(step.attempts)}</p>}
    </details>
  </li>;
}

function FilesChanged({selected,onSelect,files,steps,c,departmentId,flowId,language}:{selected?:string;onSelect:(id:string)=>void;files:FileChange[];steps:TaskStep[];c:Copy;departmentId:string;flowId:string|null;language:Language}){
  const total=fileCounts(files);
  const names=new Map(steps.map(s=>[s.position,s.agentName]));
  const order=[...new Set(files.map(f=>f.step))].sort((a,b)=>(a??1e9)-(b??1e9));
  return <section className="tk-section" aria-labelledby="tk-files">
    <h3 id="tk-files">{c.files}</h3>
    {files.length===0?<p className="tk-note">{c.noFiles}</p>:<>
      <p className="tk-text"><b>{c.fileSummary(total)}</b></p>
      {order.map(step=>{const mine=files.filter(f=>f.step===step);return <div key={String(step)} className="tk-file-group">
        <h4>{step!==null&&names.get(step)?`${names.get(step)} · `:""}{c.stepLabel(step)} · {c.fileSummary(fileCounts(files,step??undefined))}</h4>
        <ul className="tk-files">{mine.map(f=><li key={f.entryId} className={f.undone?"is-undone":""}><button type="button" className={taskDetailStyles.file} aria-pressed={selected===f.entryId} onClick={()=>onSelect(f.entryId)}><span className="tk-kind">{c.kind[f.kind]}</span> <code title={f.to?`${f.path} → ${f.to}`:f.path}>{shortPath(f.to??f.path)}</code>{f.undone&&<small> · {c.undone}</small>}</button></li>)}</ul>
      </div>})}
    </>}
    {flowId&&files.length>0&&<div className="tk-undo"><UndoButton departmentId={departmentId} scope={{kind:"flow",flowId}} language={language}/><p className="tk-note">{c.undoNote}</p></div>}
    <p className="tk-note">{c.filesLimit}</p>
  </section>;
}

/** What a drafted plan needs to act from here: the plan's own card (rendered by the app, over the department's flow state), and what to do after. */
type PlanHooks={onChanged:()=>void;onAskChanges:()=>void};
type RenderPlan=(planId:string,hooks:PlanHooks)=>React.ReactNode;
function Detail({departmentId,id,open,c,language,now,busy,onRun,onBack,onOpenPlan,onOpenQuestion,onOpenApproval,onShowChat,setNote,renderPlan,onReview,onPlanChanged,onAskChanges,onRequestCorrection}:{departmentId:string;id:string;open:boolean;c:Copy;language:Language;now:number;busy:boolean;onRun:Run;onBack:()=>void;onOpenPlan:()=>void;onOpenQuestion:()=>void;onOpenApproval:()=>void;onShowChat:(flowId:string)=>void;setNote:(text:string)=>void;
  /** Only for a task of the department on screen: the plan's actions need that department's flow state. Another one's plan is read only here. */
  renderPlan?:RenderPlan;
  /** "Review and approve" of another department's draft: switches to it and opens this task there. */
  onReview:()=>void;onPlanChanged:()=>void;onAskChanges:()=>void;
  /** Puts a ready-made correction request in the chat's message box (the user reviews and sends it). */
  onRequestCorrection:(text:string)=>void}){
  const {detail,status,error,refresh}=useTaskDetail(departmentId,id,open);
  const head=useRef<HTMLHeadingElement>(null);
  useEffect(()=>{head.current?.focus()},[status==="ready"]);
  // Kept here, not in the tabs: the choice survives the detail's own refreshes, and every panel stays mounted with what it loaded.
  const [tab,setTab]=useState<TaskTab>("summary");
  const [entry,setEntry]=useState<string>();
  const focusTab=useRef<((tab:TaskTab)=>void)|null>(null);
  const run:Run=(command,flowId,position)=>{onRun(command,flowId,position);window.setTimeout(refresh,600)};
  if(status==="loading")return <p className="tk-note" role="status">{c.loading}</p>;
  if(status==="gone")return <div className="tk-state"><p role="alert">{c.gone}</p><button type="button" className="alt compact" onClick={onBack}>{c.back}</button></div>;
  if(status==="error"||!detail)return <div className="tk-state"><p role="alert" className="tk-error">{c.failed}</p><button type="button" className="alt compact" onClick={refresh}>{c.retryLoad}</button></div>;
  const task=detail.task;
  const readable=(f:FileChange)=>!f.undone&&f.kind!=="folder"&&f.kind!=="deleted";
  const selected=detail.files.find(f=>f.entryId===entry)??detail.files.find(readable)??detail.files[0];
  const stages=groupStages(detail.steps);
  const planFile=detail.plan?.file;
  const draft=isPlanDraft(task);
  // The same plan card as the chat's (same state, same engine calls), so approving, editing, asking and discarding behave identically.
  const card=draft&&renderPlan&&task.planId?renderPlan(task.planId,{onChanged:()=>{onPlanChanged();refresh()},onAskChanges}):null;
  const risks=detail.plan?.risks??[];
  return <div className="tk-detail">
    <TaskTabs label={c.tabs.label} active={tab} onChange={setTab} focusRef={focusTab}
      header={<div className={taskDetailStyles.header} data-long-title={task.title.length>180||undefined}>
        <div className={taskDetailStyles.titleRow}><h3 ref={head} tabIndex={-1} className={taskDetailStyles.title}>{task.title}</h3><StatusChip task={task} c={c}/></div>
        <div className={taskDetailStyles.meta}><span>{reasonText(task,c,language)}</span><span>· {c.when.created}: {relativeTime(parseEngineTime(task.createdAt),now,language)}{task.finishedAt?` · ${c.when.finished}: ${relativeTime(parseEngineTime(task.finishedAt),now,language)}`:` · ${c.when.updated}: ${relativeTime(parseEngineTime(task.updatedAt),now,language)}`} · {c.mode[task.mode]}{isLive(task)?` · ${c.live}`:""}</span></div>
        {error&&<p className="tk-note tk-error" role="alert">{c.refreshFailed}</p>}
        {task.alsoRunningIn.length>0&&<p className="tk-warn" role="note">{c.shared(task.alsoRunningIn)}</p>}
        <TaskActions task={task} c={c} busy={busy} onRun={run} onOpenPlan={draft&&!renderPlan?onReview:onOpenPlan} onOpenQuestion={onOpenQuestion} onOpenApproval={onOpenApproval} hidePlan={!!card} planLabel={draft&&!renderPlan?c.action.reviewPlan:undefined}/>
      </div>}
      tabs={[
        {id:"summary",label:c.tabs.summary},
        {id:"changes",label:c.tabs.changes,badge:detail.files.length?String(detail.files.length):undefined},
        {id:"impact",label:c.tabs.impact},
        ...((detail.gitContext?.projectId||detail.gitContext?.worktreeId)?[{id:"delivery" as const,label:c.tabs.delivery}]:[]),
        {id:"acceptance",label:c.tabs.acceptance,badge:detail.plan?.criteria?.length?String(detail.plan.criteria.length):undefined},
        {id:"execution",label:c.tabs.execution,badge:detail.steps.length?String(detail.steps.length):undefined},
      ]}
      panels={{
        summary:<>
          <TaskReview detail={detail} language={language} onOpenTab={next=>{setTab(next);window.requestAnimationFrame(()=>focusTab.current?.(next))}}/>
          {risks.length>0&&<details open className={taskDetailStyles.risks}>
            <summary><svg aria-hidden="true" viewBox="0 0 24 24" width="19" height="19" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"><path d="M12 3 2 21h20L12 3Z M12 9v5 M12 17h.01"/></svg>{c.risks} <span>{risks.length}</span></summary>
            <p>{c.riskHint}</p>
            <ul>{risks.map((risk,i)=><li key={i}>{risk}</li>)}</ul>
          </details>}
          <section className="tk-section" aria-labelledby="tk-request"><h3 id="tk-request">{c.request}</h3><p className="tk-text tk-quote">{detail.request}</p></section>
          {card?<section className="tk-section tk-plan-actions" aria-labelledby="tk-plan"><h3 id="tk-plan">{c.plan}</h3>{card}</section>
          :detail.plan&&!detail.plan.direct&&<section className="tk-section" aria-labelledby="tk-plan"><h3 id="tk-plan">{c.plan}</h3>
            <p className="tk-text"><b>{detail.plan.goal}</b></p>{detail.plan.summary&&<p className="tk-text">{detail.plan.summary}</p>}
            {detail.steps.length===0&&<><h4>{c.planTasks}</h4><ul className="tk-planned">{detail.plan.tasks.map(t=><li key={t.agentId}><b>{t.agentName}</b>: {t.skip?c.skipped(t.skipReason??""):t.task}</li>)}</ul></>}
          </section>}
        </>,
        changes:<Gutter><div className={taskDetailStyles.changes}><div className={taskDetailStyles.split}>
          {task.flowId?<FilesChanged selected={selected?.entryId} onSelect={setEntry} files={detail.files} steps={detail.steps} c={c} departmentId={departmentId} flowId={task.flowId} language={language}/>:<p className="tk-note">{c.noChangesYet}</p>}
          {selected&&task.flowId&&<div key={selected.entryId}>
            {open&&tab==="changes"&&(readable(selected)?<TaskFile departmentId={task.departmentId} taskId={task.id} path={selected.to??selected.path} es={language==="es"}/>:<p>{selected.undone?c.undone:c.kind[selected.kind]} · {shortPath(selected.path)}</p>)}
            {reviewable(detail)&&<TaskEvidence part="changes" departmentId={task.departmentId} flowId={task.flowId} files={[selected]} language={language}/>}
          </div>}
        </div></div></Gutter>,
        impact:<Gutter>{reviewable(detail)?<TaskImpact active={open&&tab==="impact"} key={task.departmentId+":"+task.id} departmentId={task.departmentId} taskId={task.id} planId={task.planId} flowId={task.flowId} files={detail.files} language={language} onOpenTab={next=>{setTab(next);window.requestAnimationFrame(()=>focusTab.current?.(next))}}/>:<p className="tk-note">{c.notYetReviewable}</p>}</Gutter>,
        delivery:<Gutter><TaskDelivery context={detail.gitContext} files={detail.files} language={language} onChanges={()=>{setTab("changes");focusTab.current?.("changes")}}/>
          <DeliveryReview key={departmentId+":"+task.id} department={departmentId} task={task.id} done={task.status==="done"} language={language} initialTitle={task.title}/></Gutter>,
        acceptance:<Gutter>{task.planId?<TaskAcceptance active={open&&tab==="acceptance"} key={task.departmentId+":"+task.id} departmentId={task.departmentId} taskId={task.id} taskTitle={task.title} language={language} onRequestCorrection={onRequestCorrection}/>:<p className="tk-note">{c.noPlanAcceptance}</p>}</Gutter>,
        execution:<>
          <section className="tk-section" aria-labelledby="tk-steps"><h3 id="tk-steps">{c.steps}</h3>
            {stages.length===0?<p className="tk-note">{c.noSteps}</p>:stages.map(group=><div key={group.stage} className="tk-stage">
              <h4>{c.stage(group.stage,group.steps.length>1)}</h4>
              <ul className={"tk-steps"+(group.steps.length>1?" is-parallel":"")}>{group.steps.map(step=><StepCard key={step.position} step={step} c={c} language={language} now={now}/>)}</ul>
            </div>)}
          </section>
          {reviewable(detail)&&task.flowId&&<Gutter><TaskEvidence part="commands" key={task.departmentId+":"+task.flowId} departmentId={task.departmentId} flowId={task.flowId} files={detail.files} language={language}/></Gutter>}
        </>,
      }}/>
    <footer className={"tk-footer "+taskDetailStyles.footer}>
      {tab==="impact"&&<><button type="button" className="alt" onClick={onBack}><Icon d="M20 12H4m7-7-7 7 7 7"/>{language==="es"?"Volver a tareas":"Back to tasks"}</button><button type="button" className={taskDetailStyles.review} onClick={()=>{setTab("changes");focusTab.current?.("changes")}}><Icon d="M5 12l4 4L19 6"/>{language==="es"?"Revisar cambios":"Review changes"}</button></>}
      {task.flowId&&<button type="button" className="alt compact" onClick={()=>onShowChat(task.flowId!)}>{c.showChat}</button>}
      {planFile&&<button type="button" className="alt compact" title={`plans/${planFile}`} onClick={()=>{setNote("");openReference(departmentId,`plans/${planFile}`).catch(e=>setNote(errorText(errorOf(e),language)||c.actionFailed))}}>{c.showFile}</button>}
      <p className="tk-note">{c.directNote}</p>
    </footer>
  </div>;
}

/** Sidebar with the department's task history. Mount with key={departmentId}; it keeps its state while closed.
 *  `onChanged` runs after an action so the flow state and the status of all departments refresh at once. */
export function TasksDrawer({departmentId,departmentName,language,open,onClose,returnFocus,onChanged,onOpenPlan,onOpenQuestion,onOpenApproval,onAskChanges,renderPlan,proposalCount=0,inboxPending,coordinatorOn,coordinatorBusy,departmentLabel,onReveal,initialView,initialTaskId,tourBoard,onRequestCorrection}:{departmentId:string;departmentName:string;language:Language;open:boolean;onClose:()=>void;returnFocus:React.RefObject<HTMLElement|null>;onChanged:()=>void;onOpenPlan:()=>void;
  /** Shows the question the coordinator waits for, in the chat of the department on screen. */
  onOpenQuestion:()=>void;onOpenApproval:()=>void;
  /** Closes the drawer and puts the cursor in the chat's message box: changes to a plan are asked there, to the coordinator. */
  onAskChanges:()=>void;
  /** A correction request prepared from an acceptance criterion: the app closes the drawer and puts it in the chat's message box for the user to send. */
  onRequestCorrection:(text:string)=>void;
  /** The plan card of a drafted plan of THIS department (null when its state is not loaded): the one the chat shows, so the Tasks never copies the plan's logic. */
  renderPlan:(planId:string,hooks:PlanHooks)=>React.ReactNode;
  /** Display name of any department (the board shows them all). */
  departmentLabel:(id:string)=>string;
  /** For a card of ANOTHER department: switch to it, then show its plan card, its question, its approval, its Inbox or the chat message of a flow. */
  onReveal:(departmentId:string,target:"plan"|"question"|"approval"|"inbox"|{flowId:string}|{task:string})=>void;
  /** One-off view to open in (after a switch to see another department's Inbox); the saved choice is not changed. */
  proposalCount?:number;
  initialView?:TasksView;
  /** One-off task detail to open in (after a switch from "Review and approve" on another department's card). */
  initialTaskId?:string;
  /** Temporarily show the Board during the intro tour without overwriting the user's saved view. */
  tourBoard?:boolean;
  /** Items waiting in this department's Inbox (from other tools), and the coordinator's state: accepting needs it on and idle. */
  inboxPending:number;coordinatorOn:boolean;coordinatorBusy:boolean}){
  const c=copy[language];
  const panelRef=useRef<HTMLElement|null>(null);
  const [filter,setFilter]=useState<TaskFilter>("all");
  const [selected,setSelected]=useState<{id:string;departmentId:string}|null>(()=>initialTaskId?{id:initialTaskId,departmentId}:null);
  const [view,setViewState]=useState<TasksView>(()=>initialView??loadView(typeof localStorage==="undefined"?null:localStorage));
  const viewBeforeTour=useRef<TasksView|null>(null);
  const selectedBeforeTour=useRef<typeof selected>(null);
  useEffect(()=>{if(tourBoard){if(viewBeforeTour.current===null){viewBeforeTour.current=view;selectedBeforeTour.current=selected}setSelected(null);setViewState("board")}else if(viewBeforeTour.current!==null){setViewState(viewBeforeTour.current);setSelected(selectedBeforeTour.current);viewBeforeTour.current=null;selectedBeforeTour.current=null}},[tourBoard]);
  /** The user's own choice is saved; a view opened for them (the Inbox after a switch) is not. */
  const chooseView=(next:TasksView)=>{setViewState(next);saveView(typeof localStorage==="undefined"?null:localStorage,next)};
  const [draftId,setDraftId]=useState<string|null>(null);
  const [refreshSignal,setRefreshSignal]=useState(0);
  const counts=useQueueCounts(departmentId,open);
  const draftBadge=counts?counts.backlog.draft:0;
  const queueBadge=counts?counts.queue.pending+counts.queue.running:0;
  const [busy,setBusy]=useState(false);
  const [note,setNote]=useState("");
  const [now,setNow]=useState(()=>Date.now());
  // The list only reads while it is the view on screen (the board reads on its own).
  const list=useTaskList(departmentId,open&&view==="list",filter);
  const alive=useRef(true);
  const title=useRef<HTMLHeadingElement>(null);
  useEffect(()=>{alive.current=true;return()=>{alive.current=false}},[]);
  useEffect(()=>{if(!open)return;setNow(Date.now());const timer=window.setInterval(()=>setNow(Date.now()),30000);return()=>window.clearInterval(timer)},[open]);
  useEffect(()=>{if(open)title.current?.focus()},[open]);
  useEffect(()=>{
    if(!open)return;
    const key=(event:KeyboardEvent)=>{
      if(event.key!=="Escape"||event.defaultPrevented||document.querySelector("dialog[open]"))return;
      const target=event.target as HTMLElement|null;
      if(target&&target.closest("input,textarea,select,[contenteditable=true]"))return;
      if(selected){setSelected(null);return}
      onClose();returnFocus.current?.focus();
    };
    document.addEventListener("keydown",key);
    return()=>document.removeEventListener("keydown",key);
  },[open,onClose,returnFocus,selected]);

  /** The existing flow commands. Their errors are the engine's own codes, worded by the flow panel's texts. */
  const run:Run=useCallback((command,flowId,position)=>{
    setBusy(true);setNote("");
    flowCommand(command,flowId,position).then(()=>{onChanged()}).catch(e=>{if(alive.current)setNote(errorText(errorOf(e),language)||c.actionFailed)})
      .finally(()=>{if(alive.current){setBusy(false);list.refresh();setRefreshSignal(n=>n+1)}});
  },[onChanged,language,c.actionFailed,list.refresh]);
  function showChat(flowId:string,department=departmentId){
    if(department!==departmentId){onReveal(department,{flowId});return}
    const message=document.querySelector<HTMLElement>(`.chat-message[data-flow="${CSS.escape(flowId)}"]`);
    if(!message){setNote(c.chatMissing);return}
    setNote("");onClose();
    window.setTimeout(()=>{message.scrollIntoView({block:"center"});message.tabIndex=-1;message.focus({preventScroll:true})},60);
  }
  const back=()=>{setSelected(null);setNote("")};
  const board=view==="board";
  /** A plan or approval card lives in its department's chat: another department's is shown after switching to it. */
  const reveal=(department:string,target:"plan"|"question"|"approval")=>{
    if(department!==departmentId){onReveal(department,target);return}
    if(target==="plan")onOpenPlan();else if(target==="question")onOpenQuestion();else onOpenApproval();
  };
  /** "Review and approve": a drafted plan is reviewed in the task's own detail, in its own department (switching to it first). */
  const review=(item:{id:string;departmentId:string})=>{
    if(item.departmentId!==departmentId){onReveal(item.departmentId,{task:item.id});return}
    setNote("");setSelected({id:item.id,departmentId});
  };
  /** After approving, saving edits or discarding from a plan card: the flow, the board and the list read again at once. */
  const planChanged=useCallback(()=>{onChanged();list.refresh();setRefreshSignal(n=>n+1)},[onChanged,list.refresh]);
  const askChanges=()=>{setNote("");onAskChanges()};
  const openInbox=(card:InboxCard)=>{
    // The Inbox (with the full text, its origin and the mode to accept in) is part of the list view of its department.
    if(card.departmentId!==departmentId){onReveal(card.departmentId,"inbox");return}
    setViewState("list");setNote("");
  };
  return <aside ref={panelRef} id="tasks-drawer" className={"tk-drawer"+(open?" is-open":"")+(board?" is-board":"")+(view==="backlog"&&!selected?" is-board "+backlogStyles.drawerWide:"")+(selected?" "+taskDetailStyles.workspace:"")} aria-label={c.title} aria-hidden={!open} hidden={!open}>
    <header className="tk-header">
      {selected&&<button type="button" className="tk-icon-button" aria-label={board?c.backBoard:c.back} title={board?c.backBoard:c.back} onClick={back}><Icon d="M15 5l-7 7 7 7"/></button>}
      <div className="tk-heading"><h2 ref={title} tabIndex={-1}>{c.title}</h2><small title={board&&!selected?c.allDepartments:departmentLabel(selected?.departmentId??departmentId)||departmentName}>{board&&!selected?c.allDepartments:departmentLabel(selected?.departmentId??departmentId)||departmentName}</small></div>
      <button type="button" className="tk-icon-button" aria-label={c.refresh} title={c.refresh} onClick={()=>{list.reset();setRefreshSignal(n=>n+1)}}><Icon d="M20 11a8 8 0 1 0-2.3 5.7M20 5v6h-6"/></button>
      <button type="button" className="tk-icon-button" aria-label={c.close} title={c.close} onClick={()=>{onClose();returnFocus.current?.focus()}}><Icon d="M6 6l12 12M18 6L6 18"/></button>
    </header>
    {!selected&&<div className="tk-view" role="group" aria-label={c.view.label}>{(["list","board","backlog","queue","proposals"] as const).map(v=><button key={v} type="button" data-tour={v==="board"?"tasks-board":undefined} className={"tk-view-button"+(view===v?" is-on":"")} aria-pressed={view===v} onClick={()=>chooseView(v)}><Icon d={v==="proposals"?"M5 4h14v16H5zM8 9h8M8 14h5":v==="list"?"M4 6h1M9 6h11M4 12h1M9 12h11M4 18h1M9 18h11":v==="backlog"?"M5 3h14v18H5zM8 8h8M8 12h8M8 16h4":v==="queue"?"M4 6h16M4 12h16M4 18h9M17 15l4 3-4 3z":"M3 4h5v16H3zM10 4h5v10h-5zM17 4h4v13h-4z"}/>{c.view[v]}{v==="proposals"&&view!==v&&proposalCount>0&&<span className="ib-count">{proposalCount}</span>}{v==="backlog"&&draftBadge>0&&<span className="ib-count">{draftBadge}</span>}{v==="queue"&&queueBadge>0&&<span className="ib-count">{queueBadge}{counts?.paused?" ⏸":""}</span>}</button>)}</div>}
    {note&&<p className="tk-note tk-error" role="alert">{note}</p>}
    <div className="tk-body">
      {selected?<Detail key={`${selected.departmentId}/${selected.id}`} departmentId={selected.departmentId} id={selected.id} open={open} c={c} language={language} now={now} busy={busy} onRun={run} onBack={back} onOpenPlan={()=>reveal(selected.departmentId,"plan")} onOpenQuestion={()=>reveal(selected.departmentId,"question")} onOpenApproval={()=>reveal(selected.departmentId,"approval")} onShowChat={flowId=>showChat(flowId,selected.departmentId)} setNote={setNote} renderPlan={open&&selected.departmentId===departmentId?renderPlan:undefined} onReview={()=>review(selected)} onPlanChanged={planChanged} onAskChanges={askChanges} onRequestCorrection={onRequestCorrection}/>:view==="proposals"?<Proposals key={departmentId} departmentId={departmentId} language={language} open={open} pending={proposalCount} refreshSignal={refreshSignal} onApplied={onChanged}/>:view==="backlog"?<Backlog key={departmentId} departmentId={departmentId} language={language} open={open} coordinatorOn={coordinatorOn} selectedId={draftId} onSelect={setDraftId} onOpenQueue={()=>chooseView("queue")} onChanged={()=>{void counts?.refresh();onChanged()}}/>:view==="queue"?<Queue key={departmentId} departmentId={departmentId} departmentName={departmentLabel(departmentId)||departmentName} language={language} open={open} onOpenTask={id=>{setNote("");setSelected({id,departmentId})}} onOpenPlan={onOpenPlan} onOpenQuestion={onOpenQuestion} onOpenBacklog={()=>chooseView("backlog")} onChanged={()=>{void counts?.refresh();onChanged()}}/>:board?<>
        <Board language={language} open={open} now={now} busy={busy} activeDepartment={departmentId} departmentLabel={departmentLabel}
          chip={task=><StatusChip task={task} c={c}/>} statusLabel={task=>c.status[statusKey(task)]} reason={task=>reasonText(task,c,language)}
          onOpen={(item:BoardItem)=>{setNote("");setSelected({id:item.id,departmentId:item.departmentId})}} onReview={review} onRun={(command,flowId,position)=>run(command,flowId,position)}
          onReveal={reveal} onInbox={openInbox} refreshSignal={refreshSignal}/>
      </>:<>
        <Inbox departmentId={departmentId} language={language} open={open} pending={inboxPending} coordinatorOn={coordinatorOn} coordinatorBusy={coordinatorBusy} onAccepted={onChanged}/>
        <p className="tk-hint">{c.hint}</p>
        <div className="tk-filters" role="group" aria-label={c.filters}>{FILTERS.map(f=><button key={f} type="button" className={"tk-filter"+(filter===f?" is-on":"")} aria-pressed={filter===f} onClick={()=>setFilter(f)}>{c.filter[f]}</button>)}</div>
        {list.status==="loading"&&<p className="tk-note" role="status">{c.loading}</p>}
        {list.status==="error"&&<div className="tk-state"><p role="alert" className="tk-error">{c.failed}</p><button type="button" className="alt compact" onClick={list.reset}>{c.retryLoad}</button></div>}
        {list.status==="ready"&&list.items.length===0&&<p className="tk-empty">{filter==="all"?c.empty:c.emptyFiltered}</p>}
        {list.stale&&<p className="tk-note" role="status">{c.refreshFailed}</p>}
        {list.items.length>0&&<ul className="tk-list" aria-label={c.title}>{list.items.map(task=><Row key={task.id} task={task} c={c} language={language} now={now} busy={busy} onOpen={()=>{setNote("");setSelected({id:task.id,departmentId})}} onRun={run} onOpenPlan={onOpenPlan} onOpenQuestion={onOpenQuestion} onOpenApproval={onOpenApproval}/>)}</ul>}
        {list.hasMore&&<button type="button" className="alt compact tk-more" onClick={list.more}>{c.more}</button>}
        <p className="tk-note">{c.directNote}</p>
      </>}
    </div>
    {!selected&&<PanelResizeHandle panel={panelRef} panelId="tasks-drawer" minWidth={board?620:380} maxWidth={1440} label={c.resizePanel}/>}
  </aside>;
}
