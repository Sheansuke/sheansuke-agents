import React,{useEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {flowSummary} from "./api";
import {markActiveSeen,needsAttention,seedSeen,signalOf,type DepartmentSignal,type DepartmentSummary,type SeenFlows} from "./departments";
import {backgroundPollAllowed} from "../../notifications/ui/notify";

/** Every department reports its state (flow working, waiting for an approval, stopped on a failure, finished and not
 * opened yet) in the department switcher and in a sign in the scene, so several departments can work at once. */
const POLL_MS=2000;
const SEEN_KEY="department-flow-seen";
const copy={
  es:{running:(done:number,total:number)=>`trabajando ${done}/${total}`,approval:(n:number)=>n===1?"espera aprobación":`${n} aprobaciones`,failed:"se detuvo",done:"terminó",plan:"plan listo",question:"espera tu respuesta",
    others:"Otros departamentos",open:(name:string)=>`Abrir ${name}`,attention:"Hay departamentos que te necesitan"},
  en:{running:(done:number,total:number)=>`working ${done}/${total}`,approval:(n:number)=>n===1?"needs approval":`${n} approvals`,failed:"stopped",done:"finished",plan:"plan ready",question:"needs your answer",
    others:"Other departments",open:(name:string)=>`Open ${name}`,attention:"Some departments need you"},
};
const ICONS:Record<DepartmentSignal,string>={running:"◐",approval:"🔐",question:"?",plan:"📋",failed:"✕",done:"✓"};

function loadSeen():SeenFlows|null{try{const saved=JSON.parse(localStorage.getItem(SEEN_KEY)??"null");return saved&&typeof saved==="object"?saved:null}catch{return null}}
function saveSeen(seen:SeenFlows){try{localStorage.setItem(SEEN_KEY,JSON.stringify(seen))}catch{/* kept for this session only */}}

/** Polls the status of all departments. The active department's finished flow is marked seen (its delivery is on
 * screen); the others keep their "finished" sign until they are opened. */
export function useDepartmentsStatus(activeDepartment:string){
  const [summaries,setSummaries]=useState<DepartmentSummary[]|null>(null);
  const [seen,setSeen]=useState<SeenFlows|null>(loadSeen);
  const alive=useRef(true);
  useEffect(()=>{
    alive.current=true;
    const poll=async()=>{try{const r=await flowSummary();if(alive.current)setSummaries(r.departments)}catch{/* engine restarting: keep what is shown */}};
    void poll();
    const timer=setInterval(()=>{if(backgroundPollAllowed())void poll()},POLL_MS);
    return()=>{alive.current=false;clearInterval(timer)};
  },[]);
  useEffect(()=>{
    if(!summaries)return;
    const base=seen??seedSeen(summaries);
    const next=activeDepartment?markActiveSeen(base,summaries,activeDepartment):base;
    if(next!==seen){setSeen(next);saveSeen(next)}
  },[summaries,activeDepartment]);
  const signal=(id:string):DepartmentSignal|null=>{const s=summaries?.find(x=>x.departmentId===id);return s&&seen?signalOf(s,seen[id]):null};
  return {summaries,signal,summary:(id:string)=>summaries?.find(x=>x.departmentId===id),
    /** Another department asks for the user (approval, failure or a delivery not opened yet). */
    othersNeedYou:(summaries??[]).some(s=>s.departmentId!==activeDepartment&&needsAttention(signal(s.departmentId))),
    /** Refreshes now (after starting a flow or answering an approval). */
    refresh:async()=>{try{const r=await flowSummary();setSummaries(r.departments)}catch{/* next poll */}}};
}
export type DepartmentsStatus=ReturnType<typeof useDepartmentsStatus>;

/** The style of a signal: a question uses the "needs you" colors of an approval; its icon and words are its own. */
const look=(signal:DepartmentSignal)=>`is-${signal==="question"?"approval":signal}`;
function signalText(signal:DepartmentSignal,summary:DepartmentSummary|undefined,language:Language){
  const c=copy[language];
  if(signal==="running")return c.running(summary?.flow?.done??0,summary?.flow?.total??0);
  if(signal==="approval")return c.approval(summary?.approvals.length??1);
  if(signal==="plan")return c.plan;
  if(signal==="question")return c.question;
  return signal==="failed"?c.failed:c.done;
}

/** Small mark next to a department's name (switcher list). Nothing when the department has nothing to report. */
export function DepartmentSignalBadge({status,departmentId,language}:{status:DepartmentsStatus;departmentId:string;language:Language}){
  const signal=status.signal(departmentId);
  if(!signal)return null;
  return <span className={`department-signal ${look(signal)}`}><span aria-hidden="true">{ICONS[signal]}</span> {signalText(signal,status.summary(departmentId),language)}</span>;
}
/** Dot on the closed switcher when another department needs the user. */
export function DepartmentAttentionDot({status,language}:{status:DepartmentsStatus;language:Language}){
  if(!status.othersNeedYou)return null;
  return <span className="department-attention-dot" role="img" aria-label={copy[language].attention} title={copy[language].attention}/>;
}

/** Sign in the scene listing the other departments that are working or report something; each opens its department. */
export function OtherDepartmentsSign({status,departments,activeDepartment,language,disabled,onOpen}:{status:DepartmentsStatus;departments:{id:string;name:string}[];activeDepartment:string;language:Language;disabled?:boolean;onOpen:(id:string)=>void}){
  const c=copy[language];
  const items=departments.filter(d=>d.id!==activeDepartment).map(d=>({department:d,signal:status.signal(d.id)})).filter((x):x is {department:{id:string;name:string};signal:DepartmentSignal}=>x.signal!==null);
  if(!items.length)return null;
  return <nav className="other-departments-sign" aria-label={c.others}>
    <small>{c.others}</small>
    <ul>{items.map(({department,signal})=><li key={department.id}><button type="button" className={look(signal)} disabled={disabled} title={c.open(department.name)} aria-label={`${c.open(department.name)}: ${signalText(signal,status.summary(department.id),language)}`} onClick={()=>onOpen(department.id)}>
      <span aria-hidden="true">{ICONS[signal]}</span> <b>{department.name}</b> · {signalText(signal,status.summary(department.id),language)}
    </button></li>)}</ul>
  </nav>;
}
