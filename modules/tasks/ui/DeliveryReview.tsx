import React,{useCallback,useEffect,useRef,useState} from "react";
import {invoke,isTauri} from "@tauri-apps/api/core";
import type {Language} from "../../../web/types";
import styles from "./DeliveryReview.module.css";

type Review={branch:string;head:string;base:string;baseOid:string;commits:string[];changes:string;dirty:boolean;ignoredOrDirty:boolean;repository:string|null};
type PullRequest={number:number;url:string;state:string;head:string;base:string};
type Event={action:string;phase:string;status:string;at:string};
type View={commands?:{command:string;status:string;exitCode:number|null}[];review:Review|null;pr:PullRequest|null;removed:boolean;managed:boolean;history:{events:Event[];interventions:number;deliverySeconds:number|null;taskSeconds:number|null;deliveryApprovals:number;deliveryQueries:number;deliveryErrors:number;deliveryRetries:number;deliveryExecutionMs:number|null;stepRetries:number;commands:{approvals:number;rejections:number;automaticQueries:number;commandErrors:number;executionMs:number;waitMs:number;expired:number}}};
type Request={action:"view"|"refresh"|"publish"|"cleanup";base:string;review?:Review;title?:string;body?:string};
async function request(department:string,task:string,body:Request):Promise<View>{
  if(isTauri())return invoke("task_delivery",{department,task,request:body});
  const r=await fetch(`/api/departments/${encodeURIComponent(department)}/tasks/${encodeURIComponent(task)}/delivery`,{
    method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(body)
  });
  if(!r.ok)throw Error(await r.text());
  return r.json();
}

function errorText(error:string,es:boolean){
  const messages:Record<string,[string,string]>={
    "delivery.deliveryBaseChanged":["La rama base remota difiere de la local. Actualízala y revisa de nuevo.","The remote base differs from the local branch. Update it and review again."],
    "delivery.deliveryRemoteConflict":["La rama remota tiene otro commit. Revisa la rama en GitHub.","The remote branch has a different commit. Review it on GitHub."],
    "delivery.deliveryCleanupUnsafe":["La limpieza requiere un PR fusionado con el mismo commit y un checkout limpio, incluidos archivos ignorados.","Cleanup requires a merged PR at the same commit and a clean checkout, including ignored files."],
    "delivery.checkoutActive":["Deselecciona el worktree y espera a que termine el trabajo del departamento.","Deselect the worktree and wait for department work to finish."],
    "delivery.deliveryGithubFailed":["GitHub CLI no pudo completar la solicitud. Comprueba su sesión y revisa el historial antes de reintentar.","GitHub CLI could not complete the request. Check its session and the history before retrying."],
    "delivery.deliveryGhMissing":["Instala GitHub CLI y configura su sesión para publicar.","Install GitHub CLI and sign in to publish."],
    "delivery.changed":["El checkout cambió. Revisa los cambios de nuevo.","The checkout changed. Review it again."],
    "delivery.branchChanged":["La rama del checkout cambió desde el inicio de la tarea.","The checkout branch changed since the task started."],
    "delivery.deliveryLineage":["El commit actual no desciende del commit inicial de la tarea.","The current commit does not descend from the task's starting commit."],
    "delivery.commitRequired":["Confirma los cambios y comprueba que haya commits para publicar.","Commit changes and check that there are commits to publish."],
    "delivery.deliveryBase":["Selecciona una rama base local válida.","Select a valid local base branch."],
    "delivery.deliveryUnsafeConfig":["La configuración Git del repositorio requiere revisión manual antes de publicar.","The repository's Git configuration needs manual review before publishing."],
    "delivery.prConflict":["Ya existe un PR incompatible para esta rama. Revísalo en GitHub.","An incompatible PR already exists for this branch. Review it on GitHub."]
  };
  const found=Object.entries(messages).find(([code])=>error.includes(code));
  return found?found[1][es?0:1]:es?"No se pudo completar la operación. Revisa la base, el checkout y el historial antes de reintentar.":"The operation could not complete. Check the base, checkout and history before retrying.";
}

export function DeliveryReview({department,task,done,language,initialTitle}:{department:string;task:string;done:boolean;language:Language;initialTitle:string}){
  const es=language==="es";
  const [base,setBase]=useState("main"),[view,setView]=useState<View|null>(null);
  const [title,setTitle]=useState(initialTitle.slice(0,200));
  const [body,setBody]=useState("");
  const [busy,setBusy]=useState(false),[error,setError]=useState("");
  const [confirm,setConfirm]=useState<"publish"|"cleanup"|null>(null);
  const sequence=useRef(0);
  const load=useCallback(async(action:Request["action"],review?:Review)=>{
    const n=++sequence.current;
    setBusy(true);setError("");
    try{
      const result=await request(department,task,{action,base,review,title,body});
      if(n===sequence.current){setView(result);setConfirm(null)}
    }catch(e){if(n===sequence.current){setError(e instanceof Error?e.message:"delivery.failed");setConfirm(null);if(action==="view")setView(null);if(action!=="view"){
      // A failed operation may have completed its first phase. Reload the journal.
      try{const result=await request(department,task,{action:"view",base});if(n===sequence.current)setView(result)}catch{setView(null)}
    }}}finally{if(n===sequence.current)setBusy(false)}
  },[department,task,base,title,body]);
  useEffect(()=>{void load("view");return()=>{sequence.current++}},[department,task]); // Base is applied explicitly.
  const review=view?.review;
  const valid=!!review&&review.base===base;
  const canPublish=done&&valid&&view?.managed&&!!review?.repository&&!review.dirty&&!!review.commits.length;
  const canClean=done&&valid&&view?.managed&&!review?.ignoredOrDirty&&view?.pr?.state==="MERGED"&&view.pr.head===review?.head;
  return <section className={styles.panel} aria-label={es?"Revisión de entrega":"Delivery review"}>
    <h3>{es?"Revisión y publicación":"Review and publication"}</h3>
    <p>{es?"Revisa los commits y cambios del checkout de la tarea antes de publicar.":"Review the task checkout's commits and changes before publishing."}</p>
    {!view?.removed&&<form onSubmit={e=>{e.preventDefault();void load("view")}}>
      <label>{es?"Rama base local":"Local base branch"}<input value={base} maxLength={240} onChange={e=>{setBase(e.target.value);setConfirm(null)}} required/></label>
      <button className="alt" disabled={busy} type="submit">{es?"Revisar cambios":"Review changes"}</button>
    </form>}
    {error&&<p role="alert">{errorText(error,es)}</p>}
    {busy&&<p role="status">{es?"Procesando…":"Working…"}</p>}
    {review&&<>
      <dl className={styles.fields}>
        <div><dt>{es?"Rama":"Branch"}</dt><dd>{review.branch}</dd></div>
        <div><dt>HEAD</dt><dd><code>{review.head}</code></dd></div>
        <div><dt>GitHub</dt><dd>{review.repository??(es?"Publicación no disponible":"Publishing unavailable")}</dd></div>
      </dl>
      <p>{review.dirty?(es?"Hay cambios sin confirmar. Confírmalos antes de publicar.":"Uncommitted changes remain. Commit them before publishing."):(es?"Checkout sin cambios pendientes.":"Checkout has no pending changes.")}</p>
      <details><summary>{es?"Commits y diferencias":"Commits and differences"} ({review.commits.length})</summary>
        <pre>{review.commits.join("\n")||"—"}</pre><pre>{review.changes||"—"}</pre>
      </details>
      <details><summary>{es?"Resultados de comandos registrados":"Recorded command results"}</summary>
        <p>{es?"Solo incluye comandos conservados por la app. Comprueba cuáles eran pruebas.":"Includes only commands retained by the app. Check which ones were tests."}</p>
        {view?.commands?.length?<ul>{view.commands.map((c,i)=><li key={i}><code>{c.command}</code> · {c.status} · {c.exitCode??"—"}</li>)}</ul>:<p>{es?"Sin resultados registrados.":"No recorded results."}</p>}
      </details>
      {done&&view?.managed&&<div className={styles.actions}>
        {review.repository&&<button className="alt" type="button" disabled={busy||!valid} onClick={()=>void load("refresh")}>{es?"Consultar PR en GitHub":"Check GitHub PR"}</button>}
        <button type="button" disabled={busy||!canPublish} onClick={()=>{setBody(review?.commits.map(c=>c.split("\t").slice(1).join(" ")).join("\n")??"");setConfirm("publish")}}>{es?"Publicar y crear PR":"Publish and create PR"}</button>
        <button className="alt" type="button" disabled={busy||!canClean} onClick={()=>setConfirm("cleanup")}>{es?"Limpiar worktree":"Clean up worktree"}</button>
      </div>}
      {!view?.managed&&<p>{es?"La publicación y limpieza requieren un worktree administrado creado para la tarea.":"Publishing and cleanup require a managed worktree for the task."}</p>}
      {view?.managed&&<p>{es?"Para limpiar, deselecciona el worktree en Worktrees. Se conserva la rama local.":"To clean up, deselect the worktree in Worktrees. The local branch is kept."}</p>}
      {confirm&&<div className={styles.confirm} role="group" aria-label={es?"Confirmar operación":"Confirm operation"}>
        {confirm==="publish"?<>
          <p>{es?"Se enviará este commit a GitHub y se creará un PR en borrador.":"This commit will be pushed to GitHub and a draft PR created."}</p>
          <code>{review.repository} · {review.branch} → {review.base}</code>
          <label>{es?"Descripción del PR":"PR description"}<textarea maxLength={8000} value={body} onChange={e=>setBody(e.target.value)}/></label>
          <label>{es?"Título del PR":"PR title"}<input maxLength={200} value={title} onChange={e=>setTitle(e.target.value)}/></label>
        </>:<p>{es?"Se comprobará el PR fusionado y se eliminará el checkout sin forzar. La rama se conserva.":"The merged PR will be checked and the checkout removed without force. The branch is kept."}</p>}
        <div className={styles.actions}>
          <button type="button" disabled={busy||(confirm==="publish"&&!title.trim())} onClick={()=>void load(confirm,review)}>{es?"Confirmar":"Confirm"}</button>
          <button className="alt" type="button" disabled={busy} onClick={()=>setConfirm(null)}>{es?"Cancelar":"Cancel"}</button>
        </div>
      </div>}
    </>}
    {view?.removed&&<p>{es?"Worktree eliminado. Rama conservada.":"Worktree removed. Branch retained."}</p>}
    {view?.pr&&<p><a href={view.pr.url} target="_blank" rel="noreferrer">PR #{view.pr.number} · {view.pr.state}</a></p>}
    {view&&<details><summary>{es?"Historial y métricas":"History and metrics"}</summary>
      <p>{es?"Decisiones humanas de comandos y entrega":"Human decisions for commands and delivery"} · {view.history.interventions}</p>
      <p>{es?"Aprobaciones de comandos / rechazos":"Command approvals / rejections"} · {view.history.commands.approvals} / {view.history.commands.rejections}</p>
      <p>{es?"Consultas automáticas de comandos / consultas del PR":"Automatic command queries / PR checks"} · {view.history.commands.automaticQueries} / {view.history.deliveryQueries}</p>
      <p>{es?"Reintentos de pasos / entrega":"Step / delivery retries"} · {view.history.stepRetries} / {view.history.deliveryRetries}</p>
      <p>{es?"Errores de comandos / entrega":"Command / delivery errors"} · {view.history.commands.commandErrors} / {view.history.deliveryErrors}</p>
      <p>{es?"Ejecución de comandos / espera de aprobación (ms)":"Command execution / approval wait (ms)"} · {view.history.commands.executionMs} / {view.history.commands.waitMs}</p>
      <p>{es?"Ejecución de entrega (ms)":"Delivery execution (ms)"} · {view.history.deliveryExecutionMs??"—"}</p>
      <small>{es?"Las consultas y los reintentos no cuentan como decisiones humanas. Las métricas de comandos anteriores al registro pueden estar incompletas.":"Checks and retries do not count as human decisions. Earlier command metrics may be incomplete."}</small>
      <p>{es?"Duración de tarea (s)":"Task duration (s)"} · {view.history.taskSeconds??"—"}</p>
      <p>{es?"Tiempo hasta publicación confirmada (s)":"Time to confirmed publication (s)"} · {view.history.deliverySeconds??"—"}</p>
      <ol>{view.history.events.map((e,i)=><li key={i}>{e.at} · {e.action} · {e.phase} · {e.status}</li>)}</ol>
    </details>}
  </section>;
}
