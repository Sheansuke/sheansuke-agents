import React,{useEffect,useState} from "react";
import type {Language} from "../../../web/types";
import type {FlowStages} from "./types";
import type {FlowState} from "./Flow";
import {allAtOnce,canRestoreCustom,chain,chainInSceneOrder,flowMode,sameStages} from "./turns";
import {CoordinatorToggle,AutoRunToggle,ConfigWritesToggle} from "./CoordinatorToggle";
import {NoActiveAgents} from "./Coordinator";

/** Quick presets for the department's flow, as tabs above the chat composer and as a sign in the scene. They only
 * fill the stages (Chain = one agent per stage, All at once = one stage); a mixed layout shows as "Custom". Picking
 * a preset over a custom layout remembers it per department, so the Custom tab can put it back. */
const copy={
  es:{label:"Modo del flujo",chain:"Cadena",chainHint:"Uno detrás de otro, en el orden actual",allAtOnce:"Todos a la vez",allAtOnceHint:"Todos los activos trabajan al mismo tiempo",
    custom:"Personalizado",customNow:"Etapas mezcladas: edítalas en Configurar › Orden del flujo",customRestore:"Volver a tus etapas personalizadas",customNone:"Mezcla etapas arrastrando en Configurar › Orden del flujo",
    locked:"Hay un flujo sin terminar: el modo no se puede cambiar hasta que termine o lo detengas"},
  en:{label:"Flow mode",chain:"Chain",chainHint:"One after another, in the current order",allAtOnce:"All at once",allAtOnceHint:"Every active agent works at the same time",
    custom:"Custom",customNow:"Mixed stages: edit them in Configure › Flow order",customRestore:"Go back to your custom stages",customNone:"Mix stages by dragging in Configure › Flow order",
    locked:"A flow is unfinished: the mode cannot change until it ends or you stop it"},
};

const KEY="department-flow-custom:";
function readCustom(departmentId:string|null):FlowStages|null{
  if(!departmentId)return null;
  try{const v=JSON.parse(localStorage.getItem(KEY+departmentId)??"null");return Array.isArray(v)&&v.every(s=>Array.isArray(s)&&s.every(x=>typeof x==="string"))?v:null}catch{return null}
}
const listeners=new Set<()=>void>();
/** Keeps the current layout when it is custom and a preset is about to replace it. */
export function rememberCustom(departmentId:string|null,stages:FlowStages){
  if(!departmentId||flowMode(stages)!=="custom")return;
  try{localStorage.setItem(KEY+departmentId,JSON.stringify(stages))}catch{/* private mode: nothing to restore later */}
  listeners.forEach(fn=>fn());
}

export function FlowModeTabs({state,language,variant,disabled,sceneOrder}:{state:FlowState;language:Language;variant:"chat"|"scene";disabled?:boolean;
  /** Agent ids left to right in the scene: Chain from "All at once" follows it (the order inside one stage is not visible). */
  sceneOrder?:string[]}){
  const c=copy[language];
  const stages=state.stages;
  const mode=flowMode(stages);
  const [saved,setSaved]=useState(()=>readCustom(state.departmentId));
  useEffect(()=>{const sync=()=>setSaved(readCustom(state.departmentId));sync();listeners.add(sync);return()=>{listeners.delete(sync)}},[state.departmentId]);
  // Fewer than two agents: no modes to choose, but the coordinator's switch stays reachable.
  if(!mode){
    if(!state.coordinator?.agentId||(variant==="scene"&&state.unfinished))return null;
    return <div className={`flow-mode flow-mode-${variant}`} role="group" aria-label={c.label}><CoordinatorToggle state={state} language={language} variant={variant} disabled={disabled}/><AutoRunToggle state={state} language={language} variant={variant}/><ConfigWritesToggle state={state} language={language} variant={variant}/>{variant==="chat"&&<NoActiveAgents state={state} language={language} sceneOrder={sceneOrder??[]}/>}</div>;
  }
  // In the scene the flow banner takes this corner while a flow is unfinished (it already shows the lock).
  if(variant==="scene"&&state.unfinished)return null;
  const blocked=state.unfinished||state.busy||!!disabled;
  const restorable=canRestoreCustom(saved,stages);
  const apply=(next:FlowStages)=>{if(blocked||sameStages(next,stages))return;rememberCustom(state.departmentId,stages);void state.saveStages(next)};
  const lockedTitle=state.unfinished?c.locked:undefined;
  const tab=(key:"chain"|"allAtOnce",glyph:string,text:string,hint:string,next:FlowStages)=>
    <button type="button" className={"flow-mode-tab"+(mode===key?" is-current":"")} aria-pressed={mode===key} disabled={blocked&&mode!==key}
      aria-disabled={blocked||undefined} title={lockedTitle??hint} onClick={()=>apply(next)}>
      <span aria-hidden="true" className="flow-mode-glyph">{glyph}</span> {text}
    </button>;
  const customTitle=lockedTitle??(mode==="custom"?c.customNow:restorable?c.customRestore:c.customNone);
  return <div className={`flow-mode flow-mode-${variant}`+(state.unfinished?" is-locked":"")} role="group" aria-label={c.label}>
    {variant==="chat"&&state.unfinished&&<small className="flow-mode-label" title={c.locked}><span aria-hidden="true">🔒</span></small>}
    {tab("chain","1→2",c.chain,c.chainHint,mode==="allAtOnce"&&sceneOrder?chainInSceneOrder(stages,sceneOrder):chain(stages))}
    {tab("allAtOnce","‖",c.allAtOnce,c.allAtOnceHint,allAtOnce(stages))}
    <button type="button" className={"flow-mode-tab"+(mode==="custom"?" is-current":"")} aria-pressed={mode==="custom"}
      disabled={mode!=="custom"&&(blocked||!restorable)} aria-disabled={(blocked||mode==="custom")||undefined} title={customTitle}
      onClick={()=>{if(!blocked&&mode!=="custom"&&saved&&restorable)void state.saveStages(saved)}}>
      <span aria-hidden="true" className="flow-mode-glyph">✎</span> {c.custom}
    </button>
    <span className="flow-mode-sep" aria-hidden="true"/>
    <CoordinatorToggle state={state} language={language} variant={variant} disabled={disabled}/><AutoRunToggle state={state} language={language} variant={variant}/><ConfigWritesToggle state={state} language={language} variant={variant}/>{variant==="chat"&&<NoActiveAgents state={state} language={language} sceneOrder={sceneOrder??[]}/>}
  </div>;
}
