import React,{useEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {TaskFile} from "./TaskFile";
import {reviewCriterion,taskAcceptance} from "./api";
import {ACCEPTANCE_FILTERS,acceptanceEmpty,canReview,correctionDraft,filterCounts,filterCriteria,splitStale,type AcceptanceFilter} from "./acceptanceView";
import {shortPath} from "./impactView";
import type {AcceptanceClaim,AcceptanceCriterion,AcceptanceFact,AcceptanceStatus,EvidenceStaleReason,TaskAcceptance as Acceptance} from "./types";
import styles from "./TaskAcceptance.module.css";

const text={
  es:{
    title:"Aceptación",intro:"Qué requisitos aprobaste con el plan, con qué evidencia y cuáles siguen pendientes. Es tu revisión: el estado de ejecución de la tarea es independiente.",
    refresh:"Actualizar",retry:"Reintentar",loading:"Cargando criterios…",error:"No se pudieron cargar los criterios de aceptación.",
    unsupported:"Esta tarea no viene de un plan, así que no tiene criterios de aceptación.",
    none:"Este plan no tiene criterios de aceptación. Los planes nuevos pueden incluirlos y se aprueban junto con el plan.",
    notStarted:"La tarea aún no empezó: podrás revisar los criterios cuando se ejecute.",
    totals:(m:number,n:number,p:number)=>`${m} cumplidos · ${n} no cumplidos · ${p} pendientes`,
    filtersLabel:"Filtrar criterios",filters:{all:"Todos",pending:"Pendientes",met:"Cumplidos",notMet:"No cumplidos",noEvidence:"Sin evidencia"},
    emptyFilter:"Ningún criterio coincide con este filtro.",
    list:"Criterios de aceptación",status:{pending:"Pendiente",met:"Cumplido",notMet:"No cumplido"} as Record<AcceptanceStatus,string>,
    icon:{pending:"○",met:"✓",notMet:"✕"} as Record<AcceptanceStatus,string>,
    agentSays:{met:"El agente afirma que se cumple",notMet:"El agente afirma que no se cumple"},
    evidence:(n:number)=>n===0?"Sin evidencia registrada":n===1?"1 hecho registrado":`${n} hechos registrados`,
    reviewStale:"Revisión desactualizada",
    inspector:"Detalle del criterio",back:"Volver a los criterios",inspectorEmpty:"Elige un criterio para ver su evidencia y revisarlo.",
    criterion:(n:number)=>`Criterio ${n}`,
    yourReview:"Tu revisión",reviewHelp:"Solo tu revisión marca un criterio como cumplido o no cumplido. Sin ella queda pendiente.",
    reviewedAt:"Revisado",noteLabel:"Nota de revisión (opcional)",
    mark:{met:"Marcar cumplido",notMet:"Marcar no cumplido",pending:"Volver a pendiente"} as Record<AcceptanceStatus,string>,
    saving:"Guardando…",saved:"Revisión guardada.",saveFailed:"No se pudo guardar la revisión. Inténtalo de nuevo.",reviewLocked:"La revisión se habilita cuando la tarea empieza.",
    staleReview:"Esta revisión es de una redacción anterior del criterio y ya no cuenta. Revísalo de nuevo.",
    statements:"Lo que afirmaron los agentes",statementsHelp:"Son afirmaciones, no resultados: ninguna cumple el criterio por sí sola.",noStatements:"Ningún agente informó sobre este criterio.",
    claimMet:"afirma: cumplido",claimNotMet:"afirma: no cumplido",step:(n:number)=>`paso ${n}`,
    facts:"Hechos registrados por la app",factsHelp:"Archivos y comandos que un agente nombró y que la app registró en esta tarea. Un comando exitoso solo muestra que se ejecutó; no demuestra por sí solo que el criterio se cumpla.",
    noFacts:"Pendiente: no hay evidencia registrada vinculada a este criterio.",
    file:"Archivo",command:"Comando",change:{created:"creado",edited:"editado",deleted:"borrado",moved:"movido"} as Record<string,string>,
    exit:(c:number|null|undefined)=>c==null?"sin código de salida":`código de salida ${c}`,commandStatus:{completed:"terminó",failed:"falló",running:"en curso",interrupted:"interrumpido",rejected:"rechazado",cancelled:"cancelado"} as Record<string,string>,
    stale:"Desactualizado",staleItems:(n:number)=>n===1?"1 elemento desactualizado":`${n} elementos desactualizados`,
    staleWhy:{criterionChanged:"el criterio cambió después",retried:"el paso se reintentó después",fileUndone:"el cambio del archivo se deshizo",fileGone:"el cambio ya no está registrado",commandGone:"la ejecución ya no está registrada"} as Record<EvidenceStaleReason,string>,
    viewFile:"Ver el archivo",
    correction:"Pedir corrección",correctionHelp:"Prepara un mensaje en el chat con este criterio y tu nota. Lo envías tú.",correctionDone:"Mensaje preparado en el chat. Revísalo y envíalo.",
  },
  en:{
    title:"Acceptance",intro:"What requirements you approved with the plan, with what evidence, and which are still pending. It is your review: the task's execution status is separate.",
    refresh:"Refresh",retry:"Retry",loading:"Loading criteria…",error:"Could not load the acceptance criteria.",
    unsupported:"This task does not come from a plan, so it has no acceptance criteria.",
    none:"This plan has no acceptance criteria. New plans can include them, and they are approved together with the plan.",
    notStarted:"The task has not started yet: you can review the criteria once it runs.",
    totals:(m:number,n:number,p:number)=>`${m} met · ${n} not met · ${p} pending`,
    filtersLabel:"Filter criteria",filters:{all:"All",pending:"Pending",met:"Met",notMet:"Not met",noEvidence:"No evidence"},
    emptyFilter:"No criterion matches this filter.",
    list:"Acceptance criteria",status:{pending:"Pending",met:"Met",notMet:"Not met"} as Record<AcceptanceStatus,string>,
    icon:{pending:"○",met:"✓",notMet:"✕"} as Record<AcceptanceStatus,string>,
    agentSays:{met:"Agent says it is met",notMet:"Agent says it is not met"},
    evidence:(n:number)=>n===0?"No evidence recorded":n===1?"1 recorded fact":`${n} recorded facts`,
    reviewStale:"Outdated review",
    inspector:"Criterion details",back:"Back to criteria",inspectorEmpty:"Choose a criterion to see its evidence and review it.",
    criterion:(n:number)=>`Criterion ${n}`,
    yourReview:"Your review",reviewHelp:"Only your review marks a criterion as met or not met. Without it, it stays pending.",
    reviewedAt:"Reviewed",noteLabel:"Review note (optional)",
    mark:{met:"Mark as met",notMet:"Mark as not met",pending:"Back to pending"} as Record<AcceptanceStatus,string>,
    saving:"Saving…",saved:"Review saved.",saveFailed:"Could not save the review. Try again.",reviewLocked:"Review is available once the task starts.",
    staleReview:"This review is for an earlier wording of the criterion and no longer counts. Review it again.",
    statements:"What the agents stated",statementsHelp:"These are statements, not results: none of them meets the criterion on its own.",noStatements:"No agent reported on this criterion.",
    claimMet:"states: met",claimNotMet:"states: not met",step:(n:number)=>`step ${n}`,
    facts:"Facts recorded by the app",factsHelp:"Files and commands an agent named that the app recorded in this task. A successful command only shows that it ran; by itself it does not prove the criterion is met.",
    noFacts:"Pending: no recorded evidence is linked to this criterion.",
    file:"File",command:"Command",change:{created:"created",edited:"edited",deleted:"deleted",moved:"moved"} as Record<string,string>,
    exit:(c:number|null|undefined)=>c==null?"no exit code":`exit code ${c}`,commandStatus:{completed:"finished",failed:"failed",running:"running",interrupted:"interrupted",rejected:"rejected",cancelled:"cancelled"} as Record<string,string>,
    stale:"Outdated",staleItems:(n:number)=>n===1?"1 outdated item":`${n} outdated items`,
    staleWhy:{criterionChanged:"the criterion changed afterwards",retried:"the step was retried afterwards",fileUndone:"the file change was undone",fileGone:"the change is no longer recorded",commandGone:"the run is no longer recorded"} as Record<EvidenceStaleReason,string>,
    viewFile:"View the file",
    correction:"Request correction",correctionHelp:"Prepares a chat message with this criterion and your note. You send it.",correctionDone:"Message prepared in the chat. Review it and send it.",
  },
};
type Copy=typeof text.es;

function Status({status,c,stale}:{status:AcceptanceStatus;c:Copy;stale?:boolean}){
  return <span className={styles.chip} data-status={status} data-tone={stale?"stale":undefined}><span aria-hidden="true">{c.icon[status]}</span>{c.status[status]}</span>;
}
function Fact({fact,c,context}:{fact:AcceptanceFact;c:Copy;context:{departmentId:string;taskId:string;es:boolean}}){
  const [viewing,setViewing]=useState(false);
  const f=fact.facts??{};
  return <li className={styles.fact} data-stale={fact.stale}>
    <strong>{fact.type==="command"?c.command:c.file}{fact.stale&&<> · <span className={styles.chip} data-tone="stale">{c.stale}</span></>}</strong>
    {fact.type==="command"
      ?<><code>{fact.subject}</code><small>{c.commandStatus[f.status??""]??f.status} · {c.exit(f.exitCode)}</small></>
      :<><span title={fact.subject??""}>{shortPath(fact.subject??"")}</span>{f.change&&<small>{c.change[f.change]??f.change}</small>}</>}
    {fact.stale&&fact.staleReason&&<small>{c.staleWhy[fact.staleReason]}</small>}
    {fact.type==="file"&&!fact.stale&&fact.subject&&<><button type="button" className="alt compact" aria-expanded={viewing} onClick={()=>setViewing(v=>!v)}>{c.viewFile}</button>{viewing&&<TaskFile {...context} path={fact.subject}/>}</>}
  </li>;
}
function Statement({claim,c,context}:{claim:AcceptanceClaim;c:Copy;context:{departmentId:string;taskId:string;es:boolean}}){
  return <li className={styles.statement} data-stale={claim.stale}>
    <strong>{claim.agent??c.step(claim.step)} · {claim.claim==="met"?c.claimMet:c.claimNotMet}{claim.stale&&<> · <span className={styles.chip} data-tone="stale">{c.stale}</span></>}</strong>
    <small>{c.step(claim.step)}</small>
    {claim.note&&<span>{claim.note}</span>}
    {claim.stale&&claim.staleReason&&<small>{c.staleWhy[claim.staleReason]}</small>}
    {claim.evidence.length>0&&<ul className={styles.facts}>{claim.evidence.map(e=><Fact key={e.id} fact={e} c={c} context={context}/>)}</ul>}
  </li>;
}

function Inspector({criterion,c,es,taskTitle,departmentId,taskId,reviewable,onSaved,onCorrection,heading}:{criterion:AcceptanceCriterion;c:Copy;es:boolean;taskTitle:string;departmentId:string;taskId:string;reviewable:boolean;
  onSaved:(data:Acceptance)=>void;onCorrection:(text:string)=>void;heading:React.RefObject<HTMLHeadingElement|null>}){
  const [note,setNote]=useState(criterion.review?.note??"");
  const [state,setState]=useState<"idle"|"saving"|"saved"|"error"|"prepared">("idle");
  const context={departmentId,taskId,es};
  const claims=splitStale(criterion.claims);
  async function mark(verdict:AcceptanceStatus){
    setState("saving");
    try{onSaved(await reviewCriterion(departmentId,taskId,criterion.id,verdict,note));setState("saved")}
    catch{setState("error")}
  }
  const facts=criterion.claims.flatMap(x=>x.evidence);
  return <>
    <h4 ref={heading} tabIndex={-1}>{c.criterion(criterion.number)}<Status status={criterion.status} c={c}/></h4>
    <p>{criterion.text}</p>
    <section className={styles.section} aria-labelledby={`rv-${criterion.id}`}>
      <h5 id={`rv-${criterion.id}`}>{c.yourReview}</h5>
      <p className={styles.note}>{c.reviewHelp}</p>
      {criterion.review?.stale&&<p className={styles.warn} role="status">{c.staleReview}</p>}
      {criterion.review&&!criterion.review.stale&&<p className={styles.note}>{c.reviewedAt}: {criterion.review.reviewedAt}{criterion.review.note?` · ${criterion.review.note}`:""}</p>}
      {reviewable?<div className={styles.review}>
        <label>{c.noteLabel}<textarea rows={2} maxLength={400} value={note} onChange={e=>{setNote(e.target.value);setState("idle")}}/></label>
        <div className={styles.verdicts} role="group" aria-label={c.yourReview}>
          {(["met","notMet","pending"] as const).map(v=><button key={v} type="button" className={v==="met"?"compact":"alt compact"} aria-pressed={criterion.status===v&&!criterion.review?.stale} disabled={state==="saving"} onClick={()=>void mark(v)}>{c.mark[v]}</button>)}
        </div>
        <small role={state==="error"?"alert":"status"}>{state==="saving"?c.saving:state==="saved"?c.saved:state==="error"?c.saveFailed:""}</small>
      </div>:<p className={styles.note}>{c.reviewLocked}</p>}
    </section>
    <section className={styles.section} aria-labelledby={`st-${criterion.id}`}>
      <h5 id={`st-${criterion.id}`}>{c.statements}</h5>
      <p className={styles.note}>{c.statementsHelp}</p>
      {criterion.claims.length===0?<p className={styles.note}>{c.noStatements}</p>
        :<ul className={styles.facts}>{[...claims.current,...claims.stale].map(x=><Statement key={x.id} claim={x} c={c} context={context}/>)}</ul>}
    </section>
    <section className={styles.section} aria-labelledby={`fa-${criterion.id}`}>
      <h5 id={`fa-${criterion.id}`}>{c.facts}</h5>
      <p className={styles.note}>{c.factsHelp}</p>
      {criterion.evidenceCount===0&&<p className={styles.warn} role="note">{c.noFacts}</p>}
      {facts.length>0&&<p className={styles.note}>{c.evidence(criterion.evidenceCount)}{facts.some(f=>f.stale)?` · ${c.staleItems(facts.filter(f=>f.stale).length)}`:""}</p>}
    </section>
    <section className={styles.section}>
      <div className={styles.actions}><button type="button" className="alt compact" onClick={()=>{onCorrection(correctionDraft(criterion,taskTitle,note,es));setState("prepared")}}>{c.correction}</button></div>
      <p className={styles.note} role="status">{state==="prepared"?c.correctionDone:c.correctionHelp}</p>
    </section>
  </>;
}

/** The Acceptance tab of a task: the plan's criteria with their status, the evidence linked to each and the user's own review.
 *  The engine decides every status and link; nothing here runs a command or calls a model. */
export function TaskAcceptance({departmentId,taskId,taskTitle,language,active,onRequestCorrection}:{departmentId:string;taskId:string;taskTitle:string;language:Language;active:boolean;onRequestCorrection:(text:string)=>void}){
  const c=text[language==="es"?"es":"en"];
  const es=language==="es";
  const [data,setData]=useState<Acceptance|null>(null);
  const [state,setState]=useState<"idle"|"loading"|"error"|"ready">("idle");
  const [filter,setFilter]=useState<AcceptanceFilter>("all");
  const [selected,setSelected]=useState<string|null>(null);
  const request=useRef(0);
  const heading=useRef<HTMLHeadingElement>(null);
  useEffect(()=>()=>{request.current+=1},[]);
  async function load(){
    const mine=++request.current;
    setState("loading");
    try{const value=await taskAcceptance(departmentId,taskId);if(request.current===mine){setData(value);setState("ready")}}
    catch{if(request.current===mine)setState("error")}
  }
  useEffect(()=>{if(active&&state==="idle"){const timer=window.setTimeout(()=>void load(),0);return ()=>window.clearTimeout(timer)}},[active,state]);
  const empty=data?acceptanceEmpty(data):null;
  const visible=data?filterCriteria(data.criteria,filter):[];
  const current=data?.criteria.find(x=>x.id===selected)??null;
  const counts=data?filterCounts(data):null;
  return <div className={styles.host}><div className={styles.acceptance} aria-busy={state==="loading"}>
    <div className={styles.head}>
      <h3>{c.title}</h3>
      {state!=="loading"&&<button type="button" className="alt compact" onClick={()=>void load()}>{state==="error"?c.retry:c.refresh}</button>}
    </div>
    <p className={styles.note}>{c.intro}</p>
    {state==="loading"&&!data&&<p role="status">{c.loading}</p>}
    {state==="error"&&<p role="alert" className="tk-error">{c.error}</p>}
    {data&&empty==="unsupported"&&<p className={styles.empty}>{c.unsupported}</p>}
    {data&&empty==="none"&&<p className={styles.empty}>{c.none}</p>}
    {data&&!empty&&counts&&<>
      {data.started===false&&<p className={styles.warn} role="note">{c.notStarted}</p>}
      <ul className={styles.totals} aria-label={c.totals(data.summary.met,data.summary.notMet,data.summary.pending)}><li>{c.totals(data.summary.met,data.summary.notMet,data.summary.pending)}</li></ul>
      <div className={styles.filters} role="group" aria-label={c.filtersLabel}>
        {ACCEPTANCE_FILTERS.map(f=><button key={f} type="button" aria-pressed={filter===f} onClick={()=>setFilter(f)}>{c.filters[f]} ({counts[f]})</button>)}
      </div>
      <div className={styles.explorer} data-detail={current?"open":"closed"}>
        <div className={styles.master}>
          {visible.length===0?<p className={styles.note}>{c.emptyFilter}</p>
            :<ul className={styles.list} aria-label={c.list}>{visible.map(item=><li key={item.id}>
              <button type="button" className={styles.item} aria-current={item.id===selected} onClick={()=>{setSelected(item.id);window.setTimeout(()=>heading.current?.focus(),0)}}>
                <span className={styles.itemText}><span className={styles.number}>{item.number}.</span><span>{item.text}</span></span>
                <span className={styles.meta}>
                  <Status status={item.status} c={c}/>
                  {item.review?.stale&&<span className={styles.chip} data-tone="stale">{c.reviewStale}</span>}
                  {item.agentClaim&&<span>{c.agentSays[item.agentClaim]}</span>}
                  <span>{c.evidence(item.evidenceCount)}</span>
                </span>
              </button>
            </li>)}</ul>}
        </div>
        <aside className={styles.inspector} aria-label={c.inspector}>
          <button type="button" className={"alt compact "+styles.back} onClick={()=>setSelected(null)}>← {c.back}</button>
          {current?<Inspector key={current.id+":"+current.version} criterion={current} c={c} es={es} taskTitle={taskTitle} departmentId={departmentId} taskId={taskId} reviewable={canReview(data)} onSaved={setData} onCorrection={onRequestCorrection} heading={heading}/>
            :<p className={styles.note}>{c.inspectorEmpty}</p>}
        </aside>
      </div>
    </>}
  </div></div>;
}
