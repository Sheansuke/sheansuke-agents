import React,{useState} from "react";
import type {Language} from "../../../web/types";
import {PROVIDER_LABELS} from "../../../web/types";
import {setOutcomeGroup} from "./api";
import {spanText} from "./readings";
import type {Outcomes,OutcomeTask} from "./types";
import styles from "./Outcomes.module.css";

const copy={
  es:{title:"Intentos y consumo",note:"Duración acumulada, incluso en paralelo. Los tokens dependen de lo que informe el proveedor; no se estima coste.",
    retries:"Reintentos",tasks:"Tareas con reintentos",taskCount:"tareas",coverage:"Intentos registrados",duration:"Tiempo acumulado de intentos",unknown:"Sin dato",
    input:"Entrada",output:"Salida",read:"Caché leída",write:"Caché escrita",samples:"intentos con dato",included:"La entrada incluye caché.",excluded:"La entrada excluye caché.",derived:"Incluye datos derivados del cliente.",quota:"Avisos de cuota",rate:"Avisos de frecuencia",signals:"Detectados en errores explícitos del cliente; otros límites pueden no aparecer.",
    waits:"Esperas de aprobación",plan:"Propuesta del plan hasta aprobación",files:"Aprobaciones de archivos",commands:"Aprobaciones de comandos",
    compare:"Comparar trabajo similar",compareNote:"Asigna opcionalmente la misma etiqueta a tareas comparables desde la lista. Solo se comparan tareas cerradas con historial completo de un único proveedor. El tamaño y la dificultad pueden variar.",
    ungrouped:"sin etiqueta",excludedTasks:"fuera de comparación",accepted:"aceptadas",interventions:"intervenciones",median:"mediana hasta aceptación",groups:"grupos disponibles",
    all:"Todas las tareas",label:"Grupo comparable (opcional)",placeholder:"Ej. corregir un test",save:"Guardar",remove:"Quitar etiqueta",edit:"Etiquetar para comparar",error:"No se pudo guardar la etiqueta."},
  en:{title:"Attempts and usage",note:"Durations add up even for parallel attempts. Token counts depend on provider reporting; cost is not estimated.",
    retries:"Retries",tasks:"Tasks with retries",taskCount:"tasks",coverage:"Recorded attempts",duration:"Cumulative attempt time",unknown:"Unknown",
    input:"Input",output:"Output",read:"Cache read",write:"Cache write",samples:"attempts with data",included:"Input includes cache.",excluded:"Input excludes cache.",derived:"Includes client-derived data.",quota:"Quota signals",rate:"Rate signals",signals:"Detected from explicit client errors; other limits may be missing.",
    waits:"Approval waits",plan:"Plan proposal to approval",files:"File approvals",commands:"Command approvals",
    compare:"Compare similar work",compareNote:"Optionally label comparable tasks in the task list. Only closed tasks with complete attempt history and one provider are compared. Size and difficulty can still vary.",
    ungrouped:"without a label",excludedTasks:"excluded from comparison",accepted:"accepted",interventions:"interventions",median:"median to acceptance",groups:"groups available",
    all:"All tasks",label:"Comparable group (optional)",placeholder:"E.g. fix a test",save:"Save",remove:"Remove label",edit:"Label for comparison",error:"Could not save the label."}
};

export function OutcomeMetrics({data,language,compare=false}:{data:Outcomes;language:Language;compare?:boolean}){
  const c=copy[language], h=data.attemptHistory;
  const fmt=(n:number)=>n.toLocaleString(language);
  const tasks=(n:number)=>n===1?(language==="es"?"tarea":"task"):c.taskCount;
  return <>
    {!compare&&<>
    <details open className={styles.details}>
      <summary>{c.title}</summary><p className={styles.note}>{c.note}</p>
      <dl className={styles.rows}>
        <div><dt>{c.retries}</dt><dd>{fmt(h.retries)}</dd></div>
        <div><dt>{c.tasks}</dt><dd>{fmt(h.tasksRetried)}</dd></div>
        <div><dt>{c.coverage}</dt><dd>{fmt(h.recorded)} / {fmt(h.expected)}</dd></div>
      </dl>
      {!h.usage.length&&<p className={styles.empty}>{language==="es"?"Sin registros de consumo por proveedor.":"No provider usage records available."}</p>}
      <div className={styles.usage}>{h.usage.map((u,i)=><article className={styles.card} key={i}>
        <h4>{u.runtime==="ollama"?"Ollama":PROVIDER_LABELS[u.provider??""]??u.provider??c.unknown} · {u.model??c.unknown}</h4>
        <p className={styles.note}>{fmt(u.attempts)} {c.coverage.toLowerCase()}</p>
        <dl className={styles.rows}><div><dt>{c.duration}</dt><dd>{u.elapsedMs===null?"—":spanText(u.elapsedMs/1000)}<small>{fmt(u.timed)} / {fmt(u.attempts)} {c.samples}</small></dd></div></dl>
        {(u.quotaSignals>0||u.rateSignals>0)&&<><dl className={styles.rows}><div><dt>{c.quota}</dt><dd>{fmt(u.quotaSignals)}</dd></div><div><dt>{c.rate}</dt><dd>{fmt(u.rateSignals)}</dd></div></dl><p className={styles.note}>{c.signals}</p></>}
        <dl className={styles.tokens}>{([ [c.input,u.input],[c.output,u.output],[c.read,u.cacheRead],[c.write,u.cacheWrite] ] as const).map(([label,v])=><div key={label}><dt>{label}</dt><dd>{v.tokens===null?"—":fmt(v.tokens)}<small>{fmt(v.samples)} / {fmt(u.attempts)} {c.samples}</small></dd></div>)}</dl>
        <p className={styles.note}>{u.inputCounts==="includesCache"?c.included:u.inputCounts==="excludesCache"?c.excluded:c.unknown} {u.derived>0?c.derived:(language==="es"?"Consumo según proveedor, cuando está disponible.":"Usage as reported by the provider when available.")}</p>
      </article>)}</div>
    </details>
    <details className={styles.details}><summary>{c.waits}</summary>
      <dl className={styles.rows}>
        <div><dt>{c.plan}</dt><dd>{spanText(data.planApprovalWaitSeconds?.median)}<small>{data.planApprovalWaitSeconds?`${fmt(data.planApprovalWaitSeconds.n)} ${c.samples}`:c.unknown}</small></dd></div>
        <div><dt>{c.files}</dt><dd>{data.fileApprovalWait.tasks?spanText(data.fileApprovalWait.ms/1000):"—"}<small>{fmt(data.fileApprovalWait.tasks)} {tasks(data.fileApprovalWait.tasks)}</small></dd></div>
        <div><dt>{c.commands}</dt><dd>{data.interventions.commandWait.tasks?spanText(data.interventions.commandWait.ms/1000):"—"}</dd></div>
      </dl>
    </details>
    </>}
    {compare&&<details open className={styles.details}><summary>{c.compare}</summary><p className={styles.note}>{c.compareNote}</p>
      <dl className={styles.rows}><div><dt>{c.groups}</dt><dd>{fmt(data.comparisons.totalGroups)}</dd></div><div><dt>{c.ungrouped}</dt><dd>{fmt(data.comparisons.ungrouped)}</dd></div></dl>
      {data.comparisons.groups.map(g=><article className={styles.card} key={g.label}><h4>{g.label}</h4><p className={styles.note}>{fmt(g.excluded)} / {fmt(g.tasks)} {c.excludedTasks}</p>
        {!g.providers.length&&<p className={styles.note}>{language==="es"?"Sin tareas elegibles":"No eligible tasks"}</p>}
        <div className={styles.compareGrid}>{g.providers.map(p=><div key={p.provider}><strong>{PROVIDER_LABELS[p.provider]??p.provider} · {fmt(p.tasks)} {tasks(p.tasks)}</strong><dl className={styles.rows}>
          <div><dt>{c.accepted}</dt><dd>{fmt(p.accepted)} / {fmt(p.tasks)}</dd></div>
          <div><dt>{c.median}</dt><dd>{spanText(p.acceptanceSeconds?.median)}<small>n={fmt(p.acceptanceSeconds?.n??0)}</small></dd></div>
          <div><dt>{c.retries}</dt><dd>{fmt(p.retries)}</dd></div>
          <div><dt>{c.interventions}</dt><dd>{p.interventionTasks?fmt(p.interventions):"—"}<small>{fmt(p.interventionTasks)} / {fmt(p.tasks)} {tasks(p.tasks)}</small></dd></div>
        </dl></div>)}</div>
      </article>)}
    </details>}
  </>;
}

export function GroupEditor({task,language,onSaved}:{task:OutcomeTask;language:Language;onSaved:()=>void}){
  const c=copy[language];
  const [label,setLabel]=useState(task.comparisonGroup??"");
  const [busy,setBusy]=useState(false),[error,setError]=useState(false);
  const save=async(value:string|null)=>{setBusy(true);setError(false);try{await setOutcomeGroup(task.flowId,value);setLabel(value?.trim()??"");onSaved()}catch{setError(true)}finally{setBusy(false)}};
  return <details className={styles.groupEditor}><summary>{c.edit}</summary>
    <form onSubmit={e=>{e.preventDefault();void save(label)}}>
      <label>{c.label}<input value={label} maxLength={64} placeholder={c.placeholder} onChange={e=>setLabel(e.target.value)}/></label>
      <button type="submit" className="alt compact" disabled={busy}>{c.save}</button>
      {task.comparisonGroup&&<button type="button" className="alt compact" disabled={busy} onClick={()=>void save(null)}>{c.remove}</button>}
      {error&&<p role="alert" className={styles.warning}>{c.error}</p>}
    </form>
  </details>;
}
