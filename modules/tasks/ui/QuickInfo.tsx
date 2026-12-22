import {useCallback,useEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {backgroundPollAllowed} from "../../notifications";
import {queueState} from "./backlogApi";
import type {QueueView} from "./backlogApi";
import {listTasks} from "./api";
import type {TaskItem} from "./types";
import {pickActive,queueSummary,responsibleAgents,stagePosition,stepProgress} from "./quickInfoView";
import {Glyph,words} from "./BacklogParts";
import styles from "./QuickInfo.module.css";

/** Quick info under the office: the task in progress and the queue, read from what the engine already keeps (derived tasks and the queue view).
 *  It owns no state of the work and starts nothing: both buttons open the existing Task detail and Queue. */
const copy={
  es:{
    region:"Resumen rápido",task:"Tarea en curso",queue:"Cola",
    viewTask:"Ver tarea",viewQueue:"Ver cola",viewTaskNamed:(t:string)=>`Ver tarea: ${t}`,
    idle:"Sin actividad",idleBody:"Cuando una tarea empiece, la verás aquí.",
    stage:(n:number,total:number)=>`Etapa ${n} de ${total}`,steps:(done:number,total:number)=>`${done} de ${total} pasos`,
    progressLabel:(title:string)=>`Progreso de ${title}`,
    pending:(n:number)=>n===1?"1 pendiente":`${n} pendientes`,next:"Siguiente",nothingNext:"No hay tareas esperando.",
    active:"Activa",paused:"En pausa",
    loading:"Cargando…",failed:"No se pudo cargar el resumen.",retry:"Reintentar",stale:"Mostrando lo último cargado.",
    paused2:"Necesita tu decisión",
  },
  en:{
    region:"Quick info",task:"Task in progress",queue:"Queue",
    viewTask:"View task",viewQueue:"View queue",viewTaskNamed:(t:string)=>`View task: ${t}`,
    idle:"No activity",idleBody:"When a task starts, you will see it here.",
    stage:(n:number,total:number)=>`Stage ${n} of ${total}`,steps:(done:number,total:number)=>`${done} of ${total} steps`,
    progressLabel:(title:string)=>`Progress of ${title}`,
    pending:(n:number)=>n===1?"1 pending":`${n} pending`,next:"Up next",nothingNext:"No tasks waiting.",
    active:"Active",paused:"Paused",
    loading:"Loading…",failed:"The summary could not be loaded.",retry:"Retry",stale:"Showing what was loaded last.",
    paused2:"Needs your decision",
  },
};

const POLL_MS=5000;
type Data={queue:QueueView;tasks:TaskItem[]};
/** Two reads, both read-only. A failed refresh keeps the last numbers; an answer that arrives after a newer request is ignored. */
function useQuickInfo(departmentId:string){
  const [data,setData]=useState<Data|null>(null);
  const [failed,setFailed]=useState(false);
  const seq=useRef(0);
  const load=useCallback(async()=>{
    const mine=++seq.current;
    try{
      const [queue,list]=await Promise.all([queueState(departmentId),listTasks(departmentId,"all",0,20)]);
      if(mine===seq.current){setData({queue,tasks:list.items});setFailed(false)}
    }catch{if(mine===seq.current)setFailed(true)}
  },[departmentId]);
  useEffect(()=>{
    setData(null);setFailed(false);void load();
    const timer=window.setInterval(()=>{if(backgroundPollAllowed()&&document.visibilityState==="visible")void load()},POLL_MS);
    return()=>{seq.current++;window.clearInterval(timer)};
  },[load]);
  return {data,failed,reload:load};
}

export function QuickInfo({departmentId,language,onOpenTask,onOpenQueue}:{departmentId:string;language:Language;onOpenTask:(taskId:string)=>void;onOpenQueue:()=>void}){
  const c=copy[language];
  const {data,failed,reload}=useQuickInfo(departmentId);
  const active=data?pickActive(data.tasks,data.queue):null;
  const queue=data?queueSummary(data.queue):null;
  const taskId=active?.kind==="task"?active.task.id:active?.entry.taskId??active?.entry.planId??null;
  return <section className={styles.root} aria-label={c.region} data-quick-info=""><div className={styles.grid}>
    {!data?<p className={styles.status} role="status">{failed?<>{c.failed} <button type="button" className={styles.link} onClick={()=>void reload()}>{c.retry}</button></>:c.loading}</p>:<>
      <article className={styles.panel} aria-labelledby="quick-task-title" data-kind="task">
        <h3 id="quick-task-title" className={styles.heading}><Glyph name="running"/>{c.task}</h3>
        {active?<TaskBody active={active} language={language}/>:<p className={styles.empty}><strong>{c.idle}</strong><span>{c.idleBody}</span></p>}
        {active&&taskId&&<button type="button" className={styles.action} aria-label={c.viewTaskNamed(active.kind==="task"?active.title:active.entry.title)} onClick={()=>onOpenTask(taskId)}>{c.viewTask}</button>}
      </article>
      <article className={styles.panel} aria-labelledby="quick-queue-title" data-kind="queue">
        <h3 id="quick-queue-title" className={styles.heading}><Glyph name="list"/>{c.queue}</h3>
        {queue&&<>
          <p className={styles.queueLine}>
            <strong className={styles.count}>{c.pending(queue.pending)}</strong>
            <span className={styles.state} data-state={queue.paused?"paused":"active"}><Glyph name={queue.paused?"pause":"running"}/>{queue.paused?c.paused:c.active}</span>
          </p>
          <p className={styles.next}>{queue.next?<><span className={styles.label}>{c.next}</span><span className={styles.title} title={queue.next.title}>{queue.next.title}</span></>:<span className={styles.label}>{c.nothingNext}</span>}</p>
        </>}
        <button type="button" className={styles.action} onClick={onOpenQueue}>{c.viewQueue}</button>
      </article>
      {failed&&<p className={styles.status} role="status">{c.stale}</p>}
    </>}
  </div></section>;
}

function TaskBody({active,language}:{active:NonNullable<ReturnType<typeof pickActive>>;language:Language}){
  const c=copy[language];
  if(active.kind==="entry"){
    const {entry}=active;
    return <>
      <p className={styles.title} title={entry.title}>{entry.title}</p>
      <p className={styles.meta}>{words[language].status[entry.stage]??entry.stage}</p>
    </>;
  }
  const {task,title}=active;
  const stage=stagePosition(task),progress=stepProgress(task),agents=responsibleAgents(task);
  const meta=[task.status==="paused"?c.paused2:null,stage?c.stage(stage.current,stage.total):null,agents.length?agents.join(", "):null].filter(Boolean).join(" · ");
  return <>
    <p className={styles.title} title={title}>{title}</p>
    {meta&&<p className={styles.meta}>{meta}</p>}
    {progress&&<div className={styles.progress}>
      <progress value={progress.done} max={progress.total} aria-label={c.progressLabel(title)} aria-valuetext={c.steps(progress.done,progress.total)}/>
      <span className={styles.label}>{c.steps(progress.done,progress.total)}</span>
    </div>}
  </>;
}
