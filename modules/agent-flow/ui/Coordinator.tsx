import React,{useEffect,useLayoutEffect,useRef,useState} from "react";
import {createPortal} from "react-dom";
import {PROVIDERS,providerLabel,type DepartmentAgent,type DepartmentInfo,type Language,type Provider} from "../../../web/types";
import {departmentDisplayName} from "../../../web/i18n";
import {usePopover,moveMenuFocus} from "../../../web/popover";
import type {FlowState} from "./Flow";
import {flowErrorText} from "./Flow";
import {openReference} from "./api";
import type {Plan,PlanStatus,PlanSpec} from "./types";
import {isStaleAutoPlanConflict} from "./dock";
import {AdviceNotices} from "./Advice";
import {sameStages} from "./turns";
import {coordinatorStepText,coordinatorWorkingText} from "./coordinatorStep";
import {criteriaDraftOf,criteriaEdits,criteriaOf,criteriaProblem,type CriterionDraft} from "./criteria";
import {CriteriaEditor} from "./CriteriaEditor";
import worktreeStyles from "./PlanCheckout.module.css";
import {useWorkContext} from "../../git";
import {COORDINATOR_PROVIDERS,MAX_SUBTASKS,MAX_SUBTASK_CHARS,moveSubtask,activationOffer,candidateCount,canApprove,stagesWith,coordinatorCandidates,draftProblem,draftsOf,hasDraft,planEdits,planRows,visiblePlan,type Candidate,type TaskDraft} from "./plan";

/** The planning coordinator in the UI: its own space in the scene (empty slot, mark, bubble, menu entry) and the plan card
 * in the chat. The engine decides everything (plan_store.rs, coordinator.rs); this shows it and sends the user's choices. */
const providerNames:Record<Provider,string>={codex:"Codex",claude:"Claude",antigravity:"Antigravity"};
const copy={
  es:{
    coordinator:"Coordinador",
    add:"Agregar coordinador",addHint:"Un agente que planifica contigo antes de que empiece el flujo",addTitle:"Agregar un coordinador al departamento",menu:"Cómo agregar el coordinador",
    createNew:"Crear uno nuevo…",pickHere:"Elegir un agente del departamento",bring:"Traer un agente existente",lobby:"En el lobby",elsewhere:"En otros departamentos",moves:(from:string)=>`se mueve desde ${from}`,
    name:"Nombre",provider:"Proveedor",create:"Crear coordinador",cancel:"Cancelar",back:"Volver",nameHelp:"1 a 24 letras, números, espacios, _ o -.",nameTaken:"Ese nombre ya se usa en este departamento",
    losesTurn:"tiene turno",wasCoordinator:"coordinador",loseTurnWarning:(name:string)=>`${name} perderá su turno en el flujo y los demás se renumeran.`,confirm:"Confirmar",
    lockedNote:"Hay un flujo sin terminar: el coordinador no se puede cambiar hasta que termine o lo detengas.",nobody:"No hay agentes disponibles: crea uno nuevo.",onlyClaudeCodex:"Solo agentes de Claude o Codex pueden ser coordinador.",
    mark:"Coord.",markTitle:(name:string)=>`${name} es el coordinador: planifica contigo y no tiene turno en el flujo`,
    notePlain:"Coordinador",noteOn:"Coordinador · activo",noteBusy:"Coordinador · planificando",notePlan:"Coordinador · plan listo",
    removeRole:"Quitar rol de coordinador",removeHint:"El agente se queda en el departamento sin turno y vuelve el espacio vacío.",
    bubbleReady:"Plan listo para revisar",bubbleView:"Ver plan",
    planning:"El coordinador está planificando…",planFailed:"El coordinador no pudo responder",
    plan:"Plan",revision:(n:number)=>`revisión ${n}`,
    status:{draft:"Borrador",approved:"Aprobado",running:"En curso",done:"Terminado",discarded:"Descartado",superseded:"Reemplazado"} satisfies Record<PlanStatus,string>,
    direct:"Plan directo",stage:(n:number)=>`Etapa ${n}`,parallel:"a la vez",skipped:"No participa",expected:"Resultado esperado",makesFiles:"📄 crea archivos",noFiles:"💬 solo texto",uses:"Usa",
    planDetails:"Detalles del plan",assumptions:"Supuestos",risks:"Riesgos potenciales",riskHint:"Posibles problemas identificados durante la planificación. Es posible que nunca hayan ocurrido.",suggestions:"Sugerencias",suggestionsNote:"Solo se muestran: no cambian tu configuración.",file:"Archivo del plan",showFile:"Mostrar en carpeta",openFailed:"No se pudo abrir.",
    approve:"Aprobar y empezar",edit:"Editar tareas",changes:"Pedir cambios",discard:"Descartar",save:"Guardar cambios",
    approveBlocked:"Hay un flujo sin terminar: espera a que termine para aprobar.",stale:"Las etapas del flujo cambiaron después de hacer este plan (por ejemplo, aplicaste un cambio de configuración). Pide al coordinador que lo rehaga con las etapas actuales.",revise:"Revisar con las etapas actuales",reviseText:"Las etapas del flujo cambiaron después de tu plan. Revisa el plan con las etapas y los agentes activos actuales, y conserva el resto del objetivo.",discardConfirm:"¿Descartar este plan?",discardYes:"Sí, descartar",
    editTask:(name:string)=>`Tarea de ${name}`,editOutput:(name:string)=>`Resultado esperado de ${name}`,editSkip:"No participa en esta petición",editReason:"Motivo",
    problems:{nobodyWorks:"Alguien tiene que trabajar: no saltes a todos.",missingTask:"Cada agente que participa necesita su tarea.",missingReason:"Cada agente que no participa necesita un motivo.",tooManyCriteria:"Hay demasiados criterios de aceptación."},
    runningNote:"El flujo del plan está en curso; al terminar se añade el resultado al archivo del plan.",doneNote:"Terminado: el resultado se añadió al archivo del plan.",close:"Cerrar",
    request:"Petición",
    criteria:"Criterios de aceptación",criteriaCount:(n:number)=>`Criterios de aceptación (${n})`,criteriaHelp:"Qué hace aceptable el resultado. Tú los revisas al terminar en Tareas › Aceptación: nada se evalúa solo.",criteriaNote:"Se aprueban junto con el plan.",criteriaItem:(n:number)=>`Criterio ${n}`,criteriaAdd:"Agregar criterio",criteriaUp:(n:number)=>`Subir el criterio ${n}`,criteriaDown:(n:number)=>`Bajar el criterio ${n}`,criteriaRemove:(n:number)=>`Quitar el criterio ${n}`,criteriaLimit:(n:number)=>`Máximo ${n} criterios.`,criteriaActions:(n:number)=>`Acciones del criterio ${n}`,criteriaChars:(u:number,m:number)=>`${u}/${m}`,criteriaNone:"Sin criterios: puedes añadirlos antes de aprobar.",
    subtasks:"Subtareas",subtasksCount:(n:number)=>`Subtareas (${n})`,subtasksHelp:"Una lista corta para este agente. Puedes cambiarla ahora; después de aprobar queda fija y el agente informa cada una a medida que avanza.",
    subtaskItem:(n:number)=>`Subtarea ${n}`,subtaskAdd:"Agregar subtarea",subtaskUp:(n:number)=>`Subir la subtarea ${n}`,subtaskDown:(n:number)=>`Bajar la subtarea ${n}`,subtaskRemove:(n:number)=>`Quitar la subtarea ${n}`,subtaskLimit:(max:number)=>`Máximo ${max} por agente.`,
    noAgents:"El coordinador está activo, pero no hay agentes activos en el flujo: no tendrá con quién planificar.",noneToActivate:"Tampoco hay otros agentes en el departamento: agrega alguno.",activate:"Activar agentes",chip:"0 agentes",chipTitle:"El coordinador está activo pero no hay agentes en el flujo",
    autoStarted:"Empezó sola: tu modo «sin aprobación» estaba activo.",autoWaits:(why:string)=>`No empezó sola: ${why}. Apruébala tú cuando quieras.`,autoWhy:{"plan.stageReview":"revisa las etapas o el aislamiento propuesto","plan.autoClarified":"sigue a una aclaración tuya, y un plan así siempre espera tu aprobación","plan.autoReopened":"retoma una solicitud que cancelaste","plan.autoIndependent":"el coordinador lo trató como una petición aparte mientras otra espera tu respuesta","plan.autoCap":"se alcanzó el límite de flujos automáticos por hora","plan.layoutChanged":"cambiaron las etapas del flujo después del plan","flow.locked":"hay un flujo sin terminar","plan.noActiveAgents":"no hay agentes activos"} as Record<string,string>,
    activateTitle:"Se activarán estos agentes, en este orden (uno detrás de otro):",activateYes:(n:number)=>`Activar ${n}`,
  },
  en:{
    coordinator:"Coordinator",
    add:"Add coordinator",addHint:"An agent that plans with you before the flow starts",addTitle:"Add a coordinator to the department",menu:"How to add the coordinator",
    createNew:"Create a new one…",pickHere:"Pick an agent of the department",bring:"Bring an existing agent",lobby:"In the lobby",elsewhere:"In other departments",moves:(from:string)=>`moves from ${from}`,
    name:"Name",provider:"Provider",create:"Create coordinator",cancel:"Cancel",back:"Back",nameHelp:"1 to 24 letters, numbers, spaces, _ or -.",nameTaken:"That name is already used in this department",
    losesTurn:"has a turn",wasCoordinator:"coordinator",loseTurnWarning:(name:string)=>`${name} will lose its turn in the flow and the others are renumbered.`,confirm:"Confirm",
    lockedNote:"A flow is unfinished: the coordinator cannot be changed until it ends or you stop it.",nobody:"No agents available: create a new one.",onlyClaudeCodex:"Only Claude or Codex agents can be the coordinator.",
    mark:"Coord.",markTitle:(name:string)=>`${name} is the coordinator: it plans with you and has no turn in the flow`,
    notePlain:"Coordinator",noteOn:"Coordinator · on",noteBusy:"Coordinator · planning",notePlan:"Coordinator · plan ready",
    removeRole:"Remove coordinator role",removeHint:"The agent stays in the department without a turn and the empty space comes back.",
    bubbleReady:"Plan ready to review",bubbleView:"View plan",
    planning:"The coordinator is planning…",planFailed:"The coordinator could not answer",
    plan:"Plan",revision:(n:number)=>`revision ${n}`,
    status:{draft:"Draft",approved:"Approved",running:"Running",done:"Done",discarded:"Discarded",superseded:"Replaced"} satisfies Record<PlanStatus,string>,
    direct:"Direct plan",stage:(n:number)=>`Stage ${n}`,parallel:"at once",skipped:"Not taking part",expected:"Expected output",makesFiles:"📄 creates files",noFiles:"💬 text only",uses:"Uses",
    planDetails:"Plan details",assumptions:"Assumptions",risks:"Potential risks",riskHint:"Possible issues identified during planning. These may not have occurred.",suggestions:"Suggestions",suggestionsNote:"Only shown: they do not change your setup.",file:"Plan file",showFile:"Show in folder",openFailed:"It could not be opened.",
    approve:"Approve and start",edit:"Edit tasks",changes:"Ask for changes",discard:"Discard",save:"Save changes",
    approveBlocked:"A flow is unfinished: wait for it to end before approving.",stale:"The flow stages changed after this plan was made (for example you applied a configuration change). Ask the coordinator to redo it with the current stages.",revise:"Revise with current stages",reviseText:"The flow stages changed after your plan. Revise the plan with the current stages and active agents, keeping the rest of the goal.",discardConfirm:"Discard this plan?",discardYes:"Yes, discard",
    editTask:(name:string)=>`Task of ${name}`,editOutput:(name:string)=>`Expected output of ${name}`,editSkip:"Does not take part in this request",editReason:"Reason",
    problems:{nobodyWorks:"Somebody has to work: do not skip everyone.",missingTask:"Every agent that takes part needs its task.",missingReason:"Every agent that does not take part needs a reason.",tooManyCriteria:"There are too many acceptance criteria."},
    runningNote:"The plan's flow is running; when it ends the result is added to the plan file.",doneNote:"Done: the result was added to the plan file.",close:"Close",
    request:"Request",
    criteria:"Acceptance criteria",criteriaCount:(n:number)=>`Acceptance criteria (${n})`,criteriaHelp:"What makes the result acceptable. You review them when it ends in Tasks › Acceptance: nothing is evaluated automatically.",criteriaNote:"They are approved together with the plan.",criteriaItem:(n:number)=>`Criterion ${n}`,criteriaAdd:"Add criterion",criteriaUp:(n:number)=>`Move criterion ${n} up`,criteriaDown:(n:number)=>`Move criterion ${n} down`,criteriaRemove:(n:number)=>`Remove criterion ${n}`,criteriaLimit:(n:number)=>`At most ${n} criteria.`,criteriaActions:(n:number)=>`Actions for criterion ${n}`,criteriaChars:(u:number,m:number)=>`${u}/${m}`,criteriaNone:"No criteria: you can add some before approving.",
    subtasks:"Subtasks",subtasksCount:(n:number)=>`Subtasks (${n})`,subtasksHelp:"A short list for this agent. You can change it now; after you approve it is fixed and the agent reports each one as it goes.",
    subtaskItem:(n:number)=>`Subtask ${n}`,subtaskAdd:"Add subtask",subtaskUp:(n:number)=>`Move subtask ${n} up`,subtaskDown:(n:number)=>`Move subtask ${n} down`,subtaskRemove:(n:number)=>`Remove subtask ${n}`,subtaskLimit:(max:number)=>`At most ${max} per agent.`,
    noAgents:"The coordinator is on, but no agent is active in the flow: it will have nobody to plan with.",noneToActivate:"There are no other agents in the department either: add some.",activate:"Activate agents",chip:"0 agents",chipTitle:"The coordinator is on but there are no agents in the flow",
    autoStarted:"It started by itself: your \"no approval\" mode was on.",autoWaits:(why:string)=>`It did not start by itself: ${why}. Approve it whenever you want.`,autoWhy:{"plan.stageReview":"review the stages or proposed isolation","plan.autoClarified":"it follows an answer of yours, and such a plan always waits for your approval","plan.autoReopened":"it takes up a request you cancelled","plan.autoIndependent":"the coordinator treated it as a separate request while another one waits for your answer","plan.autoCap":"the hourly limit of automatic flows was reached","plan.layoutChanged":"the flow stages changed after the plan was made","flow.locked":"a flow is still unfinished","plan.noActiveAgents":"no agent is active"} as Record<string,string>,
    activateTitle:"These agents will be activated, in this order (one after another):",activateYes:(n:number)=>`Activate ${n}`,
  },
};
/** Messages of the engine about planning, in the user's language ("plan.*" codes share flowErrorText's table). */
export const planErrorText=(error:string,language:Language)=>flowErrorText(error,language);

// ---------------------------------------------------------------------------------------------------------------
// The coordinator's own space in the scene

/** What the name plate of the coordinator says (text, so the state never depends on color alone). */
export function coordinatorNote(state:FlowState,language:Language):string{
  const c=copy[language];const co=state.coordinator;
  if(co?.busy)return c.noteBusy;
  if(hasDraft(co))return c.notePlan;
  return co?.enabled?c.noteOn:c.notePlain;
}

/** The mark over the coordinator's desk, in place of a turn badge. */
export function CoordinatorBadge({agent,language}:{agent:DepartmentAgent;language:Language}){
  const c=copy[language];
  return <span className="coordinator-badge" role="img" aria-label={c.markTitle(agent.name)} title={c.markTitle(agent.name)}><span aria-hidden="true">★</span> {c.mark}</span>;
}

/** Scene entry for the coordinator's agent menu: take the role away. */
export function CoordinatorMenuItem({state,language,disabled,onRemove}:{state:FlowState;language:Language;disabled?:boolean;onRemove:()=>void}){
  const c=copy[language];
  const blocked=state.unfinished||state.busy||!!disabled;
  return <div className="agent-menu-turn" role="group" aria-label={c.coordinator}>
    <button type="button" disabled={blocked} onClick={onRemove}><span className="turn-badge-mini" aria-hidden="true">★</span>{c.removeRole}</button>
    <small role="note">{state.unfinished?c.lockedNote:c.removeHint}</small>
  </div>;
}

/** Bubble over the coordinator's desk: a plan waits for the user. */
export function CoordinatorBubble({state,language}:{state:FlowState;language:Language}){
  const c=copy[language];
  if(!hasDraft(state.coordinator))return null;
  return <span className="thought scene-bubble coordinator-bubble" role="group" aria-label={c.bubbleReady}>
    <b>📋 {c.bubbleReady}</b>
    <span className="file-approval-bubble-actions"><button type="button" onClick={scrollToPlan}>{c.bubbleView}</button></span>
  </span>;
}
/** The last item of the general chat while the coordinator's turn runs: who is working and the step it is on (reading the
 * team, a Skill, drafting the proposal…), so the reply or the proposal card does not appear out of nowhere. Feedback only. */
export function CoordinatorTyping({state,language,name}:{state:FlowState;language:Language;name:string}){
  const co=state.coordinator;
  if(!co?.busy)return null;
  const step=coordinatorStepText(co.step,language);
  return <div className="chat-message from-agent coordinator-typing" data-step={co.step?.kind??"thinking"}>
    <strong>@{name}</strong>
    <p><span className="typing-dots" aria-hidden="true"><i/><i/><i/></span> <span className="visually-hidden">{coordinatorWorkingText(name,language)}: </span>{step}</p>
  </div>;
}

/** The plan card of the CHAT. The Tasks detail shows another card of the same draft (`is-tasks`); that one is never the one revealed. */
export const CHAT_PLAN_CARD=".plan-card:not(.is-tasks)";
/** Brings the plan card into view in the chat (and focuses it for keyboard users). */
export function scrollToPlan(){
  const card=document.querySelector<HTMLElement>(CHAT_PLAN_CARD);
  if(!card)return;
  card.dispatchEvent(new Event("reveal-plan",{bubbles:true}));
  requestAnimationFrame(()=>{card.tabIndex=-1;card.focus({preventScroll:true})});
}

type SlotActions={
  /** Creates a new agent in the department and gives it the role. */
  onCreate:(name:string,provider:Provider)=>Promise<boolean>;
  /** Gives the role to an agent that is already in the department. */
  onChoose:(agentId:string)=>Promise<boolean>;
  /** Moves an agent (from the lobby or another department) here and gives it the role. */
  onBring:(agentId:string)=>Promise<boolean>;
};
/** The empty place of the coordinator: a dashed, translucent frame that opens a menu to create one, pick one of the
 * department's agents or bring an existing one. */
export function CoordinatorSlot({state,language,agents,departmentId,departments,disabled,validName,nameTaken,...actions}:{state:FlowState;language:Language;agents:DepartmentAgent[];departmentId:string;departments:DepartmentInfo[];disabled?:boolean;
  validName:(name:string)=>boolean;nameTaken:(name:string)=>boolean}&SlotActions){
  const c=copy[language];
  const menu=usePopover({preventScroll:true});
  const [view,setView]=useState<"menu"|"create"|"confirm">("menu");
  const [confirming,setConfirming]=useState<Candidate<DepartmentAgent>|null>(null);
  const [name,setName]=useState("");
  const [provider,setProvider]=useState<Provider>("claude");
  const [invalid,setInvalid]=useState(false);
  const [working,setWorking]=useState(false);
  const nameInput=useRef<HTMLInputElement>(null);
  // The scene clips overflow, so keep the menu fixed above the slot when space permits.
  const [place,setPlace]=useState<React.CSSProperties>({});
  useLayoutEffect(()=>{
    if(!menu.open)return;
    function position(){
      const box=menu.trigger.current?.getBoundingClientRect();if(!box)return;
      const left=Math.max(8,Math.min(box.left,window.innerWidth-330));
      const bottom=Math.max(8,window.innerHeight-box.top+4);
      const maxHeight=Math.max(0,Math.min(440,window.innerHeight-bottom-8));
      setPlace(maxHeight<120
        ?{position:"fixed",left,top:8,bottom:"auto",maxHeight:Math.max(0,Math.min(440,window.innerHeight-16))}
        :{position:"fixed",left,top:"auto",bottom,maxHeight});
    }
    position();window.addEventListener("resize",position);window.addEventListener("scroll",position,true);
    return()=>{window.removeEventListener("resize",position);window.removeEventListener("scroll",position,true)};
  },[menu.open,view]);
  const candidates=coordinatorCandidates(agents,departmentId);
  const locked=state.unfinished;
  const blocked=locked||!!disabled||working||state.busy;
  const departmentName=(id:string|null)=>{const found=departments.find(d=>d.id===id);return found?departmentDisplayName(found,language):""};
  useEffect(()=>{if(!menu.open){setView("menu");setConfirming(null);setInvalid(false);state.setPlanError("")}},[menu.open]);
  async function run(work:()=>Promise<boolean>){setWorking(true);try{if(await work())menu.close(false)}finally{setWorking(false)}}
  function choose(candidate:Candidate<DepartmentAgent>,moving:boolean){
    if(blocked||candidate.nameTaken)return;
    if(!moving&&candidate.losesTurn){setConfirming(candidate);setView("confirm");return}
    void run(()=>moving?actions.onBring(candidate.agent.id):actions.onChoose(candidate.agent.id));
  }
  async function create(e:React.FormEvent){e.preventDefault();if(blocked)return;const clean=name.trim();if(!validName(clean)||nameTaken(clean)){setInvalid(true);nameInput.current?.focus();return}await run(()=>actions.onCreate(clean,provider))}
  const row=(candidate:Candidate<DepartmentAgent>,moving:boolean)=>{
    const a=candidate.agent;
    const detail=[providerLabel(a),a.isCoordinator?c.wasCoordinator:"",candidate.losesTurn?c.losesTurn:"",moving&&a.departmentId?c.moves(departmentName(a.departmentId)):""].filter(Boolean).join(" · ");
    return <button key={a.id} type="button" role="menuitem" disabled={blocked||candidate.nameTaken} onClick={()=>choose(candidate,moving)}>
      <span className="menu-text">{a.name}</span><small>{candidate.nameTaken?c.nameTaken:detail}</small>
    </button>;
  };
  return <div className="coordinator-slot">
    <button ref={menu.trigger} type="button" className="coordinator-slot-button" aria-haspopup="menu" aria-expanded={menu.open} title={c.addTitle} onClick={()=>menu.setOpen(!menu.open)}>
      <span className="coordinator-slot-plus" aria-hidden="true">+</span>
      <strong>{c.add}</strong>
      <small>{c.addHint}</small>
    </button>
    {menu.open&&createPortal(<div ref={menu.panel} className="popover-menu coordinator-slot-menu" role="menu" style={{...place,zIndex:1000}} aria-label={c.menu} onKeyDown={e=>{menu.onPanelKeyDown(e);if(view==="menu")moveMenuFocus(e)}}>
      {locked&&<p className="popover-note" role="note">{c.lockedNote}</p>}
      {view==="menu"&&<>
        <button type="button" role="menuitem" disabled={blocked} onClick={()=>{setView("create");requestAnimationFrame(()=>nameInput.current?.focus({preventScroll:true}))}}><span className="menu-check" aria-hidden="true">+</span><span className="menu-text">{c.createNew}</span></button>
        <hr role="separator"/>
        <div className="coordinator-slot-group" role="group" aria-label={c.pickHere}><strong>{c.pickHere}</strong>{candidates.here.map(x=>row(x,false))}{candidates.here.length===0&&<small>{c.nobody}</small>}</div>
        {(candidates.lobby.length>0||candidates.elsewhere.length>0)&&<>
          <hr role="separator"/>
          <div className="coordinator-slot-group" role="group" aria-label={c.bring}><strong>{c.bring}</strong>
            {candidates.lobby.length>0&&<small>{c.lobby}</small>}{candidates.lobby.map(x=>row(x,true))}
            {candidates.elsewhere.length>0&&<small>{c.elsewhere}</small>}{candidates.elsewhere.map(x=>row(x,true))}
          </div></>}
        {candidateCount(candidates)===0&&<small className="coordinator-slot-note">{c.onlyClaudeCodex}</small>}
      </>}
      {view==="create"&&<form className="department-switcher-create coordinator-slot-form" onSubmit={e=>void create(e)}>
        <label htmlFor="coordinator-new-name">{c.name}</label>
        <input id="coordinator-new-name" ref={nameInput} value={name} maxLength={24} aria-invalid={invalid} aria-describedby="coordinator-new-help" onChange={e=>{setName(e.target.value);setInvalid(false)}} onKeyDown={e=>{if(e.key==="Escape"){e.preventDefault();e.stopPropagation();setView("menu")}}}/>
        <small id="coordinator-new-help" className={invalid?"error":undefined}>{invalid?(nameTaken(name.trim())?c.nameTaken:c.nameHelp):c.nameHelp}</small>
        <label>{c.provider}<select value={provider} onChange={e=>setProvider(e.target.value as Provider)}>{PROVIDERS.filter(id=>COORDINATOR_PROVIDERS.includes(id)).map(id=><option key={id} value={id}>{providerNames[id]}</option>)}</select></label>
        <span className="inline-actions"><button type="submit" className="compact" disabled={blocked||!name.trim()}>{c.create}</button><button type="button" className="alt compact" onClick={()=>setView("menu")}>{c.back}</button></span>
      </form>}
      {view==="confirm"&&confirming&&<div className="coordinator-slot-confirm" role="alertdialog" aria-label={c.loseTurnWarning(confirming.agent.name)}>
        <p>{c.loseTurnWarning(confirming.agent.name)}</p>
        <span className="inline-actions"><button type="button" className="compact" data-autofocus disabled={blocked} onClick={()=>void run(()=>actions.onChoose(confirming.agent.id))}>{c.confirm}</button><button type="button" className="alt compact" onClick={()=>{setConfirming(null);setView("menu")}}>{c.cancel}</button></span>
      </div>}
      {state.planError&&<small role="alert" className="error">{planErrorText(state.planError,language)}</small>}
    </div>,document.body)}
  </div>;
}

// ---------------------------------------------------------------------------------------------------------------
// Planning with nobody in the flow

/** Small amber chip next to the "Coordinator" switch while planning is on and no agent is active. Clicking it opens a confirmation
 * that lists the agents it would activate (left to right in the scene, each as its own stage). `sceneOrder`: agents left to right. */
export function NoActiveAgents({state,language,sceneOrder}:{state:FlowState;language:Language;sceneOrder:string[]}){
  const c=copy[language];
  const offer=activationOffer(state.coordinator,sceneOrder);
  const menu=usePopover();
  const [place,setPlace]=useState<React.CSSProperties>({});
  useLayoutEffect(()=>{
    if(!menu.open)return;
    function position(){
      const box=menu.trigger.current?.getBoundingClientRect();if(!box)return;
      const left=Math.max(8,Math.min(box.left,window.innerWidth-320));
      setPlace({position:"fixed",left,top:"auto",bottom:window.innerHeight-box.top+6,maxHeight:Math.max(160,box.top-12)});
    }
    position();window.addEventListener("resize",position);window.addEventListener("scroll",position,true);
    return()=>{window.removeEventListener("resize",position);window.removeEventListener("scroll",position,true)};
  },[menu.open]);
  if(!offer||state.unfinished)return null;
  async function activate(){if(offer?.kind!=="offer")return;await state.saveStages(stagesWith(state.stages,offer.agents.map(a=>a.agentId)));menu.close(false);await state.refresh()}
  return <span className="no-agents-chip-wrap">
    <button ref={menu.trigger} type="button" className="no-agents-chip" aria-haspopup="dialog" aria-expanded={menu.open} title={c.chipTitle} onClick={()=>menu.setOpen(!menu.open)}>
      <span aria-hidden="true">⚠</span> {c.chip}
    </button>
    {menu.open&&createPortal(<div ref={menu.panel} className="popover-menu coordinator-slot-menu no-agents-popover" role="alertdialog" aria-label={c.activateTitle} style={{...place,zIndex:1000}} onKeyDown={menu.onPanelKeyDown}>
      <p className="no-agents-note">{c.noAgents}</p>
      {offer.kind==="none"&&<small>{c.noneToActivate}</small>}
      {offer.kind==="offer"&&<>
        <small>{c.activateTitle}</small>
        <ol className="plan-activation">{offer.agents.map(a=><li key={a.agentId}>{a.name}</li>)}</ol>
        <span className="inline-actions"><button type="button" className="compact" data-autofocus disabled={state.busy} onClick={()=>void activate()}>{c.activateYes(offer.agents.length)}</button><button type="button" className="alt compact" onClick={()=>menu.close()}>{c.cancel}</button></span>
      </>}
      {state.error&&<small role="alert" className="error">{planErrorText(state.error,language)}</small>}
    </div>,document.body)}
  </span>;
}

// ---------------------------------------------------------------------------------------------------------------
// The plan card in the chat

/** The settled plan folds its detail (stages, expected outputs, assumptions, file) behind one line; a draft shows it all. */
function Fold({on,title,children}:{on:boolean;title:string;children:React.ReactNode}){
  return on?<details className="plan-more"><summary>{title}</summary><div className="plan-more-body">{children}</div></details>:<>{children}</>;
}
function Notes({title,items,note}:{title:string;items:string[];note?:string}){
  if(!items.length)return null;
  return <details className="plan-notes"><summary>{title} <small>({items.length})</small></summary>{note&&<small>{note}</small>}<ul>{items.map((item,i)=><li key={i}>{item}</li>)}</ul></details>;
}

/** The checklist of one agent while the draft is edited: add, edit, remove and reorder. Blank items are dropped when saving. */
function SubtaskEditor({name,items,c,onChange}:{name:string;items:string[];c:typeof copy.en;onChange:(items:string[])=>void}){
  const full=items.length>=MAX_SUBTASKS;
  const set=(i:number,text:string)=>onChange(items.map((x,j)=>j===i?text:x));
  return <div className="plan-subtask-editor" role="group" aria-label={`${c.subtasks}: ${name}`}>
    <span className="plan-subtask-title">{c.subtasksCount(items.length)}</span>
    <small>{c.subtasksHelp}</small>
    {items.length>0&&<ol>{items.map((text,i)=><li key={i}>
      <input value={text} maxLength={MAX_SUBTASK_CHARS} aria-label={`${c.subtaskItem(i+1)} · ${name}`} onChange={e=>set(i,e.target.value)}/>
      <button type="button" className="alt compact icon-only" disabled={i===0} aria-label={c.subtaskUp(i+1)} title={c.subtaskUp(i+1)} onClick={()=>onChange(moveSubtask(items,i,-1))}><span aria-hidden="true">↑</span></button>
      <button type="button" className="alt compact icon-only" disabled={i===items.length-1} aria-label={c.subtaskDown(i+1)} title={c.subtaskDown(i+1)} onClick={()=>onChange(moveSubtask(items,i,1))}><span aria-hidden="true">↓</span></button>
      <button type="button" className="alt compact icon-only danger" aria-label={c.subtaskRemove(i+1)} title={c.subtaskRemove(i+1)} onClick={()=>onChange(items.filter((_,j)=>j!==i))}><span aria-hidden="true">✕</span></button>
    </li>)}</ol>}
    <span className="inline-actions"><button type="button" className="alt compact" disabled={full} onClick={()=>onChange([...items,""])}>+ {c.subtaskAdd}</button>{full&&<small>{c.subtaskLimit(MAX_SUBTASKS)}</small>}</span>
  </div>;
}

/** The plan the coordinator proposed (or the one whose flow runs, or the latest that ended) above the chat composer,
 * plus the state of the planning turn. A draft can be approved, edited, discussed or discarded. */
export function PlanCard({state,language,departmentId,view="draft",closedId,onClose,surface="chat",onAskChanges,onChanged,onMinimize}:{state:FlowState;language:Language;departmentId:string;onMinimize?:()=>void;
  /** "tasks": the same card inside the Tasks detail (same state, same engine calls). `onAskChanges` replaces "focus the chat composer"
   *  (the Tasks drawer covers the chat); `onChanged` runs after approving, saving edits or discarding, so the caller reads again. */
  surface?:"chat"|"tasks";onAskChanges?:()=>void;onChanged?:()=>void;
  /** "draft": only a plan waiting for approval, shown in full in the chat. "settled": everything else (approved, running, done,
   * the planning turn and its errors) as a short line in the status dock, with the detail one click away. */
  view?:"draft"|"settled";closedId?:string|null;onClose?:(planId:string)=>void}){
  const c=copy[language];
  const co=state.coordinator;
  const [closedHere,setClosedHere]=useState<string|null>(null);
  const closed=closedId!==undefined?closedId:closedHere;
  const setClosed=(id:string)=>{setClosedHere(id);onClose?.(id)};
  const found=visiblePlan(co,closed);
  const plan=view==="draft"?(found?.status==="draft"?found:null):(found&&found.status!=="draft"?found:null);
  const {overview,scope,loaded}=useWorkContext(departmentId,plan?.status==="draft");
  const repo=overview?.repos.find(r=>r.id===scope.projectId);
  const [choice,setChoice]=useState<"manual"|"create"|"auto">("manual");
  const [base,setBase]=useState("");
  const es=language==="es";
  const canCreate=!!repo&&!scope.worktreeId&&repo.state==="ok"&&!repo.limited&&!!repo.localBranches.length;
  const [expanded,setExpanded]=useState(false);
  const modal=useRef<HTMLDialogElement>(null);
  const expandButton=useRef<HTMLButtonElement>(null);
  const wasExpanded=useRef(false);
  useEffect(()=>{if(expanded){wasExpanded.current=true;const d=modal.current;if(d&&!d.open)d.showModal();return()=>{if(d?.open)d.close()}}if(wasExpanded.current){wasExpanded.current=false;expandButton.current?.focus()}},[expanded]);
  const [editing,setEditing]=useState(false);
  const [drafts,setDrafts]=useState<Record<string,TaskDraft>>({});
  const [specs,setSpecs]=useState<PlanSpec[]>([]);
  const [criteriaDraft,setCriteriaDraft]=useState<CriterionDraft[]>([]);
  const [confirmDiscard,setConfirmDiscard]=useState(false);
  const [note,setNote]=useState("");
  const planKey=plan?`${plan.id}:${plan.revision}:${plan.status}`:"";
  useEffect(()=>{setChoice("manual");setBase("")},[planKey,scope.projectId,scope.worktreeId]);
  useEffect(()=>{setEditing(false);setConfirmDiscard(false);setNote("");setExpanded(false)},[planKey]);
  // A failure of the draft itself (approving it failed) stays on the draft card; the dock reports the rest.
  const coordinatorError=isStaleAutoPlanConflict(co?.error,co)?"":co?.error;
  const localError=isStaleAutoPlanConflict(state.planError,co)?"":state.planError;
  const error=coordinatorError||(co?.plan?.status==="draft"?"":localError)||"";
  const [folded,setFolded]=useState<string|null>(null);
  const collapsible=surface!=="tasks"&&plan?.status==="draft";
  const revision=plan?.id+":"+plan?.revision;
  const minimized=collapsible&&folded===revision;
  const settled=view==="settled";
  if(!plan&&!(settled&&(co?.busy||error)))return null;
  const problem=editing?(draftProblem(drafts)??(criteriaProblem(criteriaDraft)?"tooManyCriteria":null)):null;
  const specProblem=editing&&(specs.some(s=>!s.text.trim())||Object.values(drafts).some(d=>{
    if(d.skip)return false;
    const ids=d.specIds.split(",").map(s=>s.trim()).filter(Boolean);
    return new Set(ids).size!==ids.length||ids.some(id=>!specs.some(s=>s.id===id));
  }));
  const rows=plan?planRows(plan):[];
  const stale=!!plan&&plan.status==="draft"&&state.order.length>0&&!sameStages(state.stages,plan.layout.map(stage=>stage.map(a=>a.agentId)));
  const approvable=canApprove(plan,state.unfinished)&&!stale&&(choice==="manual"||(canCreate&&!!repo?.localBranches.includes(base)));
  const creates=choice==="create"||(choice==="auto"&&plan?.tasks.some(t=>!t.skip&&t.producesFiles));
  const busy=state.busy;
  async function approve(){if(plan&&approvable&&!busy&&await state.approvePlan(plan.id,choice!=="manual"&&repo?{projectId:repo.id,baseBranch:base,automatic:choice==="auto"}:undefined))onChanged?.()}
  async function discard(){if(plan&&await state.discardPlan(plan.id))onChanged?.()}
  function startEditing(){if(!plan)return;setSpecs((plan.specs??[]).map(s=>({...s})));setDrafts(draftsOf(plan));setCriteriaDraft(criteriaDraftOf(plan));setEditing(true);setConfirmDiscard(false)}
  async function save(){if(!plan||problem||specProblem)return;const edits=planEdits(plan,drafts),criteria=criteriaEdits(plan,criteriaDraft);const changedSpecs=JSON.stringify(specs)!==JSON.stringify(plan.specs??[])?specs:undefined;if(edits.length===0&&!criteria&&!changedSpecs){setEditing(false);return}if(await state.editPlan(plan.id,edits,criteria,changedSpecs)){setEditing(false);onChanged?.()}}
  async function revise(){if(!plan||busy||co?.busy)return;try{await state.sendToCoordinator({conversationId:plan.conversationId,text:c.reviseText,references:plan.references,mode:plan.mode,language});onChanged?.()}catch(e){setNote(planErrorText(e instanceof Error?e.message:String(e),language))}}
  function changes(){if(expanded){setExpanded(false);requestAnimationFrame(()=>{if(onAskChanges)onAskChanges();else{const box=document.querySelector<HTMLTextAreaElement>(".composer-input textarea");box?.focus();box?.scrollIntoView({block:"nearest"})}});return}if(onAskChanges){onAskChanges();return}const box=document.querySelector<HTMLTextAreaElement>(".composer-input textarea");box?.focus();box?.scrollIntoView({block:"nearest"})}
  function openFile(p:Plan){if(!p.file)return;setNote("");openReference(departmentId,`plans/${p.file}`).catch(e=>setNote(planErrorText(e instanceof Error?e.message:String(e),language)||c.openFailed))}
  const patch=(agentId:string,change:Partial<TaskDraft>)=>setDrafts(current=>({...current,[agentId]:{...current[agentId],...change}}));
  const card=<section data-minimized={expanded?false:minimized} onFocus={e=>{if(e.target===e.currentTarget)setFolded(null)}} className={`plan-card ${worktreeStyles.review}${plan?` is-${plan.status}`:""}${surface==="tasks"?" is-tasks":""}`} aria-label={c.plan} aria-live="polite">
    {settled&&co?.busy&&<p className="plan-busy" role="status"><span aria-hidden="true">◐</span> {c.planning}</p>}
    {settled&&error&&!co?.busy&&<p className="plan-error" role="alert"><b>{c.planFailed}.</b> {planErrorText(error,language)} <button type="button" className="alt compact" onClick={()=>state.setPlanError("")}>{c.close}</button></p>}
    {plan&&<>
      <div className="plan-head panel-head">
        <strong title={plan.goal}>{c.plan}: {plan.goal}</strong>
        <span className={`flow-badge plan-badge is-${plan.status}`}>{c.status[plan.status]} · {c.revision(plan.revision)}{plan.direct?` · ${c.direct}`:""}</span>
        <div className={worktreeStyles.headControls}>
          {plan.status==="draft"&&<button ref={expandButton} type="button" className={worktreeStyles.fold} aria-haspopup={expanded?undefined:"dialog"} onClick={()=>setExpanded(!expanded)}>{expanded?(es?"Cerrar vista amplia":"Close expanded view"):(es?"Ampliar":"Expand")}</button>}
          {collapsible&&!expanded&&<button type="button" className={worktreeStyles.fold} aria-expanded={!minimized} onClick={()=>onMinimize?onMinimize():setFolded(minimized?null:revision)}>
            <span aria-hidden="true">{minimized?"▸":"▾"}</span> {minimized?(es?"Ver plan":"Show plan"):(es?"Minimizar":"Minimize")}
          </button>}
        </div>
      </div>
      <div className={onMinimize?worktreeStyles.dockContent:worktreeStyles.contents}>
      <Fold on={settled} title={c.planDetails}>
      {plan.summary&&<p className="plan-summary">{plan.summary}</p>}
      {!editing&&!!plan.specs?.length&&<details className="plan-notes" open={plan.status==="draft"}><summary>{es?"Especificaciones":"Specs"}</summary><ul>{plan.specs.map(s=><li key={s.id}><b>{s.id}</b> · {s.text}</li>)}</ul></details>}
      {!editing&&<ol className="plan-stages">{rows.map(row=><li key={row.stage} className={row.parallel?"is-parallel":undefined}>
        <small className="plan-stage-title">{c.stage(row.stage)}{row.stage>1&&<> · {language==="es"?"después de":"after"} {c.stage(row.stage-1)}</>}{row.parallel&&<> · ‖ {c.parallel}</>}</small>
        <ul>{row.agents.map(a=><li key={a.agentId} className={a.task?.skip?"is-skipped":undefined}>
          <b>{a.name}</b>{a.task?.skip?<> <small>· {c.skipped}: {a.task.skipReason}</small></>:<>: {a.task?.task} <small className="plan-expected">{a.task?.producesFiles?c.makesFiles:c.noFiles}</small>{a.task?.expectedOutput&&<small className="plan-expected"> {c.expected}: {a.task.expectedOutput}</small>}{a.task?.specIds?.length? <small className="plan-expected">Specs: {a.task.specIds.join(", ")}</small>:null}{a.task&&a.task.uses.length>0&&<small className="plan-expected"> {c.uses}: {a.task.uses.join(", ")}</small>}{a.task?.subtasks&&a.task.subtasks.length>0&&<details className="plan-subtasks"><summary>{c.subtasksCount(a.task.subtasks.length)}</summary><ol>{a.task.subtasks.map((text,i)=><li key={i}>{text}</li>)}</ol></details>}</>}
        </li>)}</ul>
      </li>)}</ol>}
      {editing&&<div className="plan-editor">{rows.flatMap(row=>row.agents).map(a=>{const d=drafts[a.agentId];if(!d)return null;return <fieldset key={a.agentId} className="plan-editor-agent"><legend>{a.name}</legend>
          <label>{language==="es"?"Etapa de":"Stage for"} {a.name}
            <select value={d.stage} onChange={e=>patch(a.agentId,{stage:Number(e.target.value)})}>
              {plan.tasks.map((_,i)=><option key={i} value={i+1}>{c.stage(i+1)}</option>)}
            </select>
          </label>
        <label className="plan-editor-skip"><input type="checkbox" checked={d.skip} onChange={e=>patch(a.agentId,{skip:e.target.checked})}/> {c.editSkip}</label>
        {d.skip?<label>{c.editReason}<input value={d.skipReason} maxLength={300} onChange={e=>patch(a.agentId,{skipReason:e.target.value})}/></label>:<>
          <label>{c.editTask(a.name)}<textarea value={d.task} rows={3} maxLength={3000} onChange={e=>patch(a.agentId,{task:e.target.value})}/></label>
          <label>{c.editOutput(a.name)}<input value={d.expectedOutput} maxLength={800} onChange={e=>patch(a.agentId,{expectedOutput:e.target.value})}/></label>
          <label>{es?"Referencias de especificación (S1, S2)":"Spec references (S1, S2)"}<input value={d.specIds} maxLength={100} onChange={e=>patch(a.agentId,{specIds:e.target.value})}/></label>
          <SubtaskEditor name={a.name} items={d.subtasks} c={c} onChange={subtasks=>patch(a.agentId,{subtasks})}/></>}
      </fieldset>})}
        <fieldset className="plan-editor-agent"><legend>{es?"Especificaciones":"Specs"}</legend>
          {specs.map(s=><label key={s.id}>{s.id}<input value={s.text} maxLength={240} onChange={e=>setSpecs(list=>list.map(x=>x.id===s.id?{...x,text:e.target.value}:x))}/></label>)}
          <button type="button" className="alt compact" disabled={specs.length>=12} onClick={()=>setSpecs(list=>[...list,{id:"S"+(Math.max(0,...list.map(s=>Number(s.id.slice(1))))+1),text:""}])}>{es?"Agregar especificación":"Add spec"}</button>
          {specs.length>0&&<button type="button" className="alt compact" onClick={()=>setSpecs(list=>list.slice(0,-1))}>{es?"Quitar la última":"Remove last"}</button>}
        </fieldset>
        <CriteriaEditor items={criteriaDraft} c={c} onChange={setCriteriaDraft}/>
        {specProblem&&<small role="alert" className="error">{es?"Completa las especificaciones y usa referencias válidas sin repetir.":"Complete specs and use valid, unique references."}</small>}
        {problem&&<small role="alert" className="error">{c.problems[problem]}</small>}
      </div>}
      {!editing&&criteriaOf(plan).length>0&&<details className={"plan-notes "+worktreeStyles.criteria} open={plan.status==="draft"}><summary>{c.criteria} <small>({criteriaOf(plan).length})</small></summary>{plan.status==="draft"&&<small>{c.criteriaNote}</small>}<ol>{criteriaOf(plan).map(item=><li key={item.id}>{item.text}</li>)}</ol></details>}
      {!editing&&<><Notes title={c.assumptions} items={plan.assumptions}/>{surface!=="tasks"&&<Notes title={c.risks} items={plan.risks} note={c.riskHint}/>}<Notes title={c.suggestions} items={plan.suggestions} note={c.suggestionsNote}/></>}
      {!editing&&plan.status==="draft"&&!settled&&<AdviceNotices state={state} language={language} departmentId={departmentId}/>}
      {plan.file&&<small className="plan-file">{c.file}: <code>plans/{plan.file}</code> <button type="button" className="link-button" onClick={()=>openFile(plan)}>{c.showFile}</button></small>}
      </Fold>
      {state.coordinator?.planAuto&&plan.status!=="draft"&&<small role="status" className="plan-auto-note">⚡ {c.autoStarted}</small>}
      {plan.status==="draft"&&state.coordinator?.autoNote&&<small role="status" className="plan-auto-note is-waiting">⚡ {c.autoWaits(c.autoWhy[state.coordinator.autoNote]??state.coordinator.autoNote)}</small>}
      {plan.status==="running"&&<small role="status">{c.runningNote}</small>}
      {plan.status==="done"&&<small role="status">{c.doneNote}</small>}
      {note&&<small role="alert" className="error">{note}</small>}
      {!settled&&state.planError&&<small role="alert" className="error">{planErrorText(state.planError,language)}</small>}
      {stale&&!editing&&<p className="plan-error" role="alert">{c.stale}</p>}
      {plan.status==="draft"&&!editing&&<details className={worktreeStyles.checkout} open={plan.tasks.some(t=>t.isolate)||choice!=="manual"}>
        <summary>Worktree · {choice==="manual"?"Manual":creates?(es?"Crear al aprobar":"Create on approval"):(es?"Reutilizar":"Reuse")}</summary>
        {plan.tasks.some(t=>t.isolate)&&<p>{es?"El coordinador propone aislar esta tarea.":"The coordinator suggests isolating this task."}</p>}
        {canCreate&&repo?<div className="plan-editor">
          <label>{es?"Aislamiento de esta tarea":"Isolation for this task"}
            <select disabled={busy} value={choice} onChange={e=>{setChoice(e.target.value as typeof choice);setBase(repo.head.branch??repo.localBranches[0])}}>
              <option value="manual">{es?"Manual · selección actual":"Manual · current selection"}</option>
              <option value="create">{es?"A solicitud · crear worktree":"On request · create worktree"}</option>
              <option value="auto">{es?"Automático · solo si crea archivos":"Automatic · file-producing plans only"}</option>
            </select>
          </label>
          {creates&&<><label>{es?"Rama base":"Base branch"} · {repo.name}
            <select disabled={busy} value={base} onChange={e=>setBase(e.target.value)}>
              {repo.localBranches.map(b=><option key={b}>{b}</option>)}
            </select></label>
            <small>{es?"Al aprobar se cambia la selección del departamento. Solo se copian commits. Los cambios locales quedan en su lugar.":"Approval switches the department checkout. Only committed files are copied. Local changes stay in place."}</small>
            <code>sheansuke/task-{plan.id.slice(0,12)}</code>
          </>}
        </div>:<small>{!loaded?"…":es?"Se usará la selección actual. Para crear un worktree, selecciona el proyecto Git sin worktree.":"Uses the current selection. To create a worktree, select the Git project without a worktree."}</small>}
      </details>}
      {plan.status==="draft"&&<div className="plan-actions">
        {!editing&&!confirmDiscard&&<>
          {stale&&<button type="button" className="compact" disabled={busy||!!co?.busy} onClick={()=>void revise()}>{c.revise}</button>}
          <button type="button" className={stale?"alt compact":"compact"} disabled={!approvable||busy} title={state.unfinished?c.approveBlocked:stale?c.stale:undefined} onClick={()=>void approve()}>{c.approve}</button>
          <button type="button" className="alt compact" disabled={busy} onClick={startEditing}>{c.edit}</button>
          <button type="button" className="alt compact" onClick={changes}>{c.changes}</button>
          <button type="button" className={worktreeStyles.discard} disabled={busy} onClick={()=>setConfirmDiscard(true)}>{c.discard}</button>
          {state.unfinished&&<small>{c.approveBlocked}</small>}
        </>}
        {editing&&<><button type="button" className="compact" disabled={!!problem||specProblem||busy} onClick={()=>void save()}>{c.save}</button><button type="button" className="alt compact" onClick={()=>setEditing(false)}>{c.cancel}</button></>}
        {confirmDiscard&&<span role="alertdialog" aria-label={c.discardConfirm}>{c.discardConfirm} <button type="button" className="compact danger" disabled={busy} onClick={()=>void discard()}>{c.discardYes}</button> <button type="button" className="alt compact" onClick={()=>setConfirmDiscard(false)}>{c.cancel}</button></span>}
      </div>}
      {plan.status==="done"&&<div className="plan-actions"><button type="button" className="alt compact" onClick={()=>setClosed(plan.id)}>{c.close}</button></div>}
      </div>
    </>}
  </section>;
  return expanded?createPortal(<dialog ref={modal} className={worktreeStyles.expanded} aria-label={c.plan} onCancel={e=>{e.preventDefault();setExpanded(false)}}>{card}</dialog>,document.body):card;
}
