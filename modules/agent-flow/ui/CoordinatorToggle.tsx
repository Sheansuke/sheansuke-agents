import React,{useEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import type {FlowState} from "./Flow";
import {toggleState} from "./plan";

/** The "Coordinator" switch of the department: next to the flow modes in the chat tabs and in the scene sign. The mode
 * says HOW the flow runs; the coordinator says whether the request is PLANNED with the department's coordinator first. */
const copy={
  es:{label:"Coordinador",on:"activado",off:"apagado",hint:"Con el coordinador, tu mensaje sin @ abre una charla de planificación y nada empieza hasta que apruebes el plan. Cada conversación de planificación gasta suscripción.",
    noCoordinator:"Agrega un coordinador en la escena para poder usarlo",locked:"Hay un flujo sin terminar: el coordinador no se puede cambiar hasta que termine o lo detengas"},
  en:{label:"Coordinator",on:"on",off:"off",hint:"With the coordinator, your message without @ opens a planning conversation and nothing starts until you approve the plan. Each planning conversation uses your subscription.",
    noCoordinator:"Add a coordinator in the scene to use it",locked:"A flow is unfinished: the coordinator cannot be changed until it ends or you stop it"},
};

export function CoordinatorToggle({state,language,variant,disabled}:{state:FlowState;language:Language;variant:"chat"|"scene";disabled?:boolean}){
  const c=copy[language];
  const t=toggleState(state.coordinator,state.unfinished);
  const blocked=!t.allowed||state.busy||!!disabled;
  const title=t.reason==="locked"?c.locked:t.reason==="noCoordinator"?c.noCoordinator:c.hint;
  return <button type="button" role="switch" aria-checked={t.on} aria-disabled={blocked||undefined} title={title}
    className={`coordinator-toggle coordinator-toggle-${variant}`+(t.on?" is-on":"")} onClick={()=>{if(!blocked)void state.setPlanning(!t.on)}}>
    <span aria-hidden="true" className="coordinator-toggle-glyph">{t.on?"●":"○"}</span> {c.label} <small>{t.on?c.on:c.off}</small>
  </button>;
}

const autoCopy={
  es:{label:"Sin aprobación",on:"activado",off:"apagado",
    hint:"El coordinador empieza el trabajo en cuanto tiene un plan, sin esperar tu clic. El plan sigue escrito y visible en Tareas y puedes detener el flujo cuando quieras.",
    chip:"Se ejecuta sin aprobación",chipTitle:(cap:number)=>`Los planes de este departamento empiezan solos (máximo ${cap} por hora). Pulsa para apagarlo.`,
    warnTitle:"¿Ejecutar los planes sin tu aprobación?",
    warn:"El coordinador empezará a trabajar en cuanto tenga un plan, sin esperarte. Puedes leer el plan en Tareas y pulsar Detener en cualquier momento. Un plan sin revisar puede gastar muchos tokens de tu suscripción o API, y los agentes pueden crear o cambiar archivos en las carpetas de este departamento. Los borrados y los archivos fuera de las carpetas del departamento siguen pidiéndote confirmación siempre.",
    cap:(n:number)=>`Límite: ${n} flujos automáticos por hora y departamento; después los planes esperan tu clic.`,
    yes:"Sí, ejecutar sin aprobación",cancel:"Cancelar",needsPlanning:"Activa el coordinador primero"},
  en:{label:"No approval",on:"on",off:"off",
    hint:"The coordinator starts the work as soon as it has a plan, without waiting for your click. The plan is still written and visible in Tasks, and you can stop the flow any time.",
    chip:"Runs without approval",chipTitle:(cap:number)=>`Plans in this department start by themselves (at most ${cap} per hour). Press to turn it off.`,
    warnTitle:"Run plans without your approval?",
    warn:"The coordinator will start work as soon as it has a plan, without waiting for you. You can read the plan in Tasks and press Stop at any time. An unreviewed plan can use a lot of tokens on your subscription or API, and agents may create or change files in this department's folders. Deletes and files outside the department's folders still always ask you.",
    cap:(n:number)=>`Limit: ${n} automatic flows per hour per department; after that plans wait for your click.`,
    yes:"Yes, run without approval",cancel:"Cancel",needsPlanning:"Turn the coordinator on first"},
};
/** Autonomous mode 2: "the coordinator's plan starts without my approval". Per department, off by default, only offered while planning is on.
 * Turning it ON asks first (warning text); turning it OFF is one press. The chip shows it while it is on. */
export function AutoRunToggle({state,language,variant}:{state:FlowState;language:Language;variant:"chat"|"scene"}){
  const c=autoCopy[language];
  const co=state.coordinator;
  const planning=!!co&&co.enabled&&!!co.agentId;
  const on=planning&&!!co?.autoRun;
  const [asking,setAsking]=useState(false);
  const cancel=useRef<HTMLButtonElement>(null);
  useEffect(()=>{if(asking)cancel.current?.focus()},[asking]);
  useEffect(()=>{if(!planning)setAsking(false)},[planning]);
  if(!planning)return null;
  const cap=co?.autoCap??5;
  const blocked=state.busy;
  return <>
    <button type="button" role="switch" aria-checked={on} aria-disabled={blocked||undefined} title={on?c.chipTitle(cap):c.hint}
      className={`autorun-toggle autorun-toggle-${variant}`+(on?" is-on":"")} onClick={()=>{if(blocked)return;if(on)void state.setAutoRun(false);else setAsking(true)}}>
      <span aria-hidden="true">{on?"⚡":"○"}</span> {on?c.chip:c.label} {!on&&<small>{c.off}</small>}
    </button>
    {asking&&<span className="autorun-confirm" role="alertdialog" aria-labelledby={`autorun-q-${variant}`}>
      <strong id={`autorun-q-${variant}`}>{c.warnTitle}</strong>
      <span className="mcp-warning" role="note">⚠ {c.warn}</span>
      <small>{c.cap(cap)}</small>
      <span className="inline-actions"><button type="button" className="compact danger" disabled={blocked} onClick={()=>{setAsking(false);void state.setAutoRun(true)}}>{c.yes}</button><button ref={cancel} type="button" className="alt compact" onClick={()=>setAsking(false)}>{c.cancel}</button></span>
    </span>}
  </>;
}
