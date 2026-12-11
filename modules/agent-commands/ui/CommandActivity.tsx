import React,{useCallback,useEffect,useRef,useState} from "react";
import {invoke,isTauri} from "@tauri-apps/api/core";
import type {Language} from "../../../web/types";
import {backgroundPollAllowed} from "../../notifications/ui/notify";

type Result={exitCode:number|null;cancelled:boolean;timedOut:boolean;stdout:string;stderr:string;stdoutTruncated:boolean;stderrTruncated:boolean};
type Run={id:string;departmentId:string;agentName:string;command:string;cwd:string;status:"running"|"done"|"failed"|"cancelled"|"timedOut"|"interrupted";result:Result|null;error:string|null};
type Rule={id:string;agentId:string;agentName:string;flowId:string;taskLabel:string;command:string;cwd:string;os:string;shell:string;createdAt:string};
const strings={
  es:{title:"Comandos de agentes",rules:"Permisos recordados",emptyRules:"No hay permisos recordados.",revoke:"Revocar permiso",agent:"Agente",task:"Tarea",search:"Filtrar por agente, tarea, comando o carpeta",noResults:"No hay permisos que coincidan.",running:"En ejecución",done:"Terminado",failed:"Falló",cancelled:"Cancelado",timedOut:"Tiempo agotado",interrupted:"Interrumpido",cancel:"Cancelar",exit:"Código de salida",stdout:"Salida",stderr:"Errores",truncated:"Salida recortada",failure:"No se pudo completar la acción; actualiza para ver el estado."},
  en:{title:"Agent commands",rules:"Remembered permissions",emptyRules:"There are no remembered permissions.",revoke:"Revoke permission",agent:"Agent",task:"Task",search:"Filter by agent, task, command, or folder",noResults:"No matching permissions.",running:"Running",done:"Done",failed:"Failed",cancelled:"Cancelled",timedOut:"Timed out",interrupted:"Interrupted",cancel:"Cancel",exit:"Exit code",stdout:"Output",stderr:"Errors",truncated:"Output truncated",failure:"Could not complete the action; refresh to see the status."},
} as const;
const path=(departmentId:string)=>`/api/departments/${encodeURIComponent(departmentId)}/command-runs`;
async function read(departmentId:string):Promise<Run[]>{
  if(isTauri())return invoke("command_runs",{departmentId});
  const response=await fetch(path(departmentId));if(!response.ok)throw Error("commands.readFailed");return response.json();
}
async function cancel(departmentId:string,id:string):Promise<void>{
  if(isTauri())return invoke("cancel_command",{departmentId,id});
  const response=await fetch(`${path(departmentId)}/${encodeURIComponent(id)}/cancel`,{method:"POST",headers:{"X-Sheansuke-UI":"v1"}});if(!response.ok)throw Error("commands.cancelFailed");
}
async function readRules(departmentId:string):Promise<Rule[]>{
  if(isTauri())return invoke("command_rules",{departmentId});
  const response=await fetch(`/api/departments/${encodeURIComponent(departmentId)}/command-rules`);if(!response.ok)throw Error("commands.readFailed");return response.json();
}
async function revokeRule(departmentId:string,id:string):Promise<void>{
  if(isTauri())return invoke("revoke_command_rule",{departmentId,id});
  const response=await fetch(`/api/departments/${encodeURIComponent(departmentId)}/command-rules/${encodeURIComponent(id)}/revoke`,{method:"POST",headers:{"X-Sheansuke-UI":"v1"}});if(!response.ok)throw Error("commands.revokeFailed");
}
export function CommandActivity({departmentId,language}:{departmentId:string;language:Language}){
  const [runs,setRuns]=useState<Run[]>([]);const [rules,setRules]=useState<Rule[]|null>(null);const [loaded,setLoaded]=useState(false);const [error,setError]=useState(false);const [search,setSearch]=useState("");const current=useRef(departmentId);current.current=departmentId;
  const refresh=useCallback(async()=>{const id=current.current;try{const [value,permissions]=await Promise.all([read(id),readRules(id)]);if(current.current===id){setRuns(value);setRules(permissions);setLoaded(true)}}catch{if(current.current===id){setError(true);setLoaded(true)}}},[]);
  useEffect(()=>{setRuns([]);setRules(null);setLoaded(false);setError(false);void refresh();const timer=setInterval(()=>{if(backgroundPollAllowed())void refresh()},1500);return()=>clearInterval(timer)},[departmentId,refresh]);
  const c=strings[language];
  // Keep the chat clear when there is nothing to inspect. A failed read remains visible so the user can diagnose it.
  if(!loaded||(!runs.length&&!rules?.length&&!error))return null;
  const needle=search.trim().toLocaleLowerCase();
  const visibleRules=(rules??[]).filter(rule=>[rule.agentName,rule.taskLabel,rule.command,rule.cwd,rule.shell].some(value=>value.toLocaleLowerCase().includes(needle)));
  const groups=visibleRules.reduce<Array<{id:string;name:string;items:Rule[]}>>((all,rule)=>{
    let group=all.find(item=>item.id===rule.agentId);
    if(!group){group={id:rule.agentId,name:rule.agentName,items:[]};all.push(group)}
    group.items.push(rule);return all;
  },[]);
  return <details className="file-approval-notices"><summary>{c.title} ({runs.filter(r=>r.status==="running").length} {c.running.toLowerCase()})</summary>
    {!!rules?.length&&<details><summary>{c.rules} ({rules.length})</summary>
      <div className="command-rules-browser">
        <label className="command-rules-search"><span className="sr-only">{c.search}</span><input type="search" aria-label={c.search} placeholder={c.search} value={search} onChange={event=>setSearch(event.target.value)}/></label>
        {groups.length===0?<p className="command-rules-empty">{search?c.noResults:c.emptyRules}</p>:<div className="command-agent-groups">{groups.map(group=><section className="command-agent-group" key={group.id}>
          <header><span className="command-agent-mark" aria-hidden="true">♟</span><strong>{group.name}</strong><span className="command-rule-count">{group.items.length}</span></header>
          <div className="command-rule-list">{group.items.map(rule=><details className="command-rule-card" key={rule.id}>
            <summary><span className="command-rule-task">{rule.taskLabel.slice(0,120)}</span><code title={rule.command}>{rule.command}</code></summary>
            <div className="command-rule-detail"><small>{c.task}</small><p>{rule.taskLabel}</p><small>{c.agent}</small><p>{rule.agentName}</p><small>{c.title}</small><pre>{rule.command}</pre><small>{language==="es"?"Carpeta":"Folder"}</small><pre>{rule.cwd}</pre><small>{rule.shell} · {rule.os}</small><button type="button" className="alt compact" onClick={()=>void revokeRule(departmentId,rule.id).then(refresh).catch(()=>setError(true))}>{c.revoke}</button></div>
          </details>)}</div>
        </section>)}</div>}
      </div>
    </details>}
    {runs.slice(0,20).map(run=><details key={run.id}><summary>{run.agentName} · {c[run.status]}</summary>
      <div className="file-approval-preview"><pre>{run.command}</pre><pre>{run.cwd}</pre>
        {run.status==="running"&&<button type="button" onClick={()=>void cancel(departmentId,run.id).then(refresh).catch(()=>setError(true))}>{c.cancel}</button>}
        {run.result&&<><small>{c.exit}: {run.result.exitCode??"—"}</small>{run.result.stdout&&<><small>{c.stdout}{run.result.stdoutTruncated?` · ${c.truncated}`:""}</small><pre>{run.result.stdout}</pre></>}{run.result.stderr&&<><small>{c.stderr}{run.result.stderrTruncated?` · ${c.truncated}`:""}</small><pre>{run.result.stderr}</pre></>}</>}
        {run.error&&<small role="alert">{c.failed}</small>}
      </div></details>)}
    {error&&<small role="alert" className="error">{c.failure}</small>}
  </details>;
}
