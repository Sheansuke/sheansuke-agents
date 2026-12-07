import React from "react";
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
