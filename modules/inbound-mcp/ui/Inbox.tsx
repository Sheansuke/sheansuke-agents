import React,{useCallback,useEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {simulationAvailable} from "../../../web/simulation";
import {backgroundPollAllowed} from "../../notifications";
import {acceptInboundItem,inboundItems,rejectInboundItem} from "./api";
import {inboundErrorText} from "./errors";
import {timeLabel} from "./logic";
import type {InboundItem,InboundMode} from "./types";
import {inboundChanged} from "./useInbound";

const copy={
  es:{
    title:"Bandeja",hint:"Peticiones que otras herramientas dejaron para el coordinador. No empiezan solas: aceptar las envía al chat como si las escribieras tú, y el coordinador te propone un plan que aún debes aprobar.",
    empty:"No hay peticiones esperando.",loadFailed:"No se pudo leer la bandeja.",from:"De",
    provenance:"Este texto viene de otra herramienta, no de ti.",refs:"Referencias",
    auto:"automático",autoTitle:"La aceptó la propia app porque activaste el modo automático para esta herramienta",mode:"Modo",simulated:"Simulado (sin uso)",live:"Real (usa tu cuota)",accept:"Aceptar",reject:"Rechazar",working:"Enviando…",
    coordinatorOff:"El coordinador está apagado en este departamento: enciéndelo para aceptar.",coordinatorBusy:"El coordinador está trabajando en otro mensaje: espera su respuesta para aceptar.",
    accepted:(who:string)=>`Aceptada: «${who}» está en el chat y el coordinador la planifica.`,
    followup:"Seguimiento",followupAccept:"Entregar",followupDone:(who:string)=>`Entregado: el seguimiento de «${who}» se aplicó donde indicaba la tarjeta.`,
    unconfirmed:"El mensaje quedó guardado en el chat. Revisa si el coordinador respondió antes de enviar otro seguimiento.",
    goesTo:{coordinator:"Va al coordinador como mensaje; si cambia el plan, tendrás que aprobarlo de nuevo.",
      stepNow:(n:number,a:string)=>`Va al paso ${n} (${a}). El paso está trabajando: se reinicia ahora con la indicación; lo que ya cambió en archivos se conserva.`,
      stepLater:(n:number,a:string)=>`Va al paso ${n} (${a}). El paso aún no empezó: la indicación se guarda y va cuando empiece.`,
      stepRetry:(n:number,a:string)=>`Va al paso ${n} (${a}). El paso falló: la indicación va con el siguiente intento, cuando lo reintentes.`} ,
    followupCheck:"Al aceptar, la app comprueba otra vez que la tarea siga igual; si ya cambió, lo rechaza.",
    decided:"Decididas",status:{pending:"Esperando",accepted:"Aceptada",rejected:"Rechazada",expired:"Venció"} as Record<string,string>,
    planReady:"tiene plan",
  },
  en:{
    title:"Inbox",hint:"Requests other tools left for the coordinator. They do not start by themselves: accepting sends them to the chat as if you typed them, and the coordinator proposes a plan that you still have to approve.",
    empty:"No requests are waiting.",loadFailed:"The Inbox could not be read.",from:"From",
    provenance:"This text came from another tool, not from you.",refs:"References",
    auto:"automatic",autoTitle:"The app accepted it by itself because you turned on automatic mode for this tool",mode:"Mode",simulated:"Simulated (no usage)",live:"Live (uses your quota)",accept:"Accept",reject:"Reject",working:"Sending…",
    coordinatorOff:"The coordinator is off in this department: turn it on to accept.",coordinatorBusy:"The coordinator is working on another message: wait for its reply to accept.",
    accepted:(who:string)=>`Accepted: “${who}” is in the chat and the coordinator is planning it.`,
    followup:"Follow-up",followupAccept:"Deliver",followupDone:(who:string)=>`Delivered: the follow-up from “${who}” was applied where the card said.`,
    unconfirmed:"The message was saved in the chat. Check whether the coordinator replied before sending another follow-up.",
    goesTo:{coordinator:"Goes to the coordinator as a message; if it changes the plan, you will have to approve it again.",
      stepNow:(n:number,a:string)=>`Goes to step ${n} (${a}). The step is working: it restarts now with the indication; files it already changed stay.`,
      stepLater:(n:number,a:string)=>`Goes to step ${n} (${a}). The step has not started: the indication is saved and goes with it when it starts.`,
      stepRetry:(n:number,a:string)=>`Goes to step ${n} (${a}). The step failed: the indication goes with its next attempt, when you retry it.`},
    followupCheck:"When you accept, the app checks the task again; if it changed, it refuses.",
    decided:"Decided",status:{pending:"Waiting",accepted:"Accepted",rejected:"Rejected",expired:"Expired"} as Record<string,string>,
    planReady:"has a plan",
  },
};

function followupDestination(t:NonNullable<InboundItem["target"]>,c:typeof copy.es):string{
  if(t.route==="coordinator")return c.goesTo.coordinator;
  const n=t.step??0,agent=t.agent??"";
  return t.stepStatus==="running"?c.goesTo.stepNow(n,agent):t.stepStatus==="failed"?c.goesTo.stepRetry(n,agent):c.goesTo.stepLater(n,agent);
}
function Card({item,c,language,mode,onMode,busy,blocked,onAccept,onReject}:{item:InboundItem;c:typeof copy.es;language:Language;mode:InboundMode;onMode:(m:InboundMode)=>void;busy:boolean;blocked:string;onAccept:()=>void;onReject:()=>void}){
  const id=`ib-card-${item.id}`;
  return <li className="ib-card" aria-labelledby={`${id}-who`}>
    <div className="ib-card-head"><b id={`${id}-who`}>{c.from}: {item.tokenName}</b><small>{timeLabel(item.createdAt,language)}</small></div>
    {item.title&&<strong className="ib-card-title">{item.kind==="followup"&&<span className="tk-chip">{c.followup}</span>} {item.title}</strong>}
    {item.kind==="followup"&&item.target&&<p className="ib-warn" role="note">{followupDestination(item.target,c)} {c.followupCheck}</p>}
    <p className="ib-warn" role="note">{c.provenance}</p>
    {/* Plain text only: whatever the caller wrote is never interpreted. */}
    <pre className="ib-text" tabIndex={0} aria-label={item.title||item.tokenName}>{item.text}</pre>
    {item.references.length>0&&<small className="ib-refs">{c.refs}: {item.references.map(r=><code key={r}>{r}</code>)}</small>}
    <div className="ib-actions">
      {simulationAvailable&&(item.kind!=="followup"||item.target?.route==="coordinator")&&<><label htmlFor={`${id}-mode`}>{c.mode}</label>
      <select id={`${id}-mode`} value={mode} disabled={busy} onChange={e=>onMode(e.target.value as InboundMode)}><option value="simulated">{c.simulated}</option><option value="live">{c.live}</option></select></>}
      <button type="button" disabled={busy||!!blocked} aria-describedby={blocked?`${id}-why`:undefined} onClick={onAccept}>{busy?c.working:item.kind==="followup"?c.followupAccept:c.accept}</button>
      <button type="button" className="alt" disabled={busy} onClick={onReject}>{c.reject}</button>
    </div>
    {blocked&&<small id={`${id}-why`} className="ib-why">{blocked}</small>}
  </li>;
}

/** The department's Inbox, at the top of the Tasks drawer: what outside tools submitted, waiting for the user to accept or reject. */
export function Inbox({departmentId,language,open,pending,coordinatorOn,coordinatorBusy,onAccepted}:{departmentId:string;language:Language;open:boolean;
  /** Pending items the engine reports for this department (a change reloads the list at once). */
  pending:number;coordinatorOn:boolean;coordinatorBusy:boolean;onAccepted:()=>void}){
  const c=copy[language];
  const [items,setItems]=useState<InboundItem[]|null>(null);
  const [autoIds,setAutoIds]=useState<string[]>([]);
  const [failed,setFailed]=useState(false);
  const [working,setWorking]=useState<string|null>(null);
  const [error,setError]=useState("");
  const [notice,setNotice]=useState("");
  const [modes,setModes]=useState<Record<string,InboundMode>>({});
  const alive=useRef(true);
  useEffect(()=>{alive.current=true;return()=>{alive.current=false}},[]);
  const load=useCallback(async()=>{try{const next=await inboundItems(departmentId);if(alive.current){setItems(next.items);setAutoIds(next.autoIds??[]);setFailed(false)}}catch{if(alive.current)setFailed(true)}},[departmentId]);
  useEffect(()=>{if(!open)return;void load();const timer=window.setInterval(()=>{if(backgroundPollAllowed())void load()},5000);return()=>window.clearInterval(timer)},[open,load]);
  useEffect(()=>{if(open)void load()},[pending,open,load]);
  async function decide(item:InboundItem,accept:boolean){
    setWorking(item.id);setError("");setNotice("");
    try{
      if(accept){const result=await acceptInboundItem(item.id,simulationAvailable?(modes[item.id]??"simulated"):"live",language);setNotice(result.item.outcome?.result==="deliveryUnconfirmed"?c.unconfirmed:item.kind==="followup"?c.followupDone(item.tokenName):c.accepted(item.title||item.tokenName));onAccepted()}
      else await rejectInboundItem(item.id);
    }catch(e){if(alive.current)setError(inboundErrorText(e,language))}
    finally{if(alive.current)setWorking(null);inboundChanged();void load()}
  }
  const waiting=(items??[]).filter(i=>i.status==="pending");
  const decided=(items??[]).filter(i=>i.status!=="pending");
  // Nothing was ever submitted here: the section stays out of the way.
  if(items!==null&&items.length===0&&!failed&&!notice&&!error)return null;
  const blocked=!coordinatorOn?c.coordinatorOff:coordinatorBusy?c.coordinatorBusy:"";
  return <section className="ib-inbox" aria-labelledby="ib-inbox-title">
    <h3 id="ib-inbox-title">{c.title}{waiting.length>0&&<span className="ib-count" aria-label={String(waiting.length)}>{waiting.length}</span>}</h3>
    <p className="tk-hint">{c.hint}</p>
    {failed&&<p className="tk-note tk-error" role="alert">{c.loadFailed}</p>}
    {error&&<p className="tk-note tk-error" role="alert">{error}</p>}
    {notice&&<p className="tk-note" role="status">{notice}</p>}
    {items!==null&&waiting.length===0&&!failed&&<p className="tk-empty">{c.empty}</p>}
    {waiting.length>0&&<ul className="ib-list">{waiting.map(item=><Card key={item.id} item={item} c={c} language={language} mode={modes[item.id]??"simulated"} onMode={m=>setModes(x=>({...x,[item.id]:m}))} busy={working===item.id} blocked={item.kind==="followup"&&item.target?.route==="step"?"":blocked} onAccept={()=>void decide(item,true)} onReject={()=>void decide(item,false)}/>)}</ul>}
    {decided.length>0&&<details className="ib-decided"><summary>{c.decided} ({decided.length})</summary>
      <ul>{decided.map(i=><li key={i.id}><span className="tk-chip">{c.status[i.status]??i.status}</span> {i.tokenName}{autoIds.includes(i.id)&&<span className="tk-chip ib-auto-chip" title={c.autoTitle}>⚡ {c.auto}</span>} · {i.title||i.text.slice(0,60)}{i.planId&&<small> · {c.planReady}</small>}<small> · {timeLabel(i.decidedAt??i.createdAt,language)}</small>{i.outcome?.result==="deliveryUnconfirmed"&&<p className="tk-note">{c.unconfirmed}</p>}</li>)}</ul>
    </details>}
  </section>;
}
