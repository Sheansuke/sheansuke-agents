import {useEffect,useState} from "react";
import type {Run} from "../../../web/types";
import * as transport from "../../../web/transport";
const isDone=(r:Run)=>["saved","failed","interrupted"].includes(r.phase);
export function useMonitor(setProblem:(problem:string)=>void){
  const [runs,setRuns]=useState<Run[]>([]);
  const [id,select]=useState<string|null>(null);
  const [pending,setPending]=useState(false);
  const selected=runs.find(r=>r.id===id);
  const done=selected ? isDone(selected) : false;
  const active=runs.some(r=>r.phase==="codex"||r.phase==="claude");
  const merge=(r:Run)=>setRuns(all=>{const old=all.find(x=>x.id===r.id);if(!old)return [r,...all];if(old.revision>r.revision)return all;return all.map(x=>x.id===r.id?r:x)});
  useEffect(()=>{let alive=true;transport.list().then((r:Run[])=>{if(alive){setRuns(r);const wanted=new URLSearchParams(location.search).get("run");select(r.find(x=>x.id===wanted)?.id??r.find(x=>x.phase==="codex"||x.phase==="claude")?.id??null)}}).catch((e:Error)=>{if(alive)setProblem(e.message)});return ()=>{alive=false}},[]);
  const watchedIds=[...new Set([...runs.filter(r=>r.phase==="codex"||r.phase==="claude").map(r=>r.id),...(id&&!done?[id]:[])])].sort().join(",");
  useEffect(()=>{const stops=watchedIds?watchedIds.split(",").map(runId=>transport.watch(runId,merge,setProblem)):[];return()=>stops.forEach(stop=>stop())},[watchedIds]);
  function choose(runId:string){select(runId);history.replaceState(null,"","?run="+encodeURIComponent(runId))}
  async function apply(operation:()=>Promise<Run>){setPending(true);setProblem("");try{const r=await operation();merge(r);choose(r.id)}catch(e){setProblem(e instanceof Error?e.message:String(e))}finally{setPending(false)}}
  return {runs,id,selected,active,pending,choose,apply};
}
