import React,{useEffect,useRef,useState} from "react";
import {gitDiff,gitOverview,gitStatus,type GitDiff} from "../../git";
import {commandRuns,type CommandRun} from "../../agent-commands";
import type {Language} from "../../../web/types";
import type {FileChange} from "./types";
import {reviewDiffs,reviewRepos,reviewTargets,taskCommandRuns,type ReviewDiff} from "./reviewEvidence";
import styles from "./TaskEvidence.module.css";

const sideNames={es:{staged:"Preparado",unstaged:"Sin preparar",untracked:"Sin seguimiento",conflict:"Conflicto"},en:{staged:"Staged",unstaged:"Unstaged",untracked:"Untracked",conflict:"Conflict"}};
const statusNames={es:{running:"En ejecución",done:"Terminado",failed:"Falló",cancelled:"Cancelado",timedOut:"Tiempo agotado",interrupted:"Interrumpido"},en:{running:"Running",done:"Completed",failed:"Failed",cancelled:"Cancelled",timedOut:"Timed out",interrupted:"Interrupted"}};

function DiffView({item,departmentId,es}:{item:ReviewDiff;departmentId:string;es:boolean}){
  const [value,setValue]=useState<GitDiff|null>(null);
  const [state,setState]=useState<"idle"|"loading"|"error">("idle");
  const active=useRef(true);
  useEffect(()=>{active.current=true;return()=>{active.current=false}},[]);
  async function load(){
    setState("loading");
    try{const diff=await gitDiff(departmentId,item.repo,item.side,item.path);if(active.current){setValue(diff);setState("idle")}}
    catch{if(active.current)setState("error")}
  }
  return <details className={styles.diff} onToggle={event=>{if(event.currentTarget.open&&!value&&state==="idle")void load()}}>
    <summary><code>{item.path}</code> · {sideNames[es?"es":"en"][item.side]}</summary>
    {state==="loading"&&<p role="status">{es?"Cargando diff…":"Loading diff…"}</p>}
    {state==="error"&&<p role="alert">{es?"No se pudo leer el diff actual.":"Could not read the current diff."} <button type="button" onClick={()=>void load()}>{es?"Reintentar":"Retry"}</button></p>}
    {value&&(value.kind==="text"?<><p>{"+ "+value.added+" / − "+value.removed+(es?" líneas":" lines")}</p>
      <pre tabIndex={0}>{value.text|| (es?"Diff vacío.":"Empty diff.")}</pre>
      {value.truncated&&<p>{es?"Diff recortado por el límite de Git.":"Diff truncated by the Git limit."}</p>}</>
      :<p>{es?"Git no puede mostrar este diff.":"Git cannot display this diff."} ({value.kind})</p>)}
  </details>;
}

type Evidence={diffs:ReviewDiff[];runs:CommandRun[];gitPartial:boolean;commandsFailed:boolean};
/** Explicitly requested, read-only evidence. Git reflects the current checkout, command records the flow. */
export function TaskEvidence({departmentId,flowId,files,language,part="all"}:{departmentId:string;flowId:string;files:FileChange[];language:Language;
  /** "changes": the current Git diffs only; "commands": the task's recorded commands only. Each reads only its own source. */
  part?:"all"|"changes"|"commands"}){
  const es=language==="es";
  const showGit=part!=="commands",showCommands=part!=="changes";
  const [data,setData]=useState<Evidence|null>(null);
  const [loading,setLoading]=useState(false);
  const [revision,setRevision]=useState(0);
  const active=useRef(true);
  useEffect(()=>{active.current=true;return()=>{active.current=false}},[]);
  async function load(){
    setLoading(true);
    const [git,commands]=await Promise.allSettled([
      (async()=>{
        if(!showGit||!files.some(f=>!f.undone&&f.kind!=="folder"))return {diffs:[] as ReviewDiff[],partial:false};
        const overview=await gitOverview(departmentId);
        if(!overview.git.available)return {diffs:[] as ReviewDiff[],partial:true};
        const targets=reviewTargets(files,reviewRepos(overview));
        const results=await Promise.allSettled([...targets].map(async ([repo,paths])=>{
          const detail=await gitStatus(departmentId,repo);
          if(detail.state!=="ok")throw Error("git.status");
          return reviewDiffs(detail,paths);
        }));
        return {diffs:results.flatMap(r=>r.status==="fulfilled"?r.value:[]),partial:overview.omitted>0||results.some(r=>r.status==="rejected")};
      })(),
      showCommands?commandRuns(departmentId):Promise.resolve([] as CommandRun[])
    ]);
    if(active.current){
      setRevision(n=>n+1);
      setData({diffs:git.status==="fulfilled"?git.value.diffs:[],gitPartial:git.status==="rejected"||git.value.partial,
        runs:commands.status==="fulfilled"?taskCommandRuns(commands.value,departmentId,flowId):[],commandsFailed:commands.status==="rejected"});
      setLoading(false);
    }
  }
  return <div className={styles.evidence}>
    <button type="button" disabled={loading} onClick={()=>void load()}>{loading?(es?"Consultando…":"Loading…"):part==="changes"?(data?(es?"Actualizar diff de Git":"Refresh Git diff"):(es?"Consultar diff de Git":"Check Git diff")):part==="commands"?(data?(es?"Actualizar comandos":"Refresh commands"):(es?"Consultar comandos":"Check commands")):data?(es?"Actualizar evidencia":"Refresh evidence"):(es?"Consultar evidencia":"Check evidence")}</button>
    {data&&<>
      {showGit&&<>
      <h4>{es?"Diff actual de Git":"Current Git diff"}</h4>
      <p>{es?"El diff refleja el estado actual y puede incluir cambios ajenos o posteriores a la tarea.":"The diff reflects the current checkout and may include unrelated or later changes."}</p>
      {data.gitPartial&&<p role="alert">{es?"No se pudo consultar todo Git.":"Some Git data could not be read."}</p>}
      {data.diffs.length?data.diffs.map(item=><DiffView key={JSON.stringify([revision,item.repo,item.side,item.path])} item={item} departmentId={departmentId} es={es}/>)
        :<p>{es?"No hay diffs actuales disponibles para los archivos registrados.":"No current diffs available for recorded files."}</p>}
      </>}
      {showCommands&&<>
      <h4>{es?"Comandos registrados de la tarea":"Recorded task commands"}</h4>
      <p>{es?"El código de salida describe cada comando. Confirma cuáles corresponden a pruebas.":"Exit codes describe individual commands. Check which ones are tests."}</p>
      {data.commandsFailed&&<p role="alert">{es?"No se pudo leer la actividad de comandos.":"Could not read command activity."}</p>}
      {!data.commandsFailed&&!data.runs.length&&<p>{es?"No hay comandos registrados para esta tarea.":"No commands recorded for this task."}</p>}
      {data.runs.map(run=><details className={styles.diff} key={run.id}>
        <summary>{run.agentName} · {statusNames[es?"es":"en"][run.status]}{run.result?.exitCode!=null?(" · "+(es?"salida":"exit")+" "+run.result.exitCode):""}</summary>
        <pre tabIndex={0}>{run.command}</pre><p><code>{run.cwd}</code></p>
        {run.result?.stdout&&<><p>{es?"Salida":"Output"}{run.result.stdoutTruncated?(es?" · recortada":" · truncated"):""}</p><pre tabIndex={0}>{run.result.stdout}</pre></>}
        {run.result?.stderr&&<><p>{es?"Errores":"Errors"}{run.result.stderrTruncated?(es?" · recortados":" · truncated"):""}</p><pre tabIndex={0}>{run.result.stderr}</pre></>}
        {run.error&&<p role="alert">{es?"El registro indica un error al ejecutar o guardar el comando.":"The record indicates an execution or persistence error."}</p>}
      </details>)}
      </>}
    </>}
  </div>;
}
