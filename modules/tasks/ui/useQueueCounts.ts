import {useCallback,useEffect,useRef,useState} from "react";
import {backgroundPollAllowed} from "../../notifications";
import {backlogCounts} from "./backlogApi";
import type {Counts} from "./backlogApi";

const POLL_MS=5000;
/** The numbers on the Backlog and Queue tabs. They only read; a failed read keeps the last numbers. An answer that arrives after a newer request is ignored. */
export function useQueueCounts(departmentId:string,open:boolean){
  const [counts,setCounts]=useState<Counts|null>(null);
  const seq=useRef(0);
  const load=useCallback(async()=>{
    const mine=++seq.current;
    try{const next=await backlogCounts(departmentId);if(mine===seq.current)setCounts(next)}catch{/* keep what is shown */}
  },[departmentId]);
  useEffect(()=>{setCounts(null);if(!open)return;load();const timer=window.setInterval(()=>{if(backgroundPollAllowed()&&document.visibilityState==="visible")load()},POLL_MS);return()=>{seq.current++;window.clearInterval(timer)}},[open,load]);
  return counts?{...counts,refresh:load}:null as (Counts&{refresh:()=>Promise<void>})|null;
}
