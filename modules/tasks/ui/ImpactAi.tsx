import React,{useEffect,useId,useRef,useState} from "react";
import {impactAiCancel,impactAiPreview,impactAiRun} from "./api";
import type {ImpactCopy} from "./impactCopy.ts";
import type {AiAnalysis,AiLatest,AiPreview} from "./types";
import styles from "./ImpactAi.module.css";

type State="idle"|"loading"|"ready"|"error"|"running"|"cancelling";
const errorCode=(e:unknown)=>{const m=/impactAi\.([A-Za-z]+)/.exec(e instanceof Error?e.message:String(e));return m?.[1]};

function Result({latest,c,language,onReference}:{latest:AiLatest;c:ImpactCopy["ai"];language:"es"|"en";onReference:(id:string)=>void}){
  const analysis:AiAnalysis|null=latest.analysis;
  const date=new Date(latest.createdAt).toLocaleString(language==="es"?"es":"en");
  return <div className={styles.result}>
    <p><strong>{c.latest}</strong> · {c.meta(latest.provider,latest.model,latest.effort,date,latest.simulated)}</p>
    <p className={styles.validity} data-validity={latest.validity}>{c.validity[latest.validity]}</p>
    {analysis&&<>
      <p className={styles.untrusted}>{c.untrusted}</p>
      <h5>{c.summary}</h5><p>{analysis.summary}</p>
      <ul className={styles.findings}>{analysis.findings.map((f,i)=><li key={i} data-certainty={f.certainty}>
        <strong>{f.title}</strong> <span className={styles.badge} data-certainty={f.certainty}>{f.certainty==="observed"?"●":f.certainty==="possible"?"◐":"○"} {({observed:language==="es"?"Observado":"Observed",possible:language==="es"?"Posible":"Possible",unknown:language==="es"?"Desconocido":"Unknown"})[f.certainty]}</span>
        <p>{f.detail}</p>
        {f.downgraded&&<p className={styles.note}>{c.downgraded}</p>}
        {f.references.length>0&&<p className={styles.refs}><small>{c.references}:</small> {f.references.map(r=>r.type==="file"
          ?<button key={r.id} type="button" className="alt compact" title={r.id} onClick={()=>onReference(r.id.slice(5))}>{r.id.slice(5).split("/").pop()} · {c.openRef}</button>
          :<code key={r.id}>{r.id}</code>)}</p>}
      </li>)}</ul>
      {analysis.limits.length>0&&<><h5>{c.limits}</h5><ul>{analysis.limits.map((l,i)=><li key={i}>{l}</li>)}</ul></>}
      {analysis.rejectedReferences>0&&<p className={styles.note}>{c.rejected(analysis.rejectedReferences)}</p>}
      {analysis.droppedFindings>0&&<p className={styles.note}>{c.dropped(analysis.droppedFindings)}</p>}
    </>}
  </div>;
}

/** Optional AI analysis. Nothing here runs by itself: reading the preview builds a text locally, and only the explicit button after the
 *  user reviewed the context and confirmed it can reach a provider. Opening Impact does not load it; this section loads on request. */
export function ImpactAi({departmentId,taskId,c,language,onReference}:{departmentId:string;taskId:string;c:ImpactCopy["ai"];language:"es"|"en";onReference:(file:string)=>void}){
  const [state,setState]=useState<State>("idle");
  const [preview,setPreview]=useState<AiPreview|null>(null);
  const [open,setOpen]=useState(false);
  const [provider,setProvider]=useState("");
  const [model,setModel]=useState("");
  const [effort,setEffort]=useState("");
  const [consent,setConsent]=useState(false);
  const [error,setError]=useState<string|null>(null);
  const dialog=useRef<HTMLDialogElement>(null),opener=useRef<HTMLButtonElement>(null),request=useRef(0);
  const id=useId();
  useEffect(()=>()=>{request.current+=1},[]);

  async function load(){
    const mine=++request.current;
    setState("loading");setError(null);
    try{
      const value=await impactAiPreview(departmentId,taskId);
      if(request.current!==mine)return;
      setPreview(value);setState("ready");
      setProvider(p=>value.providers.some(x=>x.id===p)?p:value.providers[0]?.id??"");
    }catch{if(request.current===mine)setState("error")}
  }
  function show(){setConsent(false);setError(null);setOpen(true);void load()}
  useEffect(()=>{
    const el=dialog.current;
    if(!el)return;
    if(open&&!el.open)el.showModal();
    if(!open&&el.open)el.close();
  },[open]);
  const close=()=>{if(state==="running"||state==="cancelling")return;setOpen(false);opener.current?.focus()};

  const entry=preview?.providers.find(p=>p.id===provider);
  const models=entry?.models??null;
  const efforts=model?entry?.efforts??[]:[];
  const ready=!!preview&&state!=="loading"&&state!=="error";
  const canRun=ready&&preview.canRun&&!!entry&&consent&&state==="ready"&&!preview.running;
  async function run(){
    if(!preview||!entry)return;
    const mine=++request.current;
    setState("running");setError(null);
    try{
      const value=await impactAiRun(departmentId,taskId,{contextHash:preview.context.hash,provider:entry.id,...(model?{model}:{}),...(effort?{effort}:{})});
      if(request.current!==mine)return;
      setPreview(value);setState("ready");setConsent(false);
    }catch(e){
      if(request.current!==mine)return;
      const code=errorCode(e);
      setError(c.errors[code??"generic"]??c.errors.generic);
      // Whatever happened, the next run needs its own confirmation.
      setState("ready");setConsent(false);
      // The task moved on since the context was reviewed: bring the new context so the user can review it again.
      if(code==="contextChanged"){setConsent(false);void load()}
    }
  }
  async function cancel(){setState("cancelling");try{await impactAiCancel(departmentId,taskId)}catch{/* the run answers for itself */}}
  const busy=state==="running"||state==="cancelling";
  const provName=entry?.id??"";

  return <section className={styles.section} aria-labelledby={id+"-h"}>
    <h4 id={id+"-h"}>{c.section}</h4>
    <p>{c.lead}</p>
    <div className={styles.actions}>
      <button type="button" ref={opener} onClick={show}>{c.open}</button>
    </div>
    {preview?.latest&&<Result latest={preview.latest} c={c} language={language} onReference={onReference}/>}
    <dialog ref={dialog} className={styles.dialog} aria-labelledby={id+"-t"} onCancel={e=>{if(busy)e.preventDefault();else setOpen(false)}} onClose={()=>setOpen(false)}>
      <form method="dialog" onSubmit={e=>e.preventDefault()}>
        <header><h4 id={id+"-t"}>{c.title}</h4>
          <button type="button" className="alt compact" onClick={close} disabled={busy}>{c.close}</button></header>
        {state==="loading"&&<p role="status">{c.loading}</p>}
        {state==="error"&&<p role="alert">{c.loadError} <button type="button" className="alt compact" onClick={()=>void load()}>↻</button></p>}
        {ready&&preview&&<>
          <ul className={styles.facts} aria-label={c.privacyTitle}>
            <li data-emphasis>{provName?c.willSend(provName):c.noProvider}</li>
            <li>{c.quota}</li>
            <li>{c.readOnly}</li>
            <li>{c.noContents}</li>
            {preview.simulated&&<li>{c.simulatedNote}</li>}
          </ul>
          {preview.providers.length===0?<p role="alert">{c.noProviders}</p>:<div className={styles.choice}>
            <div><label htmlFor={id+"-provider"}>{c.provider}</label><select id={id+"-provider"} value={provider} disabled={busy} onChange={e=>{setProvider(e.target.value);setModel("");setEffort("");setConsent(false)}}>
              {preview.providers.map(p=><option key={p.id} value={p.id}>{p.id}</option>)}</select></div>
            <div><label htmlFor={id+"-model"}>{c.model}</label>{models?<select id={id+"-model"} value={model} disabled={busy} onChange={e=>{setModel(e.target.value);setEffort("");setConsent(false)}}>
              <option value="">{c.defaultModel}</option>{models.map(m=><option key={m} value={m}>{m}</option>)}</select>
              :<input id={id+"-model"} value={model} disabled={busy} placeholder={c.defaultModel} onChange={e=>{setModel(e.target.value.trim());setEffort("");setConsent(false)}}/>}</div>
            <div><label htmlFor={id+"-effort"}>{c.effort}</label><select id={id+"-effort"} value={effort} disabled={busy||!model} aria-describedby={model?undefined:id+"-need"} onChange={e=>{setEffort(e.target.value);setConsent(false)}}>
              <option value="">{c.defaultEffort}</option>{efforts.map(x=><option key={x} value={x}>{x}</option>)}</select>
              {!model&&<small id={id+"-need"}>{c.needModel}</small>}</div>
          </div>}
          <h5>{c.contextTitle}</h5>
          <p>{c.contextStats(preview.context.chars)} · {preview.context.sections.map(s=>c.included(s.included,s.found,c.section_[s.id]?.(s.found)??s.id)).join(" · ")}</p>
          {preview.context.truncated&&<p className={styles.note}>{c.truncated}</p>}
          {preview.context.redactions>0&&<p className={styles.note}>{c.redactions(preview.context.redactions)}</p>}
          {preview.context.withheldFiles>0&&<p className={styles.note}>{c.withheld(preview.context.withheldFiles)}</p>}
          <details className={styles.review}><summary>{c.review}</summary>
            <h6>{c.instructionsLabel}</h6><pre tabIndex={0}>{preview.context.instructions}</pre>
            <h6>{c.dataLabel}</h6><pre tabIndex={0}>{preview.context.text}</pre></details>
          {!preview.canRun&&<p role="note" className={styles.note}>{c.notRunnable}</p>}
          <label className={styles.consent}><input type="checkbox" checked={consent} disabled={busy||!preview.canRun||!entry} onChange={e=>setConsent(e.target.checked)}/> <span>{c.consent(provName||"…")}</span></label>
          {error&&<p role="alert" className={styles.error}>{error}</p>}
          {busy&&<p role="status">{state==="cancelling"?c.cancelling:c.running}</p>}
          <div className={styles.actions}>
            <button type="button" disabled={!canRun||busy} onClick={()=>void run()}>{state==="running"?c.running:c.run}</button>
            {busy&&<button type="button" className="alt" disabled={state==="cancelling"} onClick={()=>void cancel()}>{state==="cancelling"?c.cancelling:c.cancel}</button>}
          </div>
        </>}
      </form>
    </dialog>
  </section>;
}
