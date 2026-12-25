import React,{useCallback,useEffect,useLayoutEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {backgroundPollAllowed} from "../../notifications";
import {queueMove,queuePause,queuePolicy,queueRefresh,queueRemove,queueResume,queueState} from "./backlogApi";
import type {QueueEntry,QueuePolicy,QueueView} from "./backlogApi";
import {errorCode,moveTarget,needsPerson,stageTone} from "./backlogView";
import {Glyph,StatusChip,errorText,relative,words} from "./BacklogParts";
import styles from "./Backlog.module.css";

/** The Queue of a department (engine: modules/tasks/queue.rs): ONE task runs at a time, in the order shown, through the department's coordinator.
 *  The queue never approves a plan, grants a permission or skips a failure: a plan, a failed task or a stopped one waits for you here or in the task. */
const copy={
  es:{
    title:"Cola",running:"En curso",next:"Siguientes",recent:"Terminadas hace poco",
    pause:"Pausar la cola",resume:"Reanudar la cola",paused:"En pausa",
    pauseHint:"Una tarea en curso termina; la siguiente no empieza hasta que reanudes.",
    sub:"Una tarea a la vez, en este orden. La cola solo entrega la siguiente al coordinador cuando el departamento está libre; el plan sigue esperando tu aprobación.",
    pausedTitle:"La cola está en pausa",pausedWhy:(reason:string)=>reason,pausedResume:"Cuando lo hayas resuelto, reanuda: seguirá con la siguiente tarea, no repetirá la que falló.",
    policy:"Cuándo avanza",policyFinish:"Al terminar una tarea con éxito",policyReview:"Tras revisar sus criterios de aceptación",policyNote:"Con revisión, una tarea terminada espera tus veredictos; si marcas un criterio como no cumplido, la cola se pausa.",
    loading:"Cargando la cola…",failed:"No se pudo cargar la cola.",retry:"Reintentar",stale:"No se pudo actualizar: se muestra lo último que se cargó.",
    emptyTitle:"No hay nada en la cola",emptyBody:"Elige un borrador del backlog y envíalo a la cola. Guardar un borrador no la mueve.",goBacklog:"Ir al backlog",
    nothingRunning:"Nada en curso ahora.",nothingNext:"No hay tareas esperando.",
    viewTask:"Ver la tarea",answer:"Responder en el chat",planReady:"El plan está listo y espera tu aprobación.",reviewPlan:"Revisar el plan",position:(n:number)=>`Lugar ${n}`,
    moveUp:(t:string)=>`Subir «${t}»`,moveDown:(t:string)=>`Bajar «${t}»`,remove:(t:string)=>`Retirar «${t}» de la cola`,removeShort:"Retirar",
    moved:(t:string,n:number)=>`«${t}» pasó al lugar ${n}.`,removed:(t:string)=>`«${t}» salió de la cola. Su borrador sigue en el backlog.`,
    changed:"El borrador cambió después de enviarlo. Esta entrada usará la versión enviada.",update:"Usar la versión nueva",
    criteria:(n:number)=>n===0?"sin criterios":n===1?"1 criterio":`${n} criterios`,via:(name:string)=>`desde ${name}`,simulated:"simulado",live:"real",
    stageLine:{waiting:"Espera su turno.",planning:"El coordinador está preparando el plan.",needsAnswer:"El coordinador necesita una respuesta tuya para planificar. Esta tarea espera; las demás siguen.",planDraft:"El plan está listo y espera tu aprobación. La cola no avanza hasta que lo apruebes.",running:"Los agentes están trabajando.",approval:"Un agente espera tu permiso. La cola espera.",needsYou:"Un paso falló. Reintenta o detén la tarea; la cola está en pausa.",acceptance:"La tarea terminó. Revisa sus criterios de aceptación para que la cola siga.",interrupted:"La app se cerró durante la tarea. Se reanuda sola, o puedes decidir en la tarea."} as Record<string,string>,
    reasonLine:(reason:string|null)=>reason?`Motivo: ${reason}`:"",
  },
  en:{
    title:"Queue",running:"Running",next:"Up next",recent:"Recently finished",
    pause:"Pause the queue",resume:"Resume the queue",paused:"Paused",
    pauseHint:"A running task finishes; the next one does not start until you resume.",
    sub:"One task at a time, in this order. The queue only hands the next one to the coordinator when the department is free; the plan still waits for your approval.",
    pausedTitle:"The queue is paused",pausedWhy:(reason:string)=>reason,pausedResume:"When you have dealt with it, resume: it continues with the next task and does not repeat the one that failed.",
    policy:"When it moves on",policyFinish:"When a task finishes successfully",policyReview:"After you review its acceptance criteria",policyNote:"With review, a finished task waits for your verdicts; if you mark a criterion as not met, the queue pauses.",
    loading:"Loading the queue…",failed:"The queue could not be loaded.",retry:"Retry",stale:"Could not refresh: showing what was loaded last.",
    emptyTitle:"Nothing in the queue",emptyBody:"Pick a draft from the backlog and send it to the queue. Saving a draft does not move it.",goBacklog:"Go to the backlog",
    nothingRunning:"Nothing running now.",nothingNext:"No tasks waiting.",
    viewTask:"View task",answer:"Answer in the chat",planReady:"The plan is ready and waits for your approval.",reviewPlan:"Review the plan",position:(n:number)=>`Place ${n}`,
    moveUp:(t:string)=>`Move “${t}” up`,moveDown:(t:string)=>`Move “${t}” down`,remove:(t:string)=>`Remove “${t}” from the queue`,removeShort:"Remove",
    moved:(t:string,n:number)=>`“${t}” moved to place ${n}.`,removed:(t:string)=>`“${t}” left the queue. Its draft is still in the backlog.`,
    changed:"The draft changed after it was sent. This entry will use the version that was sent.",update:"Use the new version",
    criteria:(n:number)=>n===0?"no criteria":n===1?"1 criterion":`${n} criteria`,via:(name:string)=>`from ${name}`,simulated:"simulated",live:"live",
    stageLine:{waiting:"Waiting its turn.",planning:"The coordinator is preparing the plan.",needsAnswer:"The coordinator needs an answer from you to plan. This task waits; the others go on.",planDraft:"The plan is ready and waits for your approval. The queue does not move until you approve it.",running:"The agents are working.",approval:"An agent is waiting for your permission. The queue waits.",needsYou:"A step failed. Retry or stop the task; the queue is paused.",acceptance:"The task finished. Review its acceptance criteria so the queue can continue.",interrupted:"The app closed during the task. It resumes by itself, or you can decide in the task."} as Record<string,string>,
    reasonLine:(reason:string|null)=>reason?`Reason: ${reason}`:"",
  },
};
type Copy=typeof copy.es;
const POLL_MS=3000;

function useQueue(departmentId:string,open:boolean){
  const [state,setState]=useState<{status:"loading"|"ready"|"error";view:QueueView|null;stale:boolean}>({status:"loading",view:null,stale:false});
  const seq=useRef(0);
  const load=useCallback(async()=>{
    const mine=++seq.current;
    try{const view=await queueState(departmentId);if(mine===seq.current)setState({status:"ready",view,stale:false})}
    catch{if(mine===seq.current)setState(s=>s.view?{...s,stale:true}:{status:"error",view:null,stale:false})}
  },[departmentId]);
  useEffect(()=>{if(!open)return;load();const timer=window.setInterval(()=>{if(backgroundPollAllowed()&&document.visibilityState==="visible")load()},POLL_MS);return()=>{seq.current++;window.clearInterval(timer)}},[open,load]);
  /** An answer to an action is newer than any read in flight. */
  const adopt=useCallback((view:QueueView)=>{seq.current++;setState({status:"ready",view,stale:false})},[]);
  return {...state,reload:load,adopt};
}

function Meta({entry,c,language}:{entry:QueueEntry;c:Copy;language:Language}){
  return <span className={styles.rowMeta}><StatusChip state={entry.stage} language={language}/><span>{c.criteria(entry.criteriaCount)}</span><span>{entry.mode==="live"?c.live:c.simulated}</span>{entry.origin!=="app"&&<span>{c.via(entry.tokenName??"MCP")}</span>}</span>;
}

function pauseText(language:Language,reason:string|null):string{
  if(!reason)return "";
  return words[language].pause[reason]??reason;
}

export function Queue({departmentId,departmentName,language,open,onOpenTask,onOpenPlan,onOpenQuestion,onOpenBacklog,onChanged}:{departmentId:string;departmentName:string;language:Language;open:boolean;onOpenTask:(taskId:string)=>void;onOpenPlan:()=>void;onOpenQuestion:()=>void;onOpenBacklog:()=>void;onChanged:()=>void}){
  const c=copy[language];
  const q=useQueue(departmentId,open);
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState("");
  const [note,setNote]=useState("");
  const view=q.view;
  const root=useRef<HTMLDivElement>(null);
  const pendingFocus=useRef<string|null>(null);
  // Restore focus after React has rendered the reordered rows and enabled their buttons.
  useLayoutEffect(()=>{
    if(busy||!pendingFocus.current)return;
    const target=root.current?.querySelector<HTMLButtonElement>(`[data-entry-action="${CSS.escape(pendingFocus.current)}"]`);
    if(target&&!target.disabled){target.focus();pendingFocus.current=null}
  },[busy,view]);
  async function act(work:()=>Promise<QueueView>,message?:string,focus?:string){
    setBusy(true);setError("");setNote("");
    try{const next=await work();q.adopt(next);if(message)setNote(message);onChanged();if(focus)pendingFocus.current=focus}
    catch(err){const code=errorCode(err);setError(errorText(language,code));void q.reload()}
    finally{setBusy(false)}
  }
  if(q.status==="loading")return <div className={styles.root}><p className={styles.sub} role="status">{c.loading}</p></div>;
  if(q.status==="error"||!view)return <div className={styles.root}><div className={styles.empty}><p role="alert">{c.failed}</p><button type="button" className={styles.secondary} onClick={()=>void q.reload()}>{c.retry}</button></div></div>;
  const empty=!view.running&&view.pending.length===0;
  const running=view.running;
  const attention=needsPerson(view);
  return <div className={styles.root} ref={root}>
    <div className={styles.bar}>
      <h3>{c.title}<small>{departmentName}</small></h3>
      {view.paused
        ?<button type="button" className={styles.primary} disabled={busy} onClick={()=>void act(()=>queueResume(departmentId))}><Glyph name="running"/>{c.resume}</button>
        :<button type="button" className={styles.secondary} disabled={busy} onClick={()=>void act(()=>queuePause(departmentId))} aria-describedby="queue-pause-hint"><Glyph name="pause"/>{c.pause}</button>}
    </div>
    <p className={styles.sub} id="queue-pause-hint">{view.paused?c.pausedResume:`${c.sub} ${c.pauseHint}`}</p>
    {view.paused&&<div className={styles.notice} data-tone="warn" role="status"><p style={{margin:0}}><strong>{c.pausedTitle}.</strong> {view.pauseReason?c.pausedWhy(pauseText(language,view.pauseReason)):""}</p></div>}
    {q.stale&&<p className={styles.sub} role="status">{c.stale}</p>}
    {error&&<p className={styles.notice} data-tone="danger" role="alert">{error}</p>}
    {note&&<p className={styles.notice} data-tone="info" role="status">{note}</p>}
    <div className={styles.queueLayout}>
    {empty&&<div className={styles.empty}><p><strong>{c.emptyTitle}</strong></p><p>{c.emptyBody}</p><button type="button" className={styles.primary} onClick={onOpenBacklog}>{c.goBacklog}</button></div>}
    {!empty&&<div className={styles.stack}>
      <section className={styles.group} aria-labelledby="queue-running"><h4 id="queue-running">{c.running}</h4>
        {running?<ul className={styles.entries}><li className={styles.entry} data-tone={stageTone(running.stage)} data-running="true" data-state={running.stage}>
          <span className={styles.position} aria-hidden="true"><Glyph name="running"/></span>
          <div className={styles.entryBody}><span className={styles.entryTitle}>{running.title}</span><Meta entry={running} c={c} language={language}/><span className={styles.entryLine}>{c.stageLine[running.stage]??""}</span></div>
          <div className={styles.entryActions}>
            {running.stage==="planDraft"&&<button type="button" className={styles.primary} onClick={onOpenPlan}><Glyph name="plan"/>{c.reviewPlan}</button>}
            {running.taskId&&running.stage!=="planDraft"&&<button type="button" className={attention?styles.primary:styles.secondary} onClick={()=>onOpenTask(running.taskId!)}><Glyph name="eye"/>{c.viewTask}</button>}
          </div>
          {running.changed&&<p className={`${styles.notice} ${styles.entryWide}`} data-tone="info" role="note">{c.changed}</p>}
        </li></ul>:<p className={styles.sub}>{c.nothingRunning}</p>}
      </section>
      <section className={styles.group} aria-labelledby="queue-next"><h4 id="queue-next">{c.next} <span className={styles.rowMeta}>({view.pending.length})</span></h4>
        {view.pending.length?<ol className={styles.entries}>{view.pending.map((e,i)=><li key={e.id} className={styles.entry} data-tone={e.stage==="waiting"?"neutral":stageTone(e.stage)} data-state={e.stage}>
          <span className={styles.position} aria-label={c.position(i+1)}>{i+1}</span>
          <div className={styles.entryBody}><span className={styles.entryTitle}>{e.title}</span><Meta entry={e} c={c} language={language}/>{e.stage!=="waiting"&&<span className={styles.entryLine}>{e.stage==="planDraft"?c.planReady:c.stageLine[e.stage]??""}</span>}</div>
          <div className={styles.entryActions}>
            {e.stage==="needsAnswer"&&<button type="button" className={styles.primary} onClick={onOpenQuestion}>{c.answer}</button>}
            {e.stage==="planDraft"&&<button type="button" className={styles.primary} onClick={onOpenPlan}><Glyph name="plan"/>{c.reviewPlan}</button>}
            <button type="button" className={styles.iconButton} data-entry-action={`${e.id}:up`} disabled={busy||moveTarget(i,"up",view.pending.length)===null} aria-label={c.moveUp(e.title)} title={c.moveUp(e.title)} onClick={()=>void act(()=>queueMove(departmentId,e.id,i-1),c.moved(e.title,i),`${e.id}:${i-1===0?"down":"up"}`)}><Glyph name="up"/></button>
            <button type="button" className={styles.iconButton} data-entry-action={`${e.id}:down`} disabled={busy||moveTarget(i,"down",view.pending.length)===null} aria-label={c.moveDown(e.title)} title={c.moveDown(e.title)} onClick={()=>void act(()=>queueMove(departmentId,e.id,i+1),c.moved(e.title,i+2),`${e.id}:${i+1===view.pending.length-1?"up":"down"}`)}><Glyph name="down"/></button>
            {!e.planId&&<button type="button" className={styles.secondary} disabled={busy} aria-label={c.remove(e.title)} onClick={()=>void act(()=>queueRemove(departmentId,e.id),c.removed(e.title))}><Glyph name="close"/>{c.removeShort}</button>}
          </div>
          {e.changed&&e.stage==="waiting"&&<div className={`${styles.notice} ${styles.entryWide}`} data-tone="info" role="note"><p style={{margin:0}}>{c.changed}</p><div className={styles.actions}><button type="button" className={styles.secondary} disabled={busy} onClick={()=>void act(()=>queueRefresh(departmentId,e.id))}><Glyph name="refresh"/>{c.update}</button></div></div>}
        </li>)}</ol>:<p className={styles.sub}>{c.nothingNext}</p>}
      </section>
    </div>}
    <aside className={styles.settings}>
    <div className={styles.policy}>
      <label htmlFor="queue-policy">{c.policy}</label>
      <select id="queue-policy" value={view.policy} disabled={busy} onChange={e=>void act(()=>queuePolicy(departmentId,e.target.value as QueuePolicy))}><option value="finish">{c.policyFinish}</option><option value="review">{c.policyReview}</option></select>
    </div>
    <p className={styles.sub}>{c.policyNote}</p>
    </aside>
    </div>
    {view.recent.length>0&&<details className={styles.details}><summary>{c.recent} ({view.recent.length})</summary>
      <ul className={styles.recent}>{view.recent.map(e=><li key={e.id}><StatusChip state={e.state==="done"?"done":e.state==="removed"?"removed":e.state==="cancelled"?"cancelled":"failed"} language={language}/><span>{e.title}</span><span className={styles.rowMeta}>{relative(language,e.finishedAt??e.updatedAt)}{e.reason?` · ${pauseText(language,e.reason)}`:""}</span></li>)}</ul>
    </details>}
  </div>;
}
