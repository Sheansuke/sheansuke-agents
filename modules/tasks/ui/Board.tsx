import {TabIcon,tabStrip} from "../../../web/SectionTabs";
import React,{useCallback,useEffect,useLayoutEffect,useRef,useState} from "react";
import {modelDisplay,providerLabel} from "../../../web/types";
import type {Language} from "../../../web/types";
import {backgroundPollAllowed} from "../../notifications";
import {taskBoard} from "./api";
import {BOARD_DONE_STEP,BOARD_PER_COLUMN,cardKey,defaultTab,isPlanDraft,laneStages,movedCards,parseEngineTime,primaryAction,relativeTime,statusKey,visibleTabs,type BoardTab,type PrimaryAction} from "./logic";
import type {Board as BoardData,BoardItem,InboxCard,Lane,TaskItem,TaskStepStatus} from "./types";

/** The Tasks board (Kanban view): every department's tasks in columns that are only a grouping of the status the engine derives
 *  (task_store::board_in). Nothing is stored and nothing can be dragged: a card moves by itself when its task changes. A card offers
 *  at most one existing action (open the plan, review the approval, retry); everything else, Stop included, is in the task's detail. */
const copy={
  es:{
    columns:{inbox:"Bandeja",approve:"Por aprobar",running:"En curso",attention:"Te necesitan",done:"Hechas",closed:"Cerradas"} as Record<BoardTab,string>,
    columnHint:{inbox:"Peticiones que otras herramientas dejaron. Aún no son tareas: revísalas para aceptarlas o rechazarlas.",approve:"Planes del coordinador que esperan tu aprobación.",running:"Agentes trabajando ahora.",attention:"En pausa: una pregunta, una aprobación, un error o un paso sin archivos.",done:"Terminadas.",closed:"Detenidas por ti o planes que no se ejecutaron."} as Record<BoardTab,string>,
    columnsLabel:"Columnas del tablero",empty:"Nada aquí.",emptyAll:"Envía un mensaje al chat general para iniciar la primera tarea.",
    hint:"Las tarjetas se mueven automáticamente según el estado de cada tarea.",
    loading:"Cargando…",failed:"No se pudo cargar el tablero.",retryLoad:"Reintentar",stale:"No se pudo actualizar: se muestra lo último que se cargó.",more:"Cargar más",
    show:"Mostrar",hide:"Ocultar",
    action:{openPlan:"Abrir el plan",openQuestion:"Responder en el chat",openApproval:"Revisar y aprobar",retry:"Reintentar",retryAll:"Reintentar todos",review:"Revisar",reviewPlan:"Revisar y aprobar"},
    actionHint:{retry:"Vuelve a ejecutar el paso con la tarea original y los resultados anteriores. No continúa la conversación del agente.",other:"Cambia a ese departamento y te muestra la tarjeta en su chat.",otherTask:"Cambia a ese departamento y abre la tarea ahí: verás el plan, sus riesgos y las acciones."},
    simulated:"simulado",via:(who:string)=>`desde ${who}`,shared:(names:string[])=>`También trabaja en ${names.join(", ")} sobre una carpeta compartida`,
    steps:(done:number,total:number)=>`${done} de ${total} ${total===1?"paso":"pasos"}`,subtasks:(done:number,total:number)=>`${done}/${total} subtareas`,more_agents:(n:number)=>`+${n}`,
    lane:{pending:"sin empezar",running:"trabajando",waitingApproval:"espera aprobación",done:"hecho",failed:"falló",skipped:"saltado",stopped:"detenido"} as Record<TaskStepStatus,string>,
    from:(who:string)=>`De ${who}`,provenance:"Viene de otra herramienta, no de ti.",
    open:(title:string,dept:string,status:string,reason:string)=>`${title}. ${dept}. ${status}. ${reason}`,
  },
  en:{
    columns:{inbox:"Inbox",approve:"To approve",running:"Running",attention:"Needs you",done:"Done",closed:"Closed"} as Record<BoardTab,string>,
    columnHint:{inbox:"Requests other tools left. They are not tasks yet: review them to accept or reject.",approve:"Coordinator plans waiting for your approval.",running:"Agents working now.",attention:"Paused: a question, an approval, an error or a step without files.",done:"Finished.",closed:"Stopped by you, or plans that never ran."} as Record<BoardTab,string>,
    columnsLabel:"Board columns",empty:"Nothing here.",emptyAll:"Send a message in general chat to start the first task.",
    hint:"Cards move automatically as task status changes.",
    loading:"Loading…",failed:"The board could not be loaded.",retryLoad:"Retry",stale:"Could not refresh: showing what was loaded last.",more:"Load more",
    show:"Show",hide:"Hide",
    action:{openPlan:"Open the plan",openQuestion:"Answer in the chat",openApproval:"Review and approve",retry:"Retry",retryAll:"Retry all",review:"Review",reviewPlan:"Review and approve"},
    actionHint:{retry:"Runs the step again with the original task and the earlier results. It does not continue the agent's conversation.",other:"Switches to that department and shows the card in its chat.",otherTask:"Switches to that department and opens the task there: you will see the plan, its risks and the actions."},
    simulated:"simulated",via:(who:string)=>`from ${who}`,shared:(names:string[])=>`Also working in ${names.join(", ")} over a shared folder`,
    steps:(done:number,total:number)=>`${done} of ${total} ${total===1?"step":"steps"}`,subtasks:(done:number,total:number)=>`${done}/${total} subtasks`,more_agents:(n:number)=>`+${n}`,
    lane:{pending:"not started",running:"working",waitingApproval:"waiting for approval",done:"done",failed:"failed",skipped:"passed over",stopped:"stopped"} as Record<TaskStepStatus,string>,
    from:(who:string)=>`From ${who}`,provenance:"It came from another tool, not from you.",
    open:(title:string,dept:string,status:string,reason:string)=>`${title}. ${dept}. ${status}. ${reason}`,
  },
};
type Copy=typeof copy.es;
const POLL_MS=3000;
/** Agents shown on a card before "+n". */
const MAX_LANES=4;
const COLLAPSED_KEY="tasks-board-closed-open";

export type BoardRun=(command:"retry",flowId:string,position?:number)=>void;
export type BoardProps={
  language:Language;open:boolean;now:number;busy:boolean;
  /** The id of the department on screen: actions on another department's card switch to it first. */
  activeDepartment:string;
  /** The department's display name (the engine's name is the fallback). */
  departmentLabel:(id:string)=>string;
  /** Wording shared with the list: the status chip and the reason line of a task. */
  chip:(task:TaskItem)=>React.ReactNode;statusLabel:(task:TaskItem)=>string;reason:(task:TaskItem)=>string;
  onOpen:(item:BoardItem)=>void;
  /** "Review and approve" on a drafted plan: opens the task's detail (in its own department: switching to it first if it is another). */
  onReview:(item:BoardItem)=>void;onRun:BoardRun;onReveal:(departmentId:string,target:"plan"|"question"|"approval")=>void;onInbox:(card:InboxCard)=>void;
  /** Changes after an action anywhere in the drawer, so the board reads again at once. */
  refreshSignal:number;
};

function useNarrow(query="(max-width: 760px)"){
  const get=()=>typeof window!=="undefined"&&!!window.matchMedia?.(query).matches;
  const [narrow,setNarrow]=useState(get);
  useEffect(()=>{const media=window.matchMedia?.(query);if(!media)return;const on=()=>setNarrow(media.matches);on();media.addEventListener("change",on);return()=>media.removeEventListener("change",on)},[query]);
  return narrow;
}

/** The board, read in one call and refreshed every few seconds while the drawer is open and the window visible. */
function useBoard(open:boolean,refreshSignal:number){
  const [state,setState]=useState<{board:BoardData|null;status:"loading"|"ready"|"error";stale:boolean}>({board:null,status:"loading",stale:false});
  const [doneLimit,setDoneLimit]=useState(BOARD_PER_COLUMN);
  const generation=useRef(0);
  const load=useCallback(()=>{
    const mine=++generation.current;
    taskBoard(BOARD_PER_COLUMN,doneLimit).then(board=>{if(mine===generation.current)setState({board,status:"ready",stale:false})})
      .catch(()=>{if(mine===generation.current)setState(s=>s.board?{...s,stale:true}:{board:null,status:"error",stale:false})});
  },[doneLimit]);
  useEffect(()=>{if(open)load()},[open,load,refreshSignal]);
  useEffect(()=>{
    if(!open)return;
    const timer=window.setInterval(()=>{if(backgroundPollAllowed()&&document.visibilityState==="visible")load()},POLL_MS);
    return()=>window.clearInterval(timer);
  },[open,load]);
  return {...state,reload:load,more:()=>setDoneLimit(n=>n+BOARD_DONE_STEP)};
}

/** Cards slide to their new column (FLIP) and stay highlighted a moment; no motion when the user asked for less. */
function useCardMotion(root:React.RefObject<HTMLElement|null>,board:BoardData|null){
  const positions=useRef(new Map<string,{column:string;x:number;y:number}>());
  const columnsBefore=useRef<Map<string,string>|null>(null);
  const [moved,setMoved]=useState<Set<string>>(new Set());
  useEffect(()=>{
    if(!board)return;
    const now=new Map<string,string>();
    for(const column of board.columns)for(const item of column.items)now.set(cardKey(item),column.id);
    const before=columnsBefore.current;columnsBefore.current=now;
    if(!before)return;
    const changed=movedCards(before,now);
    if(!changed.length)return;
    setMoved(new Set(changed));
    const timer=window.setTimeout(()=>setMoved(new Set()),2200);
    return()=>window.clearTimeout(timer);
  },[board]);
  useLayoutEffect(()=>{
    const element=root.current;if(!element)return;
    const reduce=!!window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    const next=new Map<string,{column:string;x:number;y:number}>();
    element.querySelectorAll<HTMLElement>("[data-card]").forEach(card=>{
      const key=card.dataset.card??"";const column=card.closest<HTMLElement>("[data-column]")?.dataset.column??"";
      const box=card.getBoundingClientRect();
      next.set(key,{column,x:box.left,y:box.top});
      const prev=positions.current.get(key);
      if(prev&&prev.column!==column&&!reduce&&typeof card.animate==="function")
        card.animate([{transform:`translate(${prev.x-box.left}px,${prev.y-box.top}px)`},{transform:"none"}],{duration:340,easing:"cubic-bezier(.2,.8,.2,1)"});
    });
    positions.current=next;
  });
  return moved;
}

const STATUS_DOT:Record<TaskStepStatus,string>={pending:"○",running:"●",waitingApproval:"⏸",done:"✓",failed:"✕",skipped:"–",stopped:"■"};
function Lanes({lanes,c}:{lanes:Lane[]|undefined;c:Copy}){
  const stages=laneStages(lanes);
  if(!stages.length)return null;
  let shown=0;const hidden=Math.max(0,(lanes?.length??0)-MAX_LANES);
  return <span className="tkb-lanes">{stages.map((stage,index)=>{
    const visible=stage.filter(()=>shown++<MAX_LANES);
    if(!visible.length)return null;
    return <span key={index} className="tkb-stage">{index>0&&<span className="tkb-arrow" aria-hidden="true">→</span>}{visible.map(lane=>{
      const label=`${lane.agentName}: ${c.lane[lane.status]}${lane.runtime==="ollama"?` · ${providerLabel(lane)}${lane.model?` · ${modelDisplay(lane.model)}`:""}`:lane.model?` · ${lane.model}`:` · ${lane.provider}`}`;
      return <span key={lane.position} className={`tkb-lane is-${lane.status}`} title={label} aria-label={label}>
        <span className="tkb-lane-dot" aria-hidden="true">{STATUS_DOT[lane.status]}</span>
        <span className="tkb-lane-name">{lane.agentName}</span>
        <small className="tkb-lane-model">{lane.runtime==="ollama"?`${providerLabel(lane)}${lane.model?` · ${modelDisplay(lane.model)}`:""}`:(lane.model??lane.provider)}</small>
      </span>})}</span>})}
    {hidden>0&&<span className="tkb-lane is-more">{c.more_agents(hidden)}</span>}
  </span>;
}

const timeOf=(task:TaskItem)=>parseEngineTime(task.finishedAt)??parseEngineTime(task.updatedAt)??parseEngineTime(task.createdAt);
function actionLabel(action:NonNullable<PrimaryAction>,c:Copy,draft:boolean){return action.kind==="retry"?(action.position===undefined?c.action.retryAll:c.action.retry):action.kind==="openPlan"&&draft?c.action.reviewPlan:c.action[action.kind]}

function Card({item,c,props,moved}:{item:BoardItem;c:Copy;props:BoardProps;moved:boolean}){
  const {language,now,busy,chip,statusLabel,reason,onOpen,onRun,onReveal,onReview,activeDepartment,departmentLabel}=props;
  const key=statusKey(item);
  const department=departmentLabel(item.departmentId)||item.departmentName||"";
  const action=primaryAction(item);
  const other=item.departmentId!==activeDepartment;
  const why=reason(item);
  const progress=item.stepsTotal>0?Math.round(item.stepsDone/item.stepsTotal*100):0;
  // A drafted plan is reviewed (and approved, edited, discussed or discarded) in the task's detail: never approved from the card itself.
  const draft=isPlanDraft(item);
  function act(){
    if(!action)return;
    if(action.kind==="retry")onRun("retry",action.flowId,action.position);
    else if(action.kind==="openPlan"&&draft)onReview(item);
    else onReveal(item.departmentId,action.kind==="openPlan"?"plan":action.kind==="openQuestion"?"question":"approval");
  }
  return <li className={`tkb-card is-${key}${moved?" is-moved":""}`} data-card={cardKey(item)}>
    <button type="button" className="tkb-card-main" onClick={()=>onOpen(item)} aria-label={c.open(item.title,department,statusLabel(item),why)}>
      <span className="tkb-card-top"><span className="tkb-dept" title={department}>{department}</span><span className="tk-time">{relativeTime(timeOf(item),now,language)}</span></span>
      <span className="tkb-card-title">{item.title}</span>
      <span className="tkb-card-status">{chip(item)}</span>
      <span className="tkb-card-reason" title={why}>{why}</span>
      <Lanes lanes={item.lanes} c={c}/>
      {item.stepsTotal>0&&item.status!=="notRun"&&<span className="tkb-progress" aria-hidden="true"><span style={{width:`${progress}%`}}/></span>}
      <span className="tkb-badges">
        {item.stepsTotal>0&&item.status!=="notRun"&&item.status!=="done"&&<small>{c.steps(item.stepsDone,item.stepsTotal)}</small>}
        {item.subtasksTotal>0&&item.status!=="notRun"&&<small>{c.subtasks(item.subtasksDone,item.subtasksTotal)}</small>}
        {item.mode==="simulated"&&<small className="tkb-badge is-sim">{c.simulated}</small>}
        {item.via&&<small className="tkb-badge is-via">{c.via(item.via)}</small>}
        {item.alsoRunningIn.length>0&&<small className="tkb-badge is-warn" title={c.shared(item.alsoRunningIn)}>⚠ {c.shared(item.alsoRunningIn)}</small>}
      </span>
    </button>
    {action&&<div className="tkb-card-actions"><button type="button" className={action.kind==="retry"?"alt compact":"compact"} disabled={busy&&action.kind==="retry"} title={action.kind==="retry"?c.actionHint.retry:other?(draft?c.actionHint.otherTask:c.actionHint.other):undefined} onClick={act}>{actionLabel(action,c,draft)}</button></div>}
  </li>;
}

function InboxItem({card,c,props}:{card:InboxCard;c:Copy;props:BoardProps}){
  const department=props.departmentLabel(card.departmentId)||card.departmentName;
  return <li className="tkb-card is-inbox" data-card={`inbox/${card.id}`}>
    <button type="button" className="tkb-card-main" onClick={()=>props.onInbox(card)} aria-label={`${card.title||card.excerpt}. ${department}. ${c.from(card.tokenName)}`}>
      <span className="tkb-card-top"><span className="tkb-dept" title={department}>{department}</span><span className="tk-time">{relativeTime(parseEngineTime(card.createdAt),props.now,props.language)}</span></span>
      <span className="tkb-card-title">{card.title||card.excerpt}</span>
      {card.title&&card.excerpt&&<span className="tkb-card-reason">{card.excerpt}</span>}
      <span className="tkb-badges"><small className="tkb-badge is-via">{c.from(card.tokenName)}</small><small>{c.provenance}</small></span>
    </button>
    <div className="tkb-card-actions"><button type="button" className="compact" title={card.departmentId!==props.activeDepartment?c.actionHint.other:undefined} onClick={()=>props.onInbox(card)}>{c.action.review}</button></div>
  </li>;
}

export function Board(props:BoardProps){
  const c=copy[props.language];
  const {board,status,stale,reload,more}=useBoard(props.open,props.refreshSignal);
  const root=useRef<HTMLDivElement>(null);
  const moved=useCardMotion(root,board);
  const narrow=useNarrow();
  const [closedOpen,setClosedOpen]=useState(()=>{try{return localStorage.getItem(COLLAPSED_KEY)==="1"}catch{return false}});
  const [tab,setTab]=useState<BoardTab|null>(null);
  useEffect(()=>{try{localStorage.setItem(COLLAPSED_KEY,closedOpen?"1":"0")}catch{/* ignore */}},[closedOpen]);
  if(status==="loading"&&!board)return <p className="tk-note" role="status">{c.loading}</p>;
  if(status==="error"||!board)return <div className="tk-state"><p role="alert" className="tk-error">{c.failed}</p><button type="button" className="alt compact" onClick={reload}>{c.retryLoad}</button></div>;
  const byId=new Map(board.columns.map(column=>[column.id,column]));
  const tabs=visibleTabs(board.inbox);
  const count=(t:BoardTab)=>t==="inbox"?board.inbox.length:byId.get(t)?.total??0;
  const counts=Object.fromEntries(tabs.map(t=>[t,count(t)])) as Record<BoardTab,number>;
  const current=tab&&tabs.includes(tab)?tab:defaultTab(counts);
  const empty=tabs.every(t=>count(t)===0);
  const shown=narrow?[current]:tabs;
  const collapsed=(t:BoardTab)=>t==="closed"&&!closedOpen&&!narrow;
  const template=shown.map(t=>collapsed(t)?"minmax(150px,.55fr)":"minmax(212px,1fr)").join(" ");
  return <div className="tkb" ref={root}>
    <p className="tk-hint">{c.hint}</p>
    {stale&&<p className="tk-note" role="status">{c.stale}</p>}
    {empty&&<p className="tk-empty">{c.emptyAll}</p>}
    {narrow&&<div className={"tkb-tabs "+tabStrip} role="tablist" aria-label={c.columnsLabel}>{tabs.map(t=><button key={t} type="button" role="tab" id={`tkb-tab-${t}`} aria-selected={t===current} aria-controls={`tkb-col-${t}`} className="tkb-tab" onClick={()=>setTab(t)}><TabIcon name={t==="approve"?"acceptance":t==="running"?"execution":t}/>{c.columns[t]} <span className="tkb-count">{count(t)}</span></button>)}</div>}
    <div className="tkb-columns" style={{gridTemplateColumns:template}}>
      {shown.map(t=>{
        const column=t==="inbox"?null:byId.get(t);
        const fold=collapsed(t);
        return <section key={t} id={`tkb-col-${t}`} className={`tkb-column is-${t}${fold?" is-folded":""}`} aria-labelledby={`tkb-h-${t}`} {...(narrow?{role:"tabpanel"}:{})}>
          <header className="tkb-column-head" title={c.columnHint[t]}>
            <h3 id={`tkb-h-${t}`}>{c.columns[t]}</h3><span className="tkb-count" aria-label={String(count(t))}>{count(t)}</span>
            {t==="closed"&&!narrow&&count(t)>0&&<button type="button" className="tkb-fold" aria-expanded={!fold} aria-controls={`tkb-cards-${t}`} onClick={()=>setClosedOpen(o=>!o)}>{fold?c.show:c.hide}</button>}
          </header>
          {!fold&&<ul className="tkb-cards" id={`tkb-cards-${t}`} data-column={t}>
            {t==="inbox"?board.inbox.map(card=><InboxItem key={card.id} card={card} c={c} props={props}/>)
              :column?.items.map(item=><Card key={cardKey(item)} item={item} c={c} props={props} moved={moved.has(cardKey(item))}/>)}
            {count(t)===0&&<li className="tkb-empty">{c.empty}</li>}
          </ul>}
          {!fold&&column?.hasMore&&(t==="done"||t==="closed")&&<button type="button" className="alt compact tkb-more" onClick={more}>{c.more}</button>}
        </section>;
      })}
    </div>
  </div>;
}
