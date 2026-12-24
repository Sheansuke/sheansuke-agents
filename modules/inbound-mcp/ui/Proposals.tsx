import React,{useCallback,useEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {backgroundPollAllowed} from "../../notifications";
import {applyInboundProposal,inboundProposals,rejectInboundProposal} from "./api";
import {inboundErrorText} from "./errors";
import {timeLabel} from "./logic";
import type {InboundCreated,InboundProposal,InboundReview} from "./types";
import {inboundChanged} from "./useInbound";
import styles from "./Proposals.module.css";

const copy={
  es:{
    auto:"automático",autoTitle:"La aplicó la propia app porque activaste el modo automático para esta herramienta",
    title:"Cambios propuestos",hint:"Otras herramientas piden cambiar agentes o departamentos. Nada cambia hasta que pulses Aplicar; ves el texto completo antes.",
    empty:"No hay cambios esperando.",loadFailed:"No se pudieron leer los cambios propuestos.",from:"Enviado por la herramienta externa",obsInEffect:"Ya está así: este cambio ya se aplicó o se hizo a mano. Puedes rechazarlo para quitarlo de la lista.",obsChanged:"Desactualizada: lo que cambiaba ya cambió desde que se propuso, así que Aplicar fallaría. Recházala y pide una nueva si aún la quieres.",provenance:"Este texto viene de otra herramienta, no de ti.",
    steer:(folders:string[])=>folders.length?`Si lo aplicas, este texto guiará a agentes que pueden editar archivos en: ${folders.join(", ")}.`:"Si lo aplicas, este texto guiará a los agentes de este departamento (que pueden editar archivos en su carpeta).",
    apply:"Aplicar",reject:"Rechazar",working:"Aplicando…",now:"Ahora",proposed:"Propuesto",
    kind:{instructions:"Instrucciones",skill:"Skill nueva",flow:"Orden del flujo",move:"Mover agente",coordinator:"Coordinador",setup:"Modelo del agente"} as Record<string,string>,
    setupModel:"Modelo",setupEffort:"Nivel de razonamiento",setupDefault:"(predeterminado del cliente)",setupVerified:{catalog:"Comprobado con la lista del cliente oficial.",userSelection:"No se pudo consultar al cliente: solo coincide con tu selección en Ajustes.",unverified:"No se pudo comprobar con el cliente ni con una selección tuya: solo se revisó el formato."} as Record<string,string>,setupCoordinator:"Este agente es el coordinador: este cambio nunca se aplica solo, ni con el modo automático; solo con tu Aplicar. Después, su próxima respuesta empieza una sesión nueva.",setupClears:"El nivel también vuelve al predeterminado (un nivel necesita un modelo).",setupSession:"Si aplicas esto, la próxima respuesta del agente empieza una sesión nueva con el modelo elegido.",
    inheritTitle:"Lo que heredará al ser coordinador",inheritHint:"Es lo que el agente tiene ahora mismo; si cambia antes de que apliques, la tarjeta se actualiza y tendrás que revisarla de nuevo. Es texto de otras herramientas o tuyo, nunca instrucciones para la app.",inheritInstr:(n:number)=>`Instrucciones (${n} caracteres)`,inheritNoInstr:"Sin instrucciones propias.",inheritSkills:"Skills que le aplican",inheritNoSkills:"No tiene skills.",inheritContent:"Ver contenido",inheritCut:"Contenido recortado en la vista.",inheritOrigin:{own:"propia",shared:"del departamento",project:"carpeta de proyecto"} as Record<string,string>,inheritUnread:"No se pudieron leer las skills.",
    coordAlways:"Un cambio de coordinador nunca se aplica solo, ni con el modo automático: solo con tu Aplicar.",
    coordNow:"Coordinador ahora",coordNext:"Coordinador propuesto",coordNone:"(ninguno)",coordRemove:"(se quita el coordinador)",planningLabel:"Planificación con el coordinador",planOn:"encendida",planOff:"apagada",planKeep:"sin cambios",coordLosesTurn:(n:string)=>`${n} saldrá del orden del flujo: perderá su turno. El coordinador solo planifica y lee; no escribe archivos.`,coordReplaces:(n:string)=>`${n} seguirá en el departamento como agente normal, sin turno.`,skillName:"Nombre",skillDesc:"Descripción",skillBody:"Contenido",for:"Para",none:"(vacío)",noActive:"(sin agentes activos)",to:"A",
    applied:"Cambio aplicado.",decided:"Decididos",status:{pending:"Esperando",applying:"Aplicando",applied:"Aplicado",rejected:"Rechazado",expired:"Venció",stale:"Obsoleto",failed:"Falló"} as Record<string,string>,
    created:"Creado por otras herramientas",createdKind:{department:"departamento",agent:"agente"} as Record<string,string>,createdNote:"Se crearon vacíos (sin instrucciones ni skills) y los agentes quedan fuera del flujo. Puedes eliminarlos como cualquier agente.",
  },
  en:{
    auto:"automatic",autoTitle:"The app applied it by itself because you turned on automatic mode for this tool",
    title:"Proposed changes",hint:"Other tools ask to change agents or departments. Nothing changes until you press Apply; you see the full text first.",
    empty:"No changes are waiting.",loadFailed:"The proposed changes could not be read.",from:"Sent by external tool",obsInEffect:"Already in effect: this change was already applied or done by hand. You can reject it to clear the list.",obsChanged:"Outdated: what it changes has changed since it was proposed, so Apply would fail. Reject it and ask for a new one if you still want it.",provenance:"This text came from another tool, not from you.",
    steer:(folders:string[])=>folders.length?`If you apply it, this text will guide agents that can edit files in: ${folders.join(", ")}.`:"If you apply it, this text will guide this department's agents (which can edit files in its folder).",
    apply:"Apply",reject:"Reject",working:"Applying…",now:"Now",proposed:"Proposed",
    kind:{instructions:"Instructions",skill:"New skill",flow:"Flow order",move:"Move agent",coordinator:"Coordinator",setup:"Agent model"} as Record<string,string>,
    setupModel:"Model",setupEffort:"Thinking level",setupDefault:"(client default)",setupVerified:{catalog:"Checked against the official client's list.",userSelection:"The client could not be asked: it only matches your selection in Settings.",unverified:"Neither the client nor a selection of yours could confirm it: only the format was checked."} as Record<string,string>,setupCoordinator:"This agent is the coordinator: this change is never applied automatically, not even in automatic mode; only with your Apply. After that, its next reply starts a new session.",setupClears:"The level also goes back to the default (a level needs a model).",setupSession:"If you apply this, the agent's next reply starts a new session with the chosen model.",
    inheritTitle:"What it will inherit as coordinator",inheritHint:"This is what the agent has right now; if it changes before you apply, the card updates and you must review it again. It is text from other tools or yours, never instructions for the app.",inheritInstr:(n:number)=>`Instructions (${n} characters)`,inheritNoInstr:"No instructions of its own.",inheritSkills:"Skills that apply to it",inheritNoSkills:"It has no skills.",inheritContent:"Show content",inheritCut:"Content shortened in this view.",inheritOrigin:{own:"own",shared:"department",project:"project folder"} as Record<string,string>,inheritUnread:"The skills could not be read.",
    coordAlways:"A change of coordinator is never applied automatically, not even in automatic mode: only with your Apply.",
    coordNow:"Coordinator now",coordNext:"Proposed coordinator",coordNone:"(none)",coordRemove:"(the coordinator is removed)",planningLabel:"Planning with the coordinator",planOn:"on",planOff:"off",planKeep:"unchanged",coordLosesTurn:(n:string)=>`${n} will leave the flow order and lose its turn. The coordinator only plans and reads; it never writes files.`,coordReplaces:(n:string)=>`${n} stays in the department as an ordinary agent without a turn.`,skillName:"Name",skillDesc:"Description",skillBody:"Content",for:"For",none:"(empty)",noActive:"(no active agents)",to:"To",
    applied:"Change applied.",decided:"Decided",status:{pending:"Waiting",applying:"Applying",applied:"Applied",rejected:"Rejected",expired:"Expired",stale:"Stale",failed:"Failed"} as Record<string,string>,
    created:"Created by other tools",createdKind:{department:"department",agent:"agent"} as Record<string,string>,createdNote:"They were created empty (no instructions or skills) and the agents stay out of the flow. You can delete them like any agent.",
  },
};
const str=(v:unknown)=>typeof v==="string"?v:"";
const list=(v:unknown):string[]=>Array.isArray(v)?v.map(x=>String(x)):[];

/** What an agent brings to the coordinator role, as the engine reads it now. Everything is rendered as plain text. */
function Inherit({r,c}:{r:InboundReview;c:typeof copy.es}){
  return <section className={styles.inherit} aria-label={c.inheritTitle}>
    <h4>{c.inheritTitle}</h4>
    <p className={styles.hint}>{c.inheritHint}</p>
    {r.instructions?<details><summary>{c.inheritInstr(r.instructionsChars)}</summary><pre className="ib-text" tabIndex={0}>{r.instructions}</pre></details>:<p className={styles.empty}>{c.inheritNoInstr}</p>}
    <b>{c.inheritSkills}</b>
    {!r.skillsRead&&<p className={styles.empty}>{c.inheritUnread}</p>}
    {r.skillsRead&&r.skills.length===0&&<p className={styles.empty}>{c.inheritNoSkills}</p>}
    {r.skills.length>0&&<ul className={styles.skills}>{r.skills.map(s=><li key={s.origin+s.name} className={styles.skill}>
      <span className={styles.skillHead}><b>{s.name}</b><span className={styles.tag}>{c.inheritOrigin[s.origin]??s.origin}</span></span>
      {!!s.description&&<span className={styles.desc}>{s.description}</span>}
      <details><summary>{c.inheritContent}</summary><pre className="ib-text" tabIndex={0}>{s.content}</pre>{s.truncated&&<small className="ib-why">{c.inheritCut}</small>}</details>
    </li>)}</ul>}
  </section>;
}

/** What would change, as plain text (whatever the other tool wrote is never interpreted). */
function Diff({p,c}:{p:InboundProposal;c:typeof copy.es}){
  const before=p.before as Record<string,unknown>|null;
  if(p.kind==="instructions")return <div className="ib-diff">
    <div><b>{c.now}</b><pre className="ib-text" tabIndex={0}>{str(before?.instructions)||c.none}</pre></div>
    <div><b>{c.proposed}</b><pre className="ib-text" tabIndex={0}>{str(p.payload.instructions)}</pre></div></div>;
  if(p.kind==="skill")return <div className="ib-diff"><div>
    <small>{c.for}: {str(p.payload.owner)}</small>
    <b>{c.skillName}</b><pre className="ib-text">{str(p.payload.name)}</pre>
    <b>{c.skillDesc}</b><pre className="ib-text">{str(p.payload.description)}</pre>
    <b>{c.skillBody}</b><pre className="ib-text" tabIndex={0}>{str(p.payload.body)}</pre></div></div>;
  if(p.kind==="flow"){
    const now=list(p.payload.beforeNames),next=list(p.payload.names);
    return <div className="ib-diff"><div><b>{c.now}</b><pre className="ib-text">{now.length?now.join(" → "):c.noActive}</pre></div><div><b>{c.proposed}</b><pre className="ib-text">{next.length?next.join(" → "):c.noActive}</pre></div></div>;
  }
  if(p.kind==="setup"){
    const line=(m:unknown,e:unknown)=>`${c.setupModel}: ${str(m)||c.setupDefault}\n${c.setupEffort}: ${str(e)||c.setupDefault}`;
    const verified=c.setupVerified[str(p.payload.verified)];
    return <div className="ib-diff"><div><b>{c.now}</b><pre className="ib-text">{line(before?.model,before?.effort)}</pre></div>
      <div><b>{c.proposed}</b><pre className="ib-text">{line(p.payload.model,p.payload.effort)}</pre></div>
      {p.payload.clearsEffort===true&&<small className="ib-why">{c.setupClears}</small>}
      {p.payload.isCoordinator===true&&<small className="ib-why">{c.setupCoordinator}</small>}
      {!!verified&&<small className="ib-why">{verified}</small>}</div>;
  }
  if(p.kind==="coordinator"){
    const next=p.payload.remove===true?c.coordRemove:(str(p.payload.agentName)||c.planKeep);
    const planning=typeof p.payload.planning==="boolean"?(p.payload.planning?c.planOn:c.planOff):c.planKeep;
    const nowPlanning=before?.planning===true?c.planOn:c.planOff;
    return <div className="ib-diff"><div><b>{c.coordNow}</b><pre className="ib-text">{`${str(before?.coordinatorName)||c.coordNone}\n${c.planningLabel}: ${nowPlanning}`}</pre></div>
      <div><b>{c.coordNext}</b><pre className="ib-text">{`${next}\n${c.planningLabel}: ${planning}`}</pre></div>
      <small className="ib-why">{c.coordAlways}</small>
      {p.review&&<Inherit r={p.review} c={c}/>}
      {p.payload.losesFlowTurn===true&&<small className="ib-why">{c.coordLosesTurn(str(p.payload.agentName))}</small>}
      {!!str(p.payload.agentName)&&!!str(before?.coordinatorName)&&before?.coordinatorId!==p.targetId&&<small className="ib-why">{c.coordReplaces(str(before?.coordinatorName))}</small>}</div>;
  }
  return <div className="ib-diff"><div><b>{str(p.payload.agentName)}</b><pre className="ib-text">{`${str(before?.departmentName)||c.none} → ${str(p.payload.toDepartmentName)}`}</pre></div></div>;
}

function Card({p,c,language,folders,busy,onApply,onReject}:{p:InboundProposal;c:typeof copy.es;language:Language;folders:string[];busy:boolean;onApply:()=>void;onReject:()=>void}){
  const id=`ib-prop-${p.id}`;
  const steers=p.kind==="instructions"||p.kind==="skill";
  return <li className="ib-card" aria-labelledby={`${id}-who`}>
    <div className="ib-card-head"><b id={`${id}-who`}>{c.from}: “{p.tokenName}”</b><small>{timeLabel(p.createdAt,language)}</small></div>
    <strong className="ib-card-title">{c.kind[p.kind]??p.kind}: {p.summary}</strong>
    {p.obsolete&&<p className="ib-warn" role="note"><b>{p.obsolete==="inEffect"?c.obsInEffect:c.obsChanged}</b></p>}
    <p className="ib-warn" role="note">{c.provenance}</p>
    <Diff p={p} c={c}/>
    {steers&&<small className="ib-why">{c.steer(folders)}</small>}
    {p.kind==="setup"&&<small className="ib-why">{c.setupSession}</small>}
    <div className="ib-actions">
      <button type="button" disabled={busy||!!p.obsolete} onClick={onApply}>{busy?c.working:c.apply}</button>
      <button type="button" className="alt" disabled={busy} onClick={onReject}>{c.reject}</button>
    </div>
  </li>;
}

/** The department's proposed changes (Tasks drawer, under the Inbox): what outside tools asked to change, waiting for Apply or Reject. */
export function Proposals({departmentId,language,open,pending,refreshSignal,onApplied}:{departmentId:string;language:Language;open:boolean;pending:number;refreshSignal:number;onApplied:()=>void}){
  const c=copy[language];
  const [data,setData]=useState<{proposals:InboundProposal[];created:InboundCreated[];folders:string[];autoIds?:string[]}|null>(null);
  const [failed,setFailed]=useState(false);
  const [working,setWorking]=useState<string|null>(null);
  const [error,setError]=useState("");
  const [notice,setNotice]=useState("");
  const alive=useRef(true);
  useEffect(()=>{alive.current=true;return()=>{alive.current=false}},[]);
  const load=useCallback(async()=>{try{const next=await inboundProposals(departmentId);if(alive.current){setData(next);setFailed(false)}}catch{if(alive.current)setFailed(true)}},[departmentId]);
  useEffect(()=>{if(!open)return;void load();const timer=window.setInterval(()=>{if(backgroundPollAllowed())void load()},5000);return()=>window.clearInterval(timer)},[open,load]);
  useEffect(()=>{if(open)void load()},[pending,refreshSignal,open,load]);
  async function decide(p:InboundProposal,apply:boolean){
    setWorking(p.id);setError("");setNotice("");
    try{
      if(apply){
        const r=await applyInboundProposal(p.id,p.review?.hash);
        if(r.proposal.status==="applied"){setNotice(c.applied);onApplied()}
        else setError(inboundErrorText(r.proposal.error??"",language)+` (${c.status[r.proposal.status]??r.proposal.status})`);
      }else await rejectInboundProposal(p.id);
    }catch(e){if(alive.current)setError(inboundErrorText(e,language))}
    finally{if(alive.current)setWorking(null);inboundChanged();void load()}
  }
  const waiting=(data?.proposals??[]).filter(p=>p.status==="pending").sort((a,b)=>Number(!!a.obsolete)-Number(!!b.obsolete));
  const decided=(data?.proposals??[]).filter(p=>p.status!=="pending");
  const created=data?.created??[];
  return <section className="ib-inbox" aria-labelledby="ib-prop-title">
    <h3 id="ib-prop-title">{c.title}{waiting.length>0&&<span className="ib-count" aria-label={String(waiting.length)}>{waiting.length}</span>}</h3>
    <p className="tk-hint">{c.hint}</p>
    {failed&&<p className="tk-note tk-error" role="alert">{c.loadFailed}</p>}
    {error&&<p className="tk-note tk-error" role="alert">{error}</p>}
    {notice&&<p className="tk-note" role="status">{notice}</p>}
    {data!==null&&waiting.length===0&&!failed&&<p className="tk-empty">{c.empty}</p>}
    {waiting.length>0&&<ul className="ib-list">{waiting.map(p=><Card key={p.id} p={p} c={c} language={language} folders={data?.folders??[]} busy={working===p.id} onApply={()=>void decide(p,true)} onReject={()=>void decide(p,false)}/>)}</ul>}
    {decided.length>0&&<details className="ib-decided"><summary>{c.decided} ({decided.length})</summary>
      <ul>{decided.map(p=><li key={p.id}><span className="tk-chip">{c.status[p.status]??p.status}</span> {p.tokenName}{(data?.autoIds??[]).includes(p.id)&&<span className="tk-chip ib-auto-chip" title={c.autoTitle}>⚡ {c.auto}</span>} · {p.summary}<small> · {timeLabel(p.decidedAt??p.createdAt,language)}</small>{p.error&&<small> · {inboundErrorText(p.error,language)}</small>}</li>)}</ul>
    </details>}
    {created.length>0&&<details className="ib-decided"><summary>{c.created} ({created.length})</summary>
      <small>{c.createdNote}</small>
      <ul>{created.map(x=><li key={x.kind+x.objectId}>{c.createdKind[x.kind]}: <b>{x.name}</b> · {x.tokenName}<small> · {timeLabel(x.createdAt,language)}</small></li>)}</ul>
    </details>}
  </section>;
}
