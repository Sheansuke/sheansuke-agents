import styles from "./CommandActivity.module.css";
import React,{useCallback,useEffect,useRef,useState} from "react";
import {invoke,isTauri} from "@tauri-apps/api/core";
import type {Language} from "../../../web/types";
import {backgroundPollAllowed} from "../../notifications/ui/notify";
import {commandRuns as read,type CommandRun as Run} from "./api";

type Rule={id:string;agentId:string;agentName:string;flowId:string;taskLabel:string;command:string;cwd:string;os:string;shell:string;createdAt:string};
const strings={
  es:{title:"Comandos de agentes",rules:"Permisos recordados",emptyRules:"No hay permisos recordados.",revoke:"Revocar permiso",agent:"Agente",task:"Tarea",search:"Filtrar por agente, tarea, comando o carpeta",noResults:"No hay permisos que coincidan.",running:"En ejecución",done:"Terminado",failed:"Falló",cancelled:"Cancelado",timedOut:"Tiempo agotado",interrupted:"Interrumpido",cancel:"Cancelar",exit:"Código de salida",stdout:"Salida",stderr:"Errores",truncated:"Salida recortada",failure:"No se pudo completar la acción; actualiza para ver el estado."},
  en:{title:"Agent commands",rules:"Remembered permissions",emptyRules:"There are no remembered permissions.",revoke:"Revoke permission",agent:"Agent",task:"Task",search:"Filter by agent, task, command, or folder",noResults:"No matching permissions.",running:"Running",done:"Done",failed:"Failed",cancelled:"Cancelled",timedOut:"Timed out",interrupted:"Interrupted",cancel:"Cancel",exit:"Exit code",stdout:"Output",stderr:"Errors",truncated:"Output truncated",failure:"Could not complete the action; refresh to see the status."},
} as const;
const path=(departmentId:string)=>`/api/departments/${encodeURIComponent(departmentId)}/command-runs`;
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
type Mode="ask"|"remember"|"auto";
async function commandMode(departmentId:string,mode?:Mode):Promise<Mode>{
  if(isTauri())return invoke("command_mode",{departmentId,mode});
  const response=await fetch(`/api/departments/${encodeURIComponent(departmentId)}/command-mode`,mode?{
    method:"PUT",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(mode)
  }:undefined);
  if(!response.ok)throw Error("commands.mode");
  return response.json();
}

export function CommandActivity({departmentId,language}:{departmentId:string;language:Language}){
  const [runs,setRuns]=useState<Run[]>([]);const [rules,setRules]=useState<Rule[]|null>(null);const [loaded,setLoaded]=useState(false);const [error,setError]=useState(false);const [search,setSearch]=useState("");const current=useRef(departmentId);current.current=departmentId;
  const refresh=useCallback(async()=>{const id=current.current;try{const [value,permissions]=await Promise.all([read(id),readRules(id)]);if(current.current===id){setRuns(value);setRules(permissions);setLoaded(true)}}catch{if(current.current===id){setError(true);setLoaded(true)}}},[]);
  useEffect(()=>{setRuns([]);setRules(null);setLoaded(false);setError(false);void refresh();const timer=setInterval(()=>{if(backgroundPollAllowed())void refresh()},1500);return()=>clearInterval(timer)},[departmentId,refresh]);
  const c=strings[language];
  const [mode,setMode]=useState<Mode>();
  const [notice,setNotice]=useState("");
  const [saving,setSaving]=useState(false);
  const es=language==="es";
  useEffect(()=>{let active=true;setMode(undefined);setNotice("");
    void commandMode(departmentId).then(value=>{if(active)setMode(value)}).catch(()=>{if(active)setError(true)});
    return()=>{active=false};
  },[departmentId]);
  async function change(value:Mode){
    setSaving(true);setError(false);
    try{const saved=await commandMode(departmentId,value);if(current.current===departmentId)setMode(saved)}catch{if(current.current===departmentId)setError(true)}finally{setSaving(false)}
  }
  const needle=search.trim().toLocaleLowerCase();
  const visibleRules=(rules??[]).map(rule=>rule.flowId.startsWith("@project:")?{...rule,agentId:rule.flowId,agentName:es?"Proyecto":"Project",taskLabel:rule.flowId.split("\n").slice(1).join("\n")}:rule.flowId==="@department"?{...rule,agentName:language==="es"?"Todos los agentes":"All agents",taskLabel:language==="es"?"Departamento · Todas las tareas en esta carpeta":"Department · All tasks in this folder"}:rule).filter(rule=>[rule.agentName,rule.taskLabel,rule.command,rule.cwd,rule.shell].some(value=>value.toLocaleLowerCase().includes(needle)));
  const groups=visibleRules.reduce<Array<{id:string;name:string;items:Rule[]}>>((all,rule)=>{
    let group=all.find(item=>item.id===rule.agentId);
    if(!group){group={id:rule.agentId,name:rule.agentName,items:[]};all.push(group)}
    group.items.push(rule);return all;
  },[]);
  return <div className={styles.panel}>
    <label>{es?"Permisos del departamento":"Department permissions"}
      <select disabled={!mode||saving} value={mode??""} onChange={e=>void change(e.target.value as Mode)}>
        {!mode&&<option value="">…</option>}
        <option value="ask">{es?"Preguntar primero":"Ask first"}</option>
        <option value="remember">{es?"Recordar permisos":"Remember permissions"}</option>
        <option value="auto">{es?"Automático":"Automatic"}</option>
      </select>
    </label>
    <small>{es?"En flujos, Preguntar respeta permisos exactos de la tarea. Recordar también usa los del proyecto y departamento. Los chats directos siempre preguntan.":"In flows, Ask honors exact task permissions. Remember also uses project and department permissions. Direct chats always ask."}</small>
    <small>{es?"Automático autoriza solo consultas Git fijas. Los cambios y acciones externas siguen sujetos a aprobación.":"Automatic permits only fixed Git queries. Changes and external actions still require authorization."}</small>
    <details className={styles.policy} open={mode==="auto"||undefined}>
      <summary>{es?"Alcance del modo automático":"Automatic mode scope"}</summary>
      <div className={styles.policyBody}>
        <small>{es?"En flujos, solo estas consultas Git fijas se ejecutan sin preguntar en carpetas autorizadas. Se registran y se pueden cancelar.":"In flows, only these fixed Git queries run without prompting in authorized folders. They are recorded and can be cancelled."}</small>
        <ul>{["git --version","git status","git status --short","git diff --stat","git diff --name-only","git branch --show-current","git rev-parse --show-toplevel","git log -5 --oneline"].map(command=><li key={command}><code>{command}</code></li>)}</ul>
        <small>{es?"Cambios, instalaciones, scripts, acceso externo y publicación requieren aprobación o un permiso específico previo. Desactiva Automático para revocar las consultas futuras.":"Changes, installs, scripts, external access and publishing require approval or a specific prior permission. Turn off Automatic to revoke future queries."}</small>
      </div>
    </details>
    <strong>{es?"Solo en proyectos de confianza. Los comandos usan tus permisos, pueden acceder a la red y no se pueden deshacer.":"Trusted projects only. Commands run with your permissions, can access the network and cannot be undone."}</strong>

    {notice&&<small role="status">{notice}</small>}
    {rules&&<details className={styles.policy}><summary>{c.rules} ({rules.length})</summary>
      {!rules.length?<p>{c.emptyRules}</p>:<div className="command-rules-browser">
        <label className="command-rules-search"><input type="search" aria-label={c.search} placeholder={c.search} value={search} onChange={event=>setSearch(event.target.value)}/></label>
        {groups.length===0?<p className="command-rules-empty">{search?c.noResults:c.emptyRules}</p>:<div className="command-agent-groups">{groups.map(group=><section className="command-agent-group" key={group.id}>
          <header><span className="command-agent-mark" aria-hidden="true">♟</span><strong>{group.name}</strong><span className="command-rule-count">{group.items.length}</span></header>
          <div className="command-rule-list">{group.items.map(rule=><details className="command-rule-card" key={rule.id}>
            <summary><span className="command-rule-task">{rule.taskLabel}</span><code className={styles.command} title={rule.command}>{rule.command}</code></summary>
            <div className="command-rule-detail">{!rule.flowId.startsWith("@")&&<><small>{c.task}</small><p>{rule.taskLabel}</p></>}<small>{language==="es"?"Carpeta":"Folder"}</small><pre>{rule.cwd}</pre><small>{es?"Autorizado":"Granted"} · {rule.createdAt} UTC</small><small>{rule.shell} · {rule.os}</small><button type="button" className="alt compact" onClick={()=>void revokeRule(departmentId,rule.id).then(()=>{if(current.current===departmentId){setNotice(es?"Permiso revocado":"Permission revoked");void refresh()}}).catch(()=>setError(true))}>{c.revoke}</button></div>
          </details>)}</div>
        </section>)}</div>}
      </div>}
    </details>}
    {loaded&&<details open className="file-approval-notices"><summary>{c.title} ({runs.filter(r=>r.status==="running").length} {c.running.toLowerCase()})</summary>
    {runs.slice(0,20).map(run=><details key={run.id}><summary>{run.agentName} · {c[run.status]}</summary>
      <div className="file-approval-preview"><pre>{run.command}</pre><pre>{run.cwd}</pre>
        {run.status==="running"&&<button type="button" onClick={()=>void cancel(departmentId,run.id).then(refresh).catch(()=>setError(true))}>{c.cancel}</button>}
        {run.result&&<><small>{c.exit}: {run.result.exitCode??"—"}</small>{run.result.stdout&&<><small>{c.stdout}{run.result.stdoutTruncated?` · ${c.truncated}`:""}</small><pre>{run.result.stdout}</pre></>}{run.result.stderr&&<><small>{c.stderr}{run.result.stderrTruncated?` · ${c.truncated}`:""}</small><pre>{run.result.stderr}</pre></>}</>}
        {run.error&&<small role="alert">{c.failed}</small>}
      </div></details>)}
  </details>}{error&&<small role="alert" className="error">{c.failure}</small>}</div>;
}
