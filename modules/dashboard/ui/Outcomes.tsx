import React,{useCallback,useEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {PROVIDER_LABELS} from "../../../web/types";
import {dashboardOutcomeTasks,dashboardOutcomes} from "./api";
import type {OutcomeFilter,OutcomeTask,Outcomes as OutcomesData} from "./types";
import {OUTCOME_PERIODS,average,interventionGroups,read,spanText} from "./readings";
import type {OutcomePeriod} from "./readings";
import styles from "./Outcomes.module.css";

const PAGE=10;
const filters:OutcomeFilter[]=["accepted","awaiting","interventions","withoutCriteria","partial"];
const copy={
  es:{
    title:"Resultados del trabajo",note:"Qué tareas se aceptaron, cuánto tardaron y cuánta intervención humana necesitaron. Se calcula con lo que Sheansuke ya registró, sin llamar a ningún modelo.",
    period:"Tareas iniciadas en",department:"Departamento de las tareas",allDepartments:"Todos los departamentos",refresh:"Actualizar resultados",refreshing:"Actualizando…",
    periods:{"7":"Últimos 7 días","30":"Últimos 30 días","90":"Últimos 90 días","all":"Todo el registro"} as Record<string,string>,
    loading:"Calculando resultados…",error:"No se pudieron calcular los resultados.",stale:"Se muestran los últimos datos disponibles.",retry:"Reintentar",
    empty:"Ninguna tarea empezó en este periodo. Cambia el periodo o el departamento.",
    summary:"Resumen del periodo",summaryNote:"Tareas que empezaron en el periodo. Todas las cifras de abajo hablan de este mismo grupo.",
    started:"Iniciadas",accepted:"Aceptadas",awaiting:"Esperando aceptación",withoutCriteria:"Sin criterios",
    awaitingHint:(n:number)=>n?`${n} ya terminaron y esperan tu revisión`:"",withoutHint:"No se puede comprobar si se aceptaron",
    timeTitle:"Tiempo hasta aceptación",timeNote:"Desde que la tarea empieza hasta que se cumple y revisas su último criterio.",
    median:"Mediana",typical90:"9 de cada 10 tardaron menos de",fastest:"Más rápida",slowest:"Más lenta",
    timeOf:(n:number,total:number)=>`${n} de ${total} tareas con criterios`,timeNone:"Todavía no hay tareas aceptadas en este periodo, así que no hay tiempo que mostrar.",
    review:"Espera de revisión",reviewHint:"Desde que el flujo terminó hasta que aceptaste",agent:"Tiempo de agentes",agentHint:"Suma del último intento de cada paso; los pasos en paralelo se suman",
    n:(n:number)=>`${n} ${n===1?"tarea":"tareas"}`,
    seeAccepted:"Ver tareas aceptadas",seeAwaiting:"Ver tareas esperando aceptación",
    intTitle:"Intervenciones humanas",intNote:"Decisiones tuyas en tareas ya cerradas: aprobaciones, rechazos y correcciones.",
    perTask:"por tarea (media)",intMedian:(m:number,max:number)=>`Mediana ${m}, máximo ${max}`,intNone:(n:number,total:number)=>`${n} de ${total} tareas no necesitaron ninguna`,
    intOf:(n:number)=>`En ${n===1?"1 tarea cerrada":`${n} tareas cerradas`} con historial completo`,
    intUnknown:"Aún no hay tareas cerradas con historial completo, así que no se puede promediar. Un cero aquí sería inventado.",
    groups:{approvals:"Aprobaciones",rejections:"Rechazos",corrections:"Correcciones"} as Record<string,string>,
    groupHint:{approvals:"plan, comandos, entregas",rejections:"comandos y criterios no cumplidos",corrections:"indicaciones, reintentos, omitir, continuar, detener"} as Record<string,string>,
    seeInterventions:"Ver tareas con más intervenciones",commandWait:(ms:number,n:number)=>`Espera registrada en aprobaciones de comandos: ${spanText(ms/1000)} (${n===1?"1 tarea":`${n} tareas`})`,
    coverage:"Cobertura de los datos",coverageNote:"Qué parte de la realidad ven estas cifras.",coverageOk:"No se detectaron huecos en este periodo, dentro de lo que Sheansuke registra.",
    caveat:{
      truncated:(n:number)=>`Hay más de ${n} tareas en el periodo: se leyeron las ${n} más recientes.`,
      unverifiable:(n:number)=>`${n===1?"1 tarea no tiene":`${n} tareas no tienen`} criterios de aceptación: no se pueden contar como aceptadas ni como pendientes de verdad.`,
      partialHistory:(n:number,since:string|null)=>`${n===1?"1 tarea cerrada":`${n} tareas cerradas`} empezó antes del registro de intervenciones${since?` (${since})`:""}: su historial está incompleto y no entra en los promedios.`,
      unverified:(n:number)=>`No se pudo comprobar si falta alguna decisión tuya en ${n===1?"1 tarea cerrada":`${n} tareas cerradas`}: no se muestran promedios hasta poder leer ese registro. Actualiza para reintentar.`,
      lostEvents:(n:number)=>`${n===1?"En 1 tarea cerrada":`En ${n} tareas cerradas`} no se pudo guardar el registro de alguna decisión tuya: su historial se considera incompleto y no entra en los promedios.`,
      agentTime:(n:number)=>`${n===1?"En 1 tarea aceptada":`En ${n} tareas aceptadas`} algún paso no guardó su duración: no se muestra tiempo de agentes para ellas.`,
      inconsistent:(n:number)=>`${n===1?"1 aceptación tiene":`${n} aceptaciones tienen`} una fecha anterior al inicio de la tarea y se excluyó del tiempo.`,
    },
    notCovered:"Todavía no se cuentan: las aprobaciones de acceso a archivos y las indicaciones enviadas por clientes MCP externos. Tampoco se guardan los intentos anteriores de un paso, solo el último.",
    firstTitle:"Aceptación sin rechazos (experimental)",firstNote:"Solo cuenta tareas aceptadas. Una invalidación técnica no se considera un error del agente, por eso no se calcula un porcentaje.",
    first:"Aceptadas sin rechazo ni cambios",afterRejection:"Aceptadas tras un rechazo tuyo",afterRevalidation:"Aceptadas tras una invalidación o cambio",
    providersTitle:"Participación por proveedor",providersNote:"Indica quién trabajó en las tareas, no quién tuvo éxito: la aceptación es de la tarea completa y no se atribuye al último proveedor.",
    pProvider:"Proveedor",pTasks:"Tareas",pAccepted:"De ellas aceptadas",pSteps:"Pasos",multi:(n:number)=>`${n===1?"1 tarea tuvo":`${n} tareas tuvieron`} más de un proveedor.`,
    how:"Cómo se calcula",howItems:[
      "Una tarea es un flujo. Cuenta como iniciada cuando empieza a ejecutarse, no cuando se planificó.",
      "Está aceptada cuando todos sus criterios tienen tu veredicto «cumple» y sigue vigente: si cambiaste un criterio o la evidencia cambió, vuelve a esperar aceptación.",
      "El tiempo termina en tu último veredicto vigente. Una tarea con varios criterios cuenta una sola vez.",
      "Una intervención es una decisión tuya registrada. No cuentan las acciones automáticas, los comandos permitidos por reglas guardadas, las solicitudes que caducaron ni las consultas técnicas.",
    ],
    tasksTitle:"Tareas detrás de la cifra",tasksNone:"No hay tareas en esta lista.",load:"Cargando tareas…",loadError:"No se pudo cargar la lista.",more:"Ver más",close:"Cerrar lista",
    filterNames:{accepted:"Aceptadas",awaiting:"Esperando aceptación",interventions:"Con intervenciones",withoutCriteria:"Sin criterios",partial:"Historial incompleto"} as Record<OutcomeFilter,string>,
    shown:(n:number,total:number)=>`Mostrando ${n} de ${total}`,open:"Abrir tarea",
    row:{elapsed:"Hasta aceptar",lag:"Espera de revisión",agent:"Tiempo de agentes",interventions:"Intervenciones",reopened:"Reabierta: un veredicto anterior dejó de ser válido",incomplete:"historial incompleto, al menos",lost:"alguna decisión no se pudo registrar, al menos",unknown:"no se pudo comprobar, al menos",none:"Ninguna",steps:(ran:number,timed:number)=>`${timed} de ${ran} pasos con duración`},
    states:{running:"En ejecución",done:"Terminada",stopped:"Detenida",failed:"Con error",interrupted:"Interrumpida"} as Record<string,string>,
    count:{approvals:(n:number)=>n===1?"1 aprobación":`${n} aprobaciones`,rejections:(n:number)=>n===1?"1 rechazo":`${n} rechazos`,corrections:(n:number)=>n===1?"1 corrección":`${n} correcciones`},
  },
  en:{
    title:"Work outcomes",note:"Which tasks were accepted, how long they took and how much human intervention they needed. Calculated from what Sheansuke already recorded, without calling any model.",
    period:"Tasks started in",department:"Tasks of department",allDepartments:"All departments",refresh:"Refresh outcomes",refreshing:"Refreshing…",
    periods:{"7":"Last 7 days","30":"Last 30 days","90":"Last 90 days","all":"Whole record"} as Record<string,string>,
    loading:"Calculating outcomes…",error:"The outcomes could not be calculated.",stale:"Showing the last available data.",retry:"Retry",
    empty:"No task started in this period. Change the period or the department.",
    summary:"Period summary",summaryNote:"Tasks that started in the period. Every figure below is about this same group.",
    started:"Started",accepted:"Accepted",awaiting:"Awaiting acceptance",withoutCriteria:"Without criteria",
    awaitingHint:(n:number)=>n?`${n} already finished and wait for your review`:"",withoutHint:"Whether they were accepted cannot be checked",
    timeTitle:"Time to acceptance",timeNote:"From the moment the task starts until its last criterion is met and you review it.",
    median:"Median",typical90:"9 out of 10 took less than",fastest:"Fastest",slowest:"Slowest",
    timeOf:(n:number,total:number)=>`${n} of ${total} tasks with criteria`,timeNone:"No task was accepted in this period yet, so there is no time to show.",
    review:"Review wait",reviewHint:"From the end of the flow to your acceptance",agent:"Agent time",agentHint:"Sum of the latest attempt of each step; parallel steps add up",
    n:(n:number)=>`${n} ${n===1?"task":"tasks"}`,
    seeAccepted:"See accepted tasks",seeAwaiting:"See tasks awaiting acceptance",
    intTitle:"Human interventions",intNote:"Your decisions on tasks that already closed: approvals, rejections and corrections.",
    perTask:"per task (mean)",intMedian:(m:number,max:number)=>`Median ${m}, maximum ${max}`,intNone:(n:number,total:number)=>`${n} of ${total} tasks needed none`,
    intOf:(n:number)=>`Across ${n===1?"1 closed task":`${n} closed tasks`} with a complete history`,
    intUnknown:"No closed task has a complete history yet, so there is nothing to average. A zero here would be invented.",
    groups:{approvals:"Approvals",rejections:"Rejections",corrections:"Corrections"} as Record<string,string>,
    groupHint:{approvals:"plan, commands, deliveries",rejections:"commands and criteria not met",corrections:"indications, retries, skip, continue, stop"} as Record<string,string>,
    seeInterventions:"See tasks with the most interventions",commandWait:(ms:number,n:number)=>`Recorded wait on command approvals: ${spanText(ms/1000)} (${n===1?"1 task":`${n} tasks`})`,
    coverage:"Data coverage",coverageNote:"How much of reality these figures can see.",coverageOk:"No gaps were detected in this period, within what Sheansuke records.",
    caveat:{
      truncated:(n:number)=>`The period holds more than ${n} tasks: the ${n} most recent were read.`,
      unverifiable:(n:number)=>`${n===1?"1 task has":`${n} tasks have`} no acceptance criteria: they cannot be counted as accepted or truly pending.`,
      partialHistory:(n:number,since:string|null)=>`${n===1?"1 closed task":`${n} closed tasks`} started before interventions were recorded${since?` (${since})`:""}: ${n===1?"its":"their"} history is incomplete and ${n===1?"it is":"they are"} left out of the averages.`,
      unverified:(n:number)=>`Whether a decision of yours is missing could not be checked for ${n===1?"1 closed task":`${n} closed tasks`}: no averages are shown until that record can be read. Refresh to try again.`,
      lostEvents:(n:number)=>`${n===1?"In 1 closed task":`In ${n} closed tasks`} the record of one of your decisions could not be saved: ${n===1?"its":"their"} history is treated as incomplete and left out of the averages.`,
      agentTime:(n:number)=>`${n===1?"In 1 accepted task":`In ${n} accepted tasks`} a step did not keep its duration: no agent time is shown for ${n===1?"it":"them"}.`,
      inconsistent:(n:number)=>`${n===1?"1 acceptance is":`${n} acceptances are`} dated before the task started and left out of the time.`,
    },
    notCovered:"Not counted yet: file access approvals and follow-ups sent by outside MCP clients. Earlier attempts of a step are not kept either, only the latest.",
    firstTitle:"Acceptance without rejections (experimental)",firstNote:"Only accepted tasks. A technical invalidation is not an agent error, so no percentage is calculated.",
    first:"Accepted with no rejection or change",afterRejection:"Accepted after a rejection by you",afterRevalidation:"Accepted after an invalidation or change",
    providersTitle:"Provider participation",providersNote:"Shows who worked on the tasks, not who succeeded: acceptance belongs to the whole task and is not credited to the last provider.",
    pProvider:"Provider",pTasks:"Tasks",pAccepted:"Of them accepted",pSteps:"Steps",multi:(n:number)=>`${n===1?"1 task had":`${n} tasks had`} more than one provider.`,
    how:"How this is calculated",howItems:[
      "A task is a flow. It counts as started when it begins to run, not when it was planned.",
      "It is accepted when all its criteria have your \"met\" verdict and it is still valid: if you changed a criterion or the evidence changed, it goes back to awaiting acceptance.",
      "The time ends at your last valid verdict. A task with several criteria counts once.",
      "An intervention is a decision of yours that was recorded. Automatic actions, commands allowed by saved rules, requests that expired and technical queries do not count.",
    ],
    tasksTitle:"Tasks behind the figure",tasksNone:"There are no tasks in this list.",load:"Loading tasks…",loadError:"The list could not be loaded.",more:"Show more",close:"Close list",
    filterNames:{accepted:"Accepted",awaiting:"Awaiting acceptance",interventions:"With interventions",withoutCriteria:"Without criteria",partial:"Incomplete history"} as Record<OutcomeFilter,string>,
    shown:(n:number,total:number)=>`Showing ${n} of ${total}`,open:"Open task",
    row:{elapsed:"Until accepted",lag:"Review wait",agent:"Agent time",interventions:"Interventions",reopened:"Reopened: an earlier verdict is no longer valid",incomplete:"incomplete history, at least",lost:"a decision could not be recorded, at least",unknown:"could not be checked, at least",none:"None",steps:(ran:number,timed:number)=>`${timed} of ${ran} steps with a duration`},
    states:{running:"Running",done:"Finished",stopped:"Stopped",failed:"Failed",interrupted:"Interrupted"} as Record<string,string>,
    count:{approvals:(n:number)=>n===1?"1 approval":`${n} approvals`,rejections:(n:number)=>n===1?"1 rejection":`${n} rejections`,corrections:(n:number)=>n===1?"1 correction":`${n} corrections`},
  },
} as const;

const periodKey=(p:OutcomePeriod)=>p===null?"all":String(p);
const when=(iso:string|null,language:Language)=>iso?new Date(iso).toLocaleString(language,{dateStyle:"medium",timeStyle:"short"}):"";

/** Work outcomes inside the dashboard. Read only: it asks the engine for aggregated numbers and lists the tasks behind them on demand. */
export function Outcomes({language,open,onOpenTask}:{language:Language;open:boolean;onOpenTask:(department:string,target:{task:string})=>void}){
  const c=copy[language];
  const [days,setDays]=useState<OutcomePeriod>(30);
  const [department,setDepartment]=useState<string|null>(null);
  const [data,setData]=useState<OutcomesData|null>(null);
  const [failed,setFailed]=useState(false);
  const [loading,setLoading]=useState(false);
  const [filter,setFilter]=useState<OutcomeFilter|null>(null);
  const [list,setList]=useState<{items:OutcomeTask[];total:number;hasMore:boolean}|null>(null);
  const [listState,setListState]=useState<"idle"|"loading"|"failed">("idle");
  const generation=useRef(0);
  const listGeneration=useRef(0);
  const loadedAt=useRef(0);
  const scope=useRef("");
  const listHeading=useRef<HTMLHeadingElement>(null);

  const load=useCallback(()=>{
    const mine=++generation.current;
    setLoading(true);
    dashboardOutcomes(days,department).then(result=>{if(mine===generation.current){setData(result);setFailed(false);loadedAt.current=Date.now()}})
      .catch(()=>{if(mine===generation.current)setFailed(true)}).finally(()=>{if(mine===generation.current)setLoading(false)});
  },[days,department]);
  // A new scope (period or department) starts over; the same scope is refreshed at most once a minute when the dashboard opens.
  useEffect(()=>{
    if(!open)return;
    const key=`${days}|${department}`;
    if(scope.current!==key){scope.current=key;loadedAt.current=0;listGeneration.current++;setFilter(null);setList(null);setListState("idle")}
    if(Date.now()-loadedAt.current>60000)load();
  },[open,days,department,load]);

  const fetchPage=useCallback((next:OutcomeFilter,offset:number)=>{
    const mine=++listGeneration.current;
    setListState("loading");
    dashboardOutcomeTasks(days,department,next,offset,PAGE).then(result=>{
      if(mine!==listGeneration.current)return;
      setList(prev=>({items:offset===0||!prev?result.items:[...prev.items,...result.items],total:result.total,hasMore:result.hasMore}));setListState("idle");
    }).catch(()=>{if(mine===listGeneration.current)setListState("failed")});
  },[days,department]);
  const show=(next:OutcomeFilter)=>{setFilter(next);setList(null);fetchPage(next,0);window.setTimeout(()=>listHeading.current?.focus({preventScroll:false}),0)};

  const r=data?read(data):null;
  const fmt=(n:number)=>n.toLocaleString(language);
  const stat=(label:string,value:string,hint?:string)=><div className={styles.stat}><dt>{label}</dt><dd>{value}</dd>{hint&&<small>{hint}</small>}</div>;
  const groups=data?interventionGroups(data.interventions.byKind):null;
  const chosenDepartment=data&&department!==null&&!data.departments.some(d=>d.id===department)?department:null;

  return <section className={styles.panel} aria-labelledby="dash-outcomes-title" aria-busy={loading}>
    <header className={styles.header}>
      <div><h3 id="dash-outcomes-title">{c.title}</h3><p>{c.note}</p></div>
      <div className={styles.controls}>
        <label><span>{c.period}</span><select value={periodKey(days)} onChange={e=>setDays(e.target.value==="all"?null:Number(e.target.value) as OutcomePeriod)}>{OUTCOME_PERIODS.map(p=><option key={periodKey(p)} value={periodKey(p)}>{c.periods[periodKey(p)]}</option>)}</select></label>
        <label><span>{c.department}</span><select value={department??""} onChange={e=>setDepartment(e.target.value||null)}><option value="">{c.allDepartments}</option>
          {data?.departments.map(d=><option key={d.id} value={d.id}>{d.name??d.id}</option>)}{chosenDepartment&&<option value={chosenDepartment}>{chosenDepartment}</option>}</select></label>
        <button type="button" className="alt compact" disabled={loading} onClick={load}>{loading?c.refreshing:c.refresh}</button>
      </div>
    </header>
    {!data&&loading&&<p role="status" className={styles.note}>{c.loading}</p>}
    {failed&&<p role="alert" className={styles.warning}>{c.error} {data&&c.stale} <button type="button" className="link-button" onClick={load}>{c.retry}</button></p>}
    {data&&r&&(r.empty?<p className={styles.note}>{c.empty}</p>:<>
      <h4 className={styles.sub}>{c.summary}</h4>
      <p className={styles.note}>{c.summaryNote}</p>
      <dl className={styles.tiles}>
        {stat(c.started,fmt(data.tasks.started))}
        {stat(c.accepted,fmt(data.tasks.accepted))}
        {stat(c.awaiting,fmt(data.tasks.awaiting),c.awaitingHint(data.tasks.awaitingFinished))}
        {stat(c.withoutCriteria,fmt(data.tasks.withoutCriteria),data.tasks.withoutCriteria?c.withoutHint:undefined)}
      </dl>
      <div className={styles.cards}>
        <article className={styles.card} aria-labelledby="dash-outcomes-time">
          <h4 id="dash-outcomes-time">{c.timeTitle}</h4><p className={styles.note}>{c.timeNote}</p>
          {data.acceptance.elapsedSeconds?<>
            <p className={styles.big}><span className="visually-hidden">{c.median}: </span>{spanText(data.acceptance.elapsedSeconds.median)}<small>{c.median}</small></p>
            <p className={styles.note}>{c.timeOf(data.acceptance.elapsedSeconds.n,data.tasks.withCriteria)}</p>
            <dl className={styles.rows}>
              {data.acceptance.elapsedSeconds.n>=10&&<div><dt>{c.typical90}</dt><dd>{spanText(data.acceptance.elapsedSeconds.p90)}</dd></div>}
              <div><dt>{c.fastest}</dt><dd>{spanText(data.acceptance.elapsedSeconds.min)}</dd></div>
              <div><dt>{c.slowest}</dt><dd>{spanText(data.acceptance.elapsedSeconds.max)}</dd></div>
              <div><dt>{c.review}</dt><dd>{spanText(data.acceptance.reviewLagSeconds?.median)}<small>{data.acceptance.reviewLagSeconds?c.n(data.acceptance.reviewLagSeconds.n):c.reviewHint}</small></dd></div>
              <div><dt>{c.agent}</dt><dd>{spanText(data.acceptance.agentMs===null?null:data.acceptance.agentMs.median/1000)}<small>{data.acceptance.agentMs?c.n(data.acceptance.agentMs.n):c.agentHint}</small></dd></div>
            </dl>
          </>:<p className={styles.empty}>{c.timeNone}</p>}
          <div className={styles.actions}>
            {data.tasks.accepted>0&&<button type="button" className="alt compact" aria-pressed={filter==="accepted"} onClick={()=>show("accepted")}>{c.seeAccepted}</button>}
            {data.tasks.awaiting>0&&<button type="button" className="alt compact" aria-pressed={filter==="awaiting"} onClick={()=>show("awaiting")}>{c.seeAwaiting}</button>}
          </div>
        </article>
        <article className={styles.card} aria-labelledby="dash-outcomes-int">
          <h4 id="dash-outcomes-int">{c.intTitle}</h4><p className={styles.note}>{c.intNote}</p>
          {data.interventions.perTask&&groups?<>
            <p className={styles.big}>{average(data.interventions.perTask.mean,language)}<small>{c.perTask}</small></p>
            <p className={styles.note}>{c.intOf(data.interventions.counted)}. {c.intMedian(data.interventions.perTask.median,data.interventions.perTask.max)}. {c.intNone(data.interventions.perTask.withNone,data.interventions.counted)}.</p>
            <dl className={styles.rows}>{(["approvals","rejections","corrections"] as const).map(g=><div key={g}><dt>{c.groups[g]}<small>{c.groupHint[g]}</small></dt><dd>{fmt(groups[g])}</dd></div>)}</dl>
            {data.interventions.commandWait.tasks>0&&<p className={styles.note}>{c.commandWait(data.interventions.commandWait.ms,data.interventions.commandWait.tasks)}</p>}
          </>:<p className={styles.empty}>{c.intUnknown}</p>}
          <div className={styles.actions}>
            {data.interventions.total>0&&<button type="button" className="alt compact" aria-pressed={filter==="interventions"} onClick={()=>show("interventions")}>{c.seeInterventions}</button>}
          </div>
        </article>
      </div>
      <section aria-labelledby="dash-outcomes-cover" className={styles.coverage}>
        <h4 id="dash-outcomes-cover" className={styles.sub}>{c.coverage}</h4>
        <p className={styles.note}>{c.coverageNote}</p>
        {r.caveats.length===0?<p className={styles.note}>{c.coverageOk}</p>:<ul className={styles.caveats}>
          {r.caveats.map(k=><li key={k}>{k==="truncated"?c.caveat.truncated(data.limit):k==="unverifiable"?c.caveat.unverifiable(data.tasks.withoutCriteria):k==="partialHistory"?c.caveat.partialHistory(data.interventions.partialHistory-data.interventions.lostEvents-data.interventions.unverified,data.interventions.since?when(data.interventions.since,language):null):k==="lostEvents"?c.caveat.lostEvents(data.interventions.lostEvents):k==="unverified"?c.caveat.unverified(data.interventions.unverified):k==="agentTime"?c.caveat.agentTime(data.acceptance.agentTimeMissing):c.caveat.inconsistent(data.acceptance.excluded.inconsistentDates)}
            {k==="unverifiable"&&<> <button type="button" className="link-button" onClick={()=>show("withoutCriteria")}>{c.filterNames.withoutCriteria}</button></>}
            {(k==="partialHistory"||k==="lostEvents"||k==="unverified")&&<> <button type="button" className="link-button" onClick={()=>show("partial")}>{c.filterNames.partial}</button></>}</li>)}
        </ul>}
        <p className={styles.note}>{c.notCovered}</p>
      </section>
      {filter&&<section aria-labelledby="dash-outcomes-list" className={styles.list}>
        <div className={styles.listHead}><h4 id="dash-outcomes-list" ref={listHeading} tabIndex={-1}>{c.tasksTitle}</h4><button type="button" className="alt compact" onClick={()=>{setFilter(null);setList(null);listGeneration.current++;setListState("idle")}}>{c.close}</button></div>
        <div className={styles.tabs} role="group" aria-label={c.tasksTitle}>{filters.map(f=><button key={f} type="button" aria-pressed={filter===f} onClick={()=>show(f)}>{c.filterNames[f]}</button>)}</div>
        {listState==="failed"&&<p role="alert" className={styles.warning}>{c.loadError} <button type="button" className="link-button" onClick={()=>fetchPage(filter,list?.items.length??0)}>{c.retry}</button></p>}
        {!list&&listState==="loading"&&<p role="status" className={styles.note}>{c.load}</p>}
        {list&&list.total===0&&<p className={styles.note}>{c.tasksNone}</p>}
        {list&&list.items.length>0&&<ul className={styles.items}>{list.items.map(t=><TaskRow key={t.flowId} task={t} language={language} onOpen={()=>onOpenTask(t.departmentId,{task:t.id})}/>)}</ul>}
        {list&&list.total>0&&<p className={styles.note} role="status">{c.shown(list.items.length,list.total)}</p>}
        {list?.hasMore&&<button type="button" className="alt compact" disabled={listState==="loading"} onClick={()=>fetchPage(filter,list.items.length)}>{listState==="loading"?c.load:c.more}</button>}
      </section>}
      <details className={styles.details}>
        <summary>{c.providersTitle}</summary>
        <p className={styles.note}>{c.providersNote}</p>
        {data.providers.length===0?<p className={styles.note}>—</p>:<div className={styles.tableWrap}><table className={styles.table}><caption className="visually-hidden">{c.providersTitle}</caption>
          <thead><tr><th scope="col">{c.pProvider}</th><th scope="col">{c.pTasks}</th><th scope="col">{c.pAccepted}</th><th scope="col">{c.pSteps}</th></tr></thead>
          <tbody>{data.providers.map(p=><tr key={p.provider}><th scope="row">{PROVIDER_LABELS[p.provider]??p.provider}</th><td>{fmt(p.tasks)}</td><td>{fmt(p.accepted)}</td><td>{fmt(p.steps)}</td></tr>)}</tbody></table></div>}
        {data.multiProvider>0&&<p className={styles.note}>{c.multi(data.multiProvider)}</p>}
      </details>
      <details className={styles.details}>
        <summary>{c.firstTitle}</summary>
        <p className={styles.note}>{c.firstNote}</p>
        <dl className={styles.rows}>
          <div><dt>{c.first}</dt><dd>{fmt(data.firstReview.first)}</dd></div>
          <div><dt>{c.afterRejection}</dt><dd>{fmt(data.firstReview.afterRejection)}</dd></div>
          <div><dt>{c.afterRevalidation}</dt><dd>{fmt(data.firstReview.afterRevalidation)}</dd></div>
        </dl>
      </details>
      <details className={styles.details}>
        <summary>{c.how}</summary>
        <ul className={styles.caveats}>{c.howItems.map(item=><li key={item}>{item}</li>)}</ul>
      </details>
    </>)}
  </section>;
}

function TaskRow({task,language,onOpen}:{task:OutcomeTask;language:Language;onOpen:()=>void}){
  const c=copy[language];
  const g=interventionGroups(task.interventions.byKind);
  const parts=[g.approvals&&c.count.approvals(g.approvals),g.rejections&&c.count.rejections(g.rejections),g.corrections&&c.count.corrections(g.corrections)].filter(Boolean) as string[];
  const providers=task.providers.map(p=>PROVIDER_LABELS[p.provider]??p.provider).join(", ");
  return <li className={styles.item}>
    <div className={styles.itemMain}>
      <strong>{task.title||"—"}</strong>
      <small>{[task.departmentName??task.departmentId,c.states[task.status]??task.status,when(task.createdAt,language)].filter(Boolean).join(" · ")}</small>
      <dl className={styles.facts}>
        {task.acceptedAt&&<div><dt>{c.row.elapsed}</dt><dd>{spanText(task.elapsedSeconds)}</dd></div>}
        {task.reviewLagSeconds!==null&&<div><dt>{c.row.lag}</dt><dd>{spanText(task.reviewLagSeconds)}</dd></div>}
        {task.acceptedAt&&<div><dt>{c.row.agent}</dt><dd>{task.agentMs===null?"—":spanText(task.agentMs/1000)}{task.agentMs===null&&<small>{c.row.steps(task.steps.ran,task.steps.timed)}</small>}</dd></div>}
        <div><dt>{c.row.interventions}</dt><dd>{task.interventions.complete?(parts.length?parts.join(", "):c.row.none):`${task.interventions.coverage==="lostEvents"?c.row.lost:task.interventions.coverage==="unknown"?c.row.unknown:c.row.incomplete} ${task.interventions.total}`}</dd></div>
      </dl>
      {task.reopened&&<small className={styles.flag}>{c.row.reopened}</small>}
      {providers&&<small>{providers}</small>}
    </div>
    <button type="button" className="alt compact" onClick={onOpen}>{c.open}<span className="visually-hidden">: {task.title}</span></button>
  </li>;
}
