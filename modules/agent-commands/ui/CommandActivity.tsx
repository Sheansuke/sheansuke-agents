import React,{useCallback,useEffect,useRef,useState} from "react";
import {invoke,isTauri} from "@tauri-apps/api/core";
import type {Language} from "../../../web/types";
import {backgroundPollAllowed} from "../../notifications/ui/notify";

type Result={exitCode:number|null;cancelled:boolean;timedOut:boolean;stdout:string;stderr:string;stdoutTruncated:boolean;stderrTruncated:boolean};
type Run={id:string;departmentId:string;agentName:string;command:string;cwd:string;status:"running"|"done"|"failed"|"cancelled"|"timedOut"|"interrupted";result:Result|null;error:string|null};
type Rule={id:string;agentId:string;flowId:string;command:string;cwd:string;os:string;shell:string;createdAt:string};
const strings={
  es:{title:"Comandos de agentes",rules:"Permisos recordados",emptyRules:"No hay permisos recordados.",revoke:"Revocar permiso",agent:"Agente",task:"Tarea",running:"En ejecución",done:"Terminado",failed:"Falló",cancelled:"Cancelado",timedOut:"Tiempo agotado",interrupted:"Interrumpido",cancel:"Cancelar",exit:"Código de salida",stdout:"Salida",stderr:"Errores",truncated:"Salida recortada",failure:"No se pudo completar la acción; actualiza para ver el estado."},
  en:{title:"Agent commands",rules:"Remembered permissions",emptyRules:"There are no remembered permissions.",revoke:"Revoke permission",agent:"Agent",task:"Task",running:"Running",done:"Done",failed:"Failed",cancelled:"Cancelled",timedOut:"Timed out",interrupted:"Interrupted",cancel:"Cancel",exit:"Exit code",stdout:"Output",stderr:"Errors",truncated:"Output truncated",failure:"Could not complete the action; refresh to see the status."},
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
  const [runs,setRuns]=useState<Run[]>([]);const [rules,setRules]=useState<Rule[]|null>(null);const [error,setError]=useState(false);const current=useRef(departmentId);current.current=departmentId;
  const refresh=useCallback(async()=>{const id=current.current;try{const [value,permissions]=await Promise.all([read(id),readRules(id)]);if(current.current===id){setRuns(value);setRules(permissions)}}catch{if(current.current===id)setError(true)}},[]);
  useEffect(()=>{setRuns([]);setRules(null);setError(false);void refresh();const timer=setInterval(()=>{if(backgroundPollAllowed())void refresh()},1500);return()=>clearInterval(timer)},[departmentId,refresh]);
  const c=strings[language];
  return <details className="file-approval-notices"><summary>{c.title} ({runs.filter(r=>r.status==="running").length} {c.running.toLowerCase()})</summary>
    <details><summary>{c.rules} ({rules?.length??"—"})</summary>
      {rules?.length===0&&<p>{c.emptyRules}</p>}
      {rules?.map(rule=><details key={rule.id}><summary>{c.agent}: {rule.agentId} · {c.task}: {rule.flowId}</summary><div className="file-approval-preview"><pre>{rule.command}</pre><pre>{rule.cwd}</pre><pre>{rule.shell} · {rule.os}</pre><button type="button" onClick={()=>void revokeRule(departmentId,rule.id).then(refresh).catch(()=>setError(true))}>{c.revoke}</button></div></details>)}
    </details>
    {runs.slice(0,20).map(run=><details key={run.id}><summary>{run.agentName} · {c[run.status]}</summary>
      <div className="file-approval-preview"><pre>{run.command}</pre><pre>{run.cwd}</pre>
        {run.status==="running"&&<button type="button" onClick={()=>void cancel(departmentId,run.id).then(refresh).catch(()=>setError(true))}>{c.cancel}</button>}
        {run.result&&<><small>{c.exit}: {run.result.exitCode??"—"}</small>{run.result.stdout&&<><small>{c.stdout}{run.result.stdoutTruncated?` · ${c.truncated}`:""}</small><pre>{run.result.stdout}</pre></>}{run.result.stderr&&<><small>{c.stderr}{run.result.stderrTruncated?` · ${c.truncated}`:""}</small><pre>{run.result.stderr}</pre></>}</>}
        {run.error&&<small role="alert">{c.failed}</small>}
      </div></details>)}
    {error&&<small role="alert" className="error">{c.failure}</small>}
  </details>;
}
