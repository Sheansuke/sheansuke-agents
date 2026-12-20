import React,{useEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import type {FlowState} from "./Flow";
import {toggleState} from "./plan";

/** The "Coordinator" switch of the department: next to the flow modes in the chat tabs and in the scene sign. The mode
 * says HOW the flow runs; the coordinator says whether the request is PLANNED with the department's coordinator first. */
const copy={
  es:{label:"Coordinador",on:"activado",off:"apagado",hint:"Con el coordinador, tu mensaje sin @ abre una conversación de planificación. Los planes esperan tu aprobación salvo que actives el inicio automático. Cada conversación de planificación gasta suscripción.",
    noCoordinator:"Agrega un coordinador en la escena para poder usarlo",locked:"Hay un flujo sin terminar: el coordinador no se puede cambiar hasta que termine o lo detengas"},
  en:{label:"Coordinator",on:"on",off:"off",hint:"With the coordinator, your message without @ opens a planning conversation. Plans wait for your approval unless auto-start is enabled. Each planning conversation uses your subscription.",
    noCoordinator:"Add a coordinator in the scene to use it",locked:"A flow is unfinished: the coordinator cannot be changed until it ends or you stop it"},
};

export function CoordinatorToggle({state,language,variant,disabled}:{state:FlowState;language:Language;variant:"chat"|"scene"|"settings";disabled?:boolean}){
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
  es:{label:"Iniciar planes automáticamente",on:"activado",off:"apagado",
    hint:"El coordinador empieza el trabajo en cuanto tiene un plan, sin esperar tu clic. El plan sigue escrito y visible en Tareas y puedes detener el flujo cuando quieras.",
    chip:"Se ejecuta sin aprobación",chipTitle:(cap:number)=>`Los planes de este departamento empiezan solos (máximo ${cap} por hora). Pulsa para apagarlo.`,
    warnTitle:"¿Ejecutar los planes sin tu aprobación?",
    warn:"El coordinador empezará a trabajar en cuanto tenga un plan, sin esperarte. Puedes leer el plan en Tareas y pulsar Detener en cualquier momento. Un plan sin revisar puede gastar muchos tokens de tu suscripción o API, y los agentes pueden crear o cambiar archivos en las carpetas de este departamento. Los borrados y los archivos fuera de las carpetas del departamento siguen pidiéndote confirmación siempre.",
    cap:(n:number)=>`Límite: ${n} flujos automáticos por hora y departamento; después los planes esperan tu clic.`,
    yes:"Sí, ejecutar sin aprobación",cancel:"Cancelar",needsPlanning:"Activa el coordinador primero"},
  en:{label:"Auto-start plans",on:"on",off:"off",
    hint:"The coordinator starts the work as soon as it has a plan, without waiting for your click. The plan is still written and visible in Tasks, and you can stop the flow any time.",
    chip:"Runs without approval",chipTitle:(cap:number)=>`Plans in this department start by themselves (at most ${cap} per hour). Press to turn it off.`,
    warnTitle:"Run plans without your approval?",
    warn:"The coordinator will start work as soon as it has a plan, without waiting for you. You can read the plan in Tasks and press Stop at any time. An unreviewed plan can use a lot of tokens on your subscription or API, and agents may create or change files in this department's folders. Deletes and files outside the department's folders still always ask you.",
    cap:(n:number)=>`Limit: ${n} automatic flows per hour per department; after that plans wait for your click.`,
    yes:"Yes, run without approval",cancel:"Cancel",needsPlanning:"Turn the coordinator on first"},
};
/** Autonomous mode 2: "the coordinator's plan starts without my approval". Per department, off by default, only offered while planning is on.
 * Turning it ON asks first (warning text); turning it OFF is one press. The chip shows it while it is on. */
export function AutoRunToggle({state,language,variant}:{state:FlowState;language:Language;variant:"chat"|"scene"|"settings"}){
  const c=autoCopy[language];
  const co=state.coordinator;
  const planning=!!co&&co.enabled&&!!co.agentId;
  const on=planning&&!!co?.autoRun;
  const [asking,setAsking]=useState(false);
  const cancel=useRef<HTMLButtonElement>(null);
  const dialog=useRef<HTMLDialogElement>(null);
  const trigger=useRef<HTMLButtonElement>(null);
  useEffect(()=>{if(asking&&dialog.current&&!dialog.current.open){dialog.current.showModal();cancel.current?.focus({preventScroll:true})}},[asking]);
  useEffect(()=>{if(!planning)setAsking(false)},[planning]);
  function dismiss(){dialog.current?.close();setAsking(false);trigger.current?.focus({preventScroll:true})}
  if(!planning)return null;
  const cap=co?.autoCap??5;
  const blocked=state.busy;
  return <>
    <button ref={trigger} type="button" role="switch" aria-checked={on} aria-disabled={blocked||undefined} title={on?c.chipTitle(cap):c.hint}
      className={`autorun-toggle autorun-toggle-${variant}`+(on?" is-on":"")} onClick={()=>{if(blocked)return;if(on)void state.setAutoRun(false);else setAsking(true)}}>
      <span aria-hidden="true">{on?"●":"○"}</span> {c.label} <small>{on?c.on:c.off}</small>
    </button>
    {asking&&<dialog ref={dialog} role="alertdialog" className={`autorun-confirm autorun-confirm-${variant}`} aria-labelledby={`autorun-q-${variant}`} aria-describedby={`autorun-description-${variant}`} onCancel={e=>{e.preventDefault();dismiss()}}>
      <strong id={`autorun-q-${variant}`}>{c.warnTitle}</strong>
      <p id={`autorun-description-${variant}`}>{c.warn}</p>
      <small>{c.cap(cap)}</small>
      <span className="inline-actions"><button type="button" className="compact danger" disabled={blocked} onClick={()=>{dismiss();void state.setAutoRun(true)}}>{c.yes}</button><button ref={cancel} type="button" className="alt compact" onClick={dismiss}>{c.cancel}</button></span>
    </dialog>}
  </>;
}

const configCopy={
  es:{label:"Proponer cambios de configuración",on:"activado",off:"apagado",
    hint:"Permite que el coordinador deje propuestas para cambiar la configuración del departamento. Nunca se aplica nada sin que marques los cambios y pulses Aplicar, y cada lote se puede deshacer. Nunca borra."},
  en:{label:"Propose configuration changes",on:"on",off:"off",
    hint:"Lets the coordinator leave proposals to change the department's configuration. Nothing is applied until you tick the changes and press Apply, and every batch can be undone. It never deletes."},
};
/** The second switch (design: docs/design/coordinator-config-writes.md): per department, off by default, only offered while planning is on.
 * One press turns it on or off; turning it on allows proposals only, every change still needs the user's confirmation. */
export function ConfigWritesToggle({state,language,variant}:{state:FlowState;language:Language;variant:"chat"|"scene"|"settings"}){
  const c=configCopy[language];
  const co=state.coordinator;
  const planning=!!co&&co.enabled&&!!co.agentId;
  if(!planning)return null;
  const on=!!co?.configBatches?.enabled;
  const blocked=state.busy;
  return <button type="button" role="switch" aria-checked={on} aria-disabled={blocked||undefined} title={c.hint}
    className={`autorun-toggle autorun-toggle-${variant} configwrites-toggle`+(on?" is-on":"")} onClick={()=>{if(!blocked)void state.setConfigWrites(!on)}}>
    <span aria-hidden="true">{on?"●":"○"}</span> {c.label} <small>{on?c.on:c.off}</small>
  </button>;
}
