import styles from "./FlowToolbar.module.css";
import {useEffect,useId,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import type {FlowStages} from "./types";
import type {FlowState} from "./Flow";
import {allAtOnce,canRestoreCustom,chain,chainInSceneOrder,flowMode,sameStages} from "./turns";
import {CoordinatorToggle,AutoRunToggle,ConfigWritesToggle} from "./CoordinatorToggle";
import {NoActiveAgents} from "./Coordinator";

/** Quick presets for the department's flow, above the composer or the expanded office. They only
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

export function FlowModeTabs({state,language,disabled,sceneOrder,variant="chat"}:{state:FlowState;language:Language;disabled?:boolean;variant?:"chat"|"scene";
  /** Agent ids left to right in the scene: Chain from "All at once" follows it (the order inside one stage is not visible). */
  sceneOrder?:string[]}){
  const c=copy[language];
  const stages=state.stages;
  const mode=flowMode(stages);
  const toolbar=useRef<HTMLDivElement>(null);
  const automationButton=useRef<HTMLButtonElement>(null);
  const modeButton=useRef<HTMLButtonElement>(null);
  const modeRoot=useRef<HTMLDivElement>(null);
  const modeMenuId=useId();
  const [modeOpen,setModeOpen]=useState(false);
  const closeButton=useRef<HTMLButtonElement>(null);
  const automationId=useId();
  const [automationOpen,setAutomationOpen]=useState(false);
  useEffect(()=>{setAutomationOpen(false);setModeOpen(false)},[state.departmentId,state.coordinator?.enabled,state.coordinator?.agentId]);
  useEffect(()=>{
    if(!modeOpen)return;
    const outside=(e:PointerEvent)=>{if(e.target instanceof Node&&!modeRoot.current?.contains(e.target))setModeOpen(false)};
    const escape=(e:KeyboardEvent)=>{if(e.key!=="Escape"||e.defaultPrevented)return;e.preventDefault();setModeOpen(false);modeButton.current?.focus({preventScroll:true})};
    document.addEventListener("pointerdown",outside);document.addEventListener("keydown",escape);
    return()=>{document.removeEventListener("pointerdown",outside);document.removeEventListener("keydown",escape)};
  },[modeOpen]);
  useEffect(()=>{
    if(!automationOpen)return;
    closeButton.current?.focus({preventScroll:true});
    const outside=(e:PointerEvent)=>{if(e.target instanceof Node&&!toolbar.current?.contains(e.target)&&!(e.target instanceof Element&&e.target.closest("dialog")))setAutomationOpen(false)};
    const escape=(e:KeyboardEvent)=>{if(e.key!=="Escape"||e.defaultPrevented||document.activeElement?.closest("dialog"))return;e.preventDefault();setAutomationOpen(false);automationButton.current?.focus({preventScroll:true})};
    document.addEventListener("pointerdown",outside);document.addEventListener("keydown",escape);
    return()=>{document.removeEventListener("pointerdown",outside);document.removeEventListener("keydown",escape)};
  },[automationOpen]);
  const [saved,setSaved]=useState(()=>readCustom(state.departmentId));
  useEffect(()=>{const sync=()=>setSaved(readCustom(state.departmentId));sync();listeners.add(sync);return()=>{listeners.delete(sync)}},[state.departmentId]);
  const co=state.coordinator;
  if(variant==="scene"&&state.unfinished)return null;
  if(!mode&&!co?.agentId)return null;
  const blocked=state.unfinished||state.busy||!!disabled;
  const restorable=canRestoreCustom(saved,stages);
  const apply=(next:FlowStages)=>{if(blocked||sameStages(next,stages))return;rememberCustom(state.departmentId,stages);void state.saveStages(next)};
  const lockedTitle=state.unfinished?c.locked:undefined;
  const es=language==="es";
  const count=Number(!!co?.autoRun)+Number(!!co?.configBatches?.enabled);
  const chooseMode=(value:string)=>{
    if(value==="chain")apply(mode==="allAtOnce"&&sceneOrder?chainInSceneOrder(stages,sceneOrder):chain(stages));
    else if(value==="allAtOnce")apply(allAtOnce(stages));
    else if(!blocked&&saved&&restorable)void state.saveStages(saved);
    setModeOpen(false);modeButton.current?.focus({preventScroll:true});
  };
  return <div ref={toolbar} className={`flow-mode flow-mode-${variant} ${styles.toolbar} ${variant==="scene"?styles.sceneToolbar:""}`} role="group" aria-label={c.label}>
    {mode&&variant==="scene"?<div ref={modeRoot} className={styles.sceneMode}>
      <button ref={modeButton} type="button" className={styles.modeTrigger} disabled={blocked} aria-label={c.label} aria-expanded={modeOpen} aria-controls={modeMenuId} title={lockedTitle}
        onClick={()=>{setAutomationOpen(false);setModeOpen(!modeOpen)}}>{mode==="chain"?c.chain:mode==="allAtOnce"?c.allAtOnce:c.custom} <span aria-hidden="true">▾</span></button>
      <div id={modeMenuId} className={styles.sceneModeMenu} hidden={!modeOpen} role="group" aria-label={c.label}>
        <strong>{es?"Orden del flujo":"Flow order"}</strong>
        <small>{es?"Los agentes de una misma etapa trabajan a la vez.":"Agents in the same stage work at the same time."}</small>
        <span className={styles.modeSectionLabel}>{es?"Modo":"Mode"}</span>
        <div className={styles.modeChoices}>
        {([ ["chain",c.chain,c.chainHint],["allAtOnce",c.allAtOnce,c.allAtOnceHint],["custom",c.custom,mode==="custom"?c.customNow:restorable?c.customRestore:c.customNone] ] as const).map(([value,label,hint])=><button key={value} type="button" aria-pressed={mode===value} disabled={value==="custom"&&!restorable&&mode!=="custom"} title={hint} onClick={()=>chooseMode(value)}>{mode===value?"✓":"·"} {label}</button>)}
        </div>
      </div>
    </div>:mode&&<select aria-label={c.label} value={mode} disabled={blocked}
      title={lockedTitle??(mode==="custom"?c.customNow:mode==="chain"?c.chainHint:c.allAtOnceHint)}
      onChange={e=>chooseMode(e.target.value)}>
      <option value="chain">{c.chain}</option>
      <option value="allAtOnce">{c.allAtOnce}</option>
      <option value="custom" disabled={!restorable&&mode!=="custom"} title={restorable?c.customRestore:c.customNone}>{c.custom}</option>
    </select>}
    <CoordinatorToggle state={state} language={language} variant={variant} disabled={disabled}/>
    {co?.enabled&&co.agentId&&<>
      <button ref={automationButton} type="button" className={styles.chip} aria-haspopup="dialog" aria-expanded={automationOpen} aria-controls={automationId} data-active={count>0}
        onClick={()=>{setModeOpen(false);setAutomationOpen(!automationOpen)}}>
        <span aria-hidden="true">{count?"●":"○"}</span> {es?"Automatización":"Automation"} ({count}){co.autoRun&&(es?" · Inicio automático":" · Auto-start")}
      </button>
      <div id={automationId} hidden={!automationOpen} role="dialog" aria-modal="false" className={styles.automation} aria-label={es?"Automatización":"Automation"}>
        <header><strong>{es?"Automatización":"Automation"}</strong>
          <button ref={closeButton} type="button" className="alt compact" onClick={()=>{setAutomationOpen(false);automationButton.current?.focus({preventScroll:true})}}>{es?"Cerrar":"Close"} ×</button>
        </header>
        <div className={styles.automationOptions}>
          <div><AutoRunToggle state={state} language={language} variant={variant}/>
            <small>{es?"Los planes empiezan sin esperar aprobación.":"Plans start without waiting for approval."}</small></div>
          <div><ConfigWritesToggle state={state} language={language} variant={variant}/>
            <small>{es?"Los cambios propuestos siguen requiriendo tu aprobación.":"Proposed changes still require your approval."}</small></div>
        </div>
      </div>
    </>}
    {variant==="chat"&&<NoActiveAgents state={state} language={language} sceneOrder={sceneOrder??[]}/>}
  </div>;
}
