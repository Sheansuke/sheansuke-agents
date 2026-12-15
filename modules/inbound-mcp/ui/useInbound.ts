import {useCallback,useEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {backgroundPollAllowed,notify} from "../../notifications";
import {inboundOverview} from "./api";
import {callersLabel,newActivity,newPending} from "./logic";
import type {InboundOverview} from "./types";

const CHANGED="sheansuke-inbound-changed";
/** Tells every watcher (the header indicator, the badge of the Tasks button) that the settings or the Inbox changed. */
export const inboundChanged=()=>window.dispatchEvent(new Event(CHANGED));

/** The server's state, polled while the app is open: whether it runs (the "MCP on" indicator) and how many items wait in each Inbox.
 *  It polls only while the page is visible, or hidden with notifications on. */
export function useInboundOverview(pollMs=5000){
  const [overview,setOverview]=useState<InboundOverview|null>(null);
  const alive=useRef(true);
  const refresh=useCallback(async()=>{try{const next=await inboundOverview();if(alive.current)setOverview({...next,proposalsPending:next.proposalsPending??[]})}catch{/* engine restarting: keep what is shown */}},[]);
  useEffect(()=>{
    alive.current=true;void refresh();
    const timer=window.setInterval(()=>{if(backgroundPollAllowed())void refresh()},pollMs);
    const onChanged=()=>void refresh();
    // Coming back to the tab or the window shows what happened meanwhile at once (timers of hidden tabs run late).
    const onVisible=()=>{if(document.visibilityState==='visible')void refresh()};
    window.addEventListener(CHANGED,onChanged);window.addEventListener('focus',onChanged);document.addEventListener('visibilitychange',onVisible);
    return()=>{alive.current=false;window.clearInterval(timer);window.removeEventListener(CHANGED,onChanged);window.removeEventListener('focus',onChanged);document.removeEventListener('visibilitychange',onVisible)};
  },[refresh,pollMs]);
  return {overview,refresh};
}

const notice={
  es:{title:(dept:string)=>dept?`Tareas esperando · ${dept}`:"Tareas esperando",body:(n:number,callers:string)=>`${n} ${n===1?"tarea espera":"tareas esperan"} en la bandeja, de ${callers}. Acéptalas o recházalas en Tareas.`,
    activityTitle:(token:string)=>`Otra herramienta dio órdenes · ${token}`,
    activityBody:(g:{created:number;tasks:number;changes:number})=>[g.created?`${g.created} ${g.created===1?"departamento o agente creado":"departamentos o agentes creados"}`:"",g.tasks?`${g.tasks} ${g.tasks===1?"tarea enviada":"tareas enviadas"}`:"",g.changes?`${g.changes} ${g.changes===1?"cambio propuesto":"cambios propuestos"}`:""].filter(Boolean).join(" · "),
    changesTitle:(dept:string)=>dept?`Cambios esperando tu aprobación · ${dept}`:"Cambios esperando tu aprobación",changesBody:(n:number,callers:string)=>`${n} ${n===1?"cambio propuesto":"cambios propuestos"} por ${callers} ${n===1?"espera":"esperan"} tu Aplicar en Tareas.`},
  en:{title:(dept:string)=>dept?`Tasks waiting · ${dept}`:"Tasks waiting",body:(n:number,callers:string)=>`${n} ${n===1?"task is":"tasks are"} waiting in the Inbox, from ${callers}. Accept or reject them in Tasks.`,
    activityTitle:(token:string)=>`Another tool sent commands · ${token}`,
    activityBody:(g:{created:number;tasks:number;changes:number})=>[g.created?`${g.created} ${g.created===1?"department or agent created":"departments or agents created"}`:"",g.tasks?`${g.tasks} ${g.tasks===1?"task sent":"tasks sent"}`:"",g.changes?`${g.changes} ${g.changes===1?"change proposed":"changes proposed"}`:""].filter(Boolean).join(" · "),
    changesTitle:(dept:string)=>dept?`Changes waiting for your approval · ${dept}`:"Changes waiting for your approval",changesBody:(n:number,callers:string)=>`${n} ${n===1?"change":"changes"} proposed by ${callers} ${n===1?"is":"are"} waiting for your Apply in Tasks.`},
};
/** A desktop notification when a department's Inbox gets a new request, or a new change waits for the user's Apply (never on the first read: what was
 *  already waiting is not news). Same rules as every notification: the "approval" switch, and nothing while the user is looking at the app, except
 *  when the Tasks drawer of that department is closed (or it is another department): then nothing on screen shows it but a small badge. One
 *  notification covers everything that arrived together. */
export function useInboundNotifications({language,overview,departmentName,activeDepartment,tasksOpen}:{language:Language;overview:InboundOverview|null;departmentName:(id:string)=>string;activeDepartment:string;tasksOpen:boolean}){
  const lastLog=useRef<number|null>(null);
  const seen=useRef<{items:Map<string,number>;changes:Map<string,number>}|null>(null);
  const active=useRef(activeDepartment);active.current=activeDepartment;
  const drawer=useRef(tasksOpen);drawer.current=tasksOpen;
  useEffect(()=>{
    if(!overview)return;
    const now={items:new Map(overview.pending.map(p=>[p.departmentId,p.count])),changes:new Map((overview.proposalsPending??[]).map(p=>[p.departmentId,p.count]))};
    if(seen.current){
      const c=notice[language];
      const looking=(department:string)=>department===active.current&&drawer.current;
      for(const p of newPending(seen.current.items,overview.pending))notify("approval",c.title(departmentName(p.departmentId)),c.body(p.count,callersLabel(p.callers)),{tag:"inbound-"+p.departmentId,otherDepartment:!looking(p.departmentId)});
      for(const p of newPending(seen.current.changes,overview.proposalsPending??[]))notify("approval",c.changesTitle(departmentName(p.departmentId)),c.changesBody(p.count,callersLabel(p.callers)),{tag:"inbound-changes-"+p.departmentId,otherDepartment:!looking(p.departmentId)});
    }
    seen.current=now;
    // Another tool changed things on its own (created agents, or sent tasks/changes that apply without waiting): one notification per token per
    // look, so a burst is one toast. Never on the first read. Own switch ("inbound"); nothing for reads or for items waiting in the Inbox.
    const log=overview.log??[];
    if(lastLog.current===null)lastLog.current=log.reduce((m,r)=>Math.max(m,r.id),0);
    else{
      const {last,groups}=newActivity(lastLog.current,log);
      lastLog.current=last;
      const c=notice[language];
      for(const g of groups)notify("inbound",c.activityTitle(g.token),c.activityBody(g),{tag:"inbound-activity-"+g.token,otherDepartment:true});
    }
  },[overview]);
}
