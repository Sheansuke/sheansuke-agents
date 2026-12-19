import React,{useEffect,useState} from "react";
import type {Language} from "../../../web/types";
import {taskBoard} from "../../tasks";
import type {Board} from "../../tasks";
import styles from "./Operations.module.css";

type Group="attention"|"approve"|"inbox"|"running";
const groups:Group[]=["attention","approve","inbox","running"];
const labels={
  es:{title:"Trabajo en curso",note:"Estado de todos los departamentos. Los agentes siguen trabajando en segundo plano.",refresh:"Actualizar trabajo",loading:"Consultando tareas…",error:"No se pudo actualizar el trabajo.",stale:"Se muestran los últimos datos disponibles.",empty:"No hay elementos en esta categoría.",shown:(n:number,total:number)=>`Mostrando ${n} de ${total}`,groups:{attention:"En pausa",approve:"Por aprobar",inbox:"Inbox MCP",running:"En curso"},steps:(n:number,total:number)=>`${n}/${total} pasos`,open:"Abrir tarea",openInbox:"Abrir Inbox"},
  en:{title:"Current work",note:"All departments. Agents keep working in the background.",refresh:"Refresh work",loading:"Loading tasks…",error:"Could not refresh work.",stale:"Showing the last available data.",empty:"No items in this category.",shown:(n:number,total:number)=>`Showing ${n} of ${total}`,groups:{attention:"Paused",approve:"Awaiting approval",inbox:"MCP Inbox",running:"Running"},steps:(n:number,total:number)=>`${n}/${total} steps`,open:"Open task",openInbox:"Open Inbox"}
};

/** Read the same engine-owned board used by Tasks. No approvals or execution happen here. */
export function Operations({language,open,onOpenTask}:{language:Language;open:boolean;onOpenTask:(department:string,target:{task:string}|"inbox")=>void}){
  const c=labels[language];
  const [board,setBoard]=useState<Board|null>(null);
  const [error,setError]=useState(false);
  const [loading,setLoading]=useState(false);
  const [selected,setSelected]=useState<Group>("attention");
  const [refresh,setRefresh]=useState(0);
  useEffect(()=>{
    if(!open)return;
    let alive=true;
    let busy=false;
    const load=()=>{
      if(busy||document.hidden)return;
      busy=true;setLoading(true);
      taskBoard(5,1).then(data=>{if(alive){setBoard(data);setError(false)}})
        .catch(()=>{if(alive)setError(true)})
        .finally(()=>{busy=false;if(alive)setLoading(false)});
    };
    load();
    const timer=window.setInterval(load,15000);
    document.addEventListener("visibilitychange",load);
    return()=>{alive=false;window.clearInterval(timer);document.removeEventListener("visibilitychange",load)};
  },[open,refresh]);
  const column=(id:Group)=>board?.columns.find(col=>col.id===id);
  const count=(id:Group)=>id==="inbox"?board?.inbox.length??0:column(id)?.total??0;
  const items=column(selected)?.items??[];
  return <section className={styles.panel} aria-labelledby="dash-operations-title" aria-busy={loading}>
    <header className={styles.header}>
      <div><h3 id="dash-operations-title">{c.title}</h3><p>{c.note}</p></div>
      <button type="button" className="alt compact" disabled={loading} onClick={()=>setRefresh(n=>n+1)}>{c.refresh}</button>
    </header>
    {!board&&loading&&<p role="status">{c.loading}</p>}
    {error&&<p role="alert">{c.error} {board&&c.stale}</p>}
    {board&&<>
      <div className={styles.groups} role="group" aria-label={c.title}>
        {groups.map(id=><button key={id} type="button" className={styles.group} aria-pressed={selected===id} onClick={()=>setSelected(id)}>
          <span>{c.groups[id]}</span><strong>{count(id)}</strong>
        </button>)}
      </div>
      {count(selected)===0?<p className={styles.empty}>{c.empty}</p>:<>
        <ul className={styles.list}>
          {selected==="inbox"?board.inbox.slice(0,5).map(item=><li key={item.id}>
            <div><strong>{item.title}</strong><small>{item.departmentName}</small></div>
            <button type="button" className="alt compact" onClick={()=>onOpenTask(item.departmentId,"inbox")}>{c.openInbox}</button>
          </li>):items.map(item=><li key={item.departmentId+":"+item.id}>
            <div><strong>{item.title}</strong><small>{item.departmentName??item.departmentId} · {c.steps(item.stepsDone,item.stepsTotal)}</small></div>
            <button type="button" className="alt compact" onClick={()=>onOpenTask(item.departmentId,{task:item.id})}>{c.open}</button>
          </li>)}
        </ul>
        {count(selected)>5&&<p className={styles.empty}>{c.shown(selected==="inbox"?Math.min(5,board.inbox.length):items.length,count(selected))}</p>}
      </>}
    </>}
  </section>;
}
