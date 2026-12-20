import styles from "./CoordinatorPolicy.module.css";
import React,{useEffect,useId,useMemo,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {DEFAULT_POLICY,countPolicyText,draftFor,overLimit,policyGet,policyPreview,policyRestore,policySave,samePolicy,type CoordinatorPolicy,type PolicyScope,type PolicyState} from "./coordinatorPolicy";

const copy={
  en:{title:"Coordinator policy",of:"Policy of",close:"Close",
    hint:"The app always enforces its safety rules, quotas and plan format. Restore defaults if plan quality drops.",
    scope:"Scope",scopeLocked:"Save or discard your changes to switch scope.",scopeDepartment:"This department",scopeGlobal:"Global default",
    labels:{
      globalHint:"Only departments without their own policy use this default.",
      planning:"Planning",
      max:"Questions per round",
      simple:"Simple requests",
      team:"Team selection",
      parallel:"Suggest parallel stages",
      parallelHint:"For independent tasks. The workflow stays unchanged.",
      rulesHint:"Set the tone or specify what every plan should include. App rules take priority.",
      balanced:"Ask if needed",
      plan_first:"Draft first",
      default:"Default",
      strict:"Strict",
      generous:"Flexible",
      start_simple:"Start small",
      whole_team:"Whole team"
    },
    source:{department:"This department has its own policy.",global:"This department follows the global policy.",default:"No policy saved yet: the built-in behavior applies."},
    legacy:"Your previous instructions for the coordinator were moved to “Your own rules”. Nothing was lost.",
    askMode:"Questions",ask:{balanced:"Ask only when the answer changes the plan.",plan_first:"Make assumptions and propose a draft."},
    triv:{default:"Skip the full plan for one short step.",strict:"Skip only for one short step by one agent.",generous:"Skip for small requests one agent can finish."},
    teams:{start_simple:"Use one agent when that is enough.",whole_team:"Assign a task to every active agent."},
    rules:"Your own rules",
    count:(n:number,max:number)=>`${n.toLocaleString("en")} / ${max.toLocaleString("en")} characters`,over:(n:number)=>`${n.toLocaleString("en")} characters over the limit. Shorten the text to save it.`,
    save:"Save policy",saving:"Saving…",saveAnyway:"Save anyway",discard:"Discard changes",restoreDefault:"Restore default",restorePrevious:"Restore previous",
    preview:"Preview the full prompt",hidePreview:"Hide preview",previewing:"Preparing…",previewNote:(chars:number,tokens:number)=>`${chars.toLocaleString("en")} characters, about ${tokens.toLocaleString("en")} tokens, with a placeholder for the team and the chat.`,
    unsaved:"Unsaved changes",saved:"Policy saved. It applies from the next message to the coordinator.",restored:"Policy restored.",
    flagged:(flags:string[])=>`The text has things to double check (${flags.join(", ")}): links, commands, credential file names or phrases that try to override the rules. Save it only if you wrote it on purpose.`,
    flagNames:{url:"link",command:"command",credentialFile:"credential file",injection:"override phrase",encodedBlob:"encoded block"} as Record<string,string>,
    confirmClose:"You have unsaved changes.",discardClose:"Discard and close",keepEditing:"Keep editing",loading:"Loading…",
    errors:{"policy.tooLong":"The text is too long.","policy.invalid":"Some value is not valid.","policy.secret":"The text looks like it contains a key or token. Remove it: policies are stored in plain text.","policy.noPrevious":"There is no previous version.","plan.departmentNotFound":"This department no longer exists."} as Record<string,string>,
    failed:"The policy could not be saved. Check that the app is still running and try again."},
  es:{title:"Política del coordinador",of:"Política de",close:"Cerrar",
    hint:"La app mantiene sus reglas de seguridad, cuotas y formato del plan. Si baja la calidad, restaura los valores por defecto.",
    scope:"Ámbito",scopeLocked:"Guarda o descarta los cambios para cambiar de ámbito.",scopeDepartment:"Este departamento",scopeGlobal:"Política global",
    labels:{
      globalHint:"Solo se aplica a departamentos sin política propia.",
      planning:"Planificación",
      max:"Preguntas por ronda",
      simple:"Peticiones simples",
      team:"Equipo",
      parallel:"Sugerir etapas en paralelo",
      parallelHint:"Para tareas independientes. El flujo se mantiene sin cambios.",
      rulesHint:"Indica el tono o qué debe incluir cada plan. Las reglas de la app tienen prioridad.",
      balanced:"Si hace falta",
      plan_first:"Borrador primero",
      default:"Por defecto",
      strict:"Estricto",
      generous:"Flexible",
      start_simple:"Equipo mínimo",
      whole_team:"Todo el equipo"
    },
    source:{department:"Este departamento tiene su propia política.",global:"Este departamento sigue la política global.",default:"Aún no hay política guardada: se usa el comportamiento integrado."},
    legacy:"Tus instrucciones anteriores del coordinador se movieron a «Tus propias reglas». No se perdió nada.",
    askMode:"Preguntas",ask:{balanced:"Pregunta solo si la respuesta cambia el plan.",plan_first:"Parte de supuestos y propone un borrador."},
    triv:{default:"Omite el plan completo si basta un paso corto.",strict:"Omite el plan solo para un paso corto de un agente.",generous:"Omite el plan para tareas pequeñas que resuelve un agente."},
    teams:{start_simple:"Usa un solo agente cuando sea suficiente.",whole_team:"Asigna una tarea a cada agente activo."},
    rules:"Tus propias reglas",
    count:(n:number,max:number)=>`${n.toLocaleString("es")} / ${max.toLocaleString("es")} caracteres`,over:(n:number)=>`Sobran ${n.toLocaleString("es")} caracteres. Acorta el texto para poder guardarlo.`,
    save:"Guardar política",saving:"Guardando…",saveAnyway:"Guardar de todos modos",discard:"Descartar cambios",restoreDefault:"Restaurar valores por defecto",restorePrevious:"Restaurar la anterior",
    preview:"Ver el prompt completo",hidePreview:"Ocultar vista previa",previewing:"Preparando…",previewNote:(chars:number,tokens:number)=>`${chars.toLocaleString("es")} caracteres, unos ${tokens.toLocaleString("es")} tokens, con marcadores para el equipo y el chat.`,
    unsaved:"Cambios sin guardar",saved:"Política guardada. Se aplica desde el próximo mensaje al coordinador.",restored:"Política restaurada.",
    flagged:(flags:string[])=>`El texto tiene cosas para revisar (${flags.join(", ")}): enlaces, comandos, nombres de archivos de credenciales o frases que intentan saltarse las reglas. Guárdalo solo si lo escribiste a propósito.`,
    flagNames:{url:"enlace",command:"comando",credentialFile:"archivo de credenciales",injection:"frase para saltarse reglas",encodedBlob:"bloque codificado"} as Record<string,string>,
    confirmClose:"Tienes cambios sin guardar.",discardClose:"Descartar y cerrar",keepEditing:"Seguir editando",loading:"Cargando…",
    errors:{"policy.tooLong":"El texto es demasiado largo.","policy.invalid":"Algún valor no es válido.","policy.secret":"El texto parece contener una clave o token. Quítalo: las políticas se guardan en texto plano.","policy.noPrevious":"No hay una versión anterior.","plan.departmentNotFound":"Este departamento ya no existe."} as Record<string,string>,
    failed:"No se pudo guardar la política. Comprueba que la app sigue abierta y vuelve a intentarlo."},
};

/**
 * Editor of the coordinator's policy (replaces the instructions box for a coordinator): a few choices plus the user's own rules,
 * with a preview of the assembled prompt. The engine validates and stores it; the free text goes through the same detector as
 * agent instructions.
 */
export function CoordinatorPolicyEditor({departmentId,subject,language,disabled=false,onClose,variant="settings"}:{departmentId:string;subject:string;language:Language;disabled?:boolean;onClose?:()=>void;variant?:"scene"|"settings"}){
  const c=copy[language];
  const department=departmentId;
  const id=useId();
  const [state,setState]=useState<PolicyState|null>(null);
  const [scope,setScope]=useState<PolicyScope>("department");
  const [draft,setDraft]=useState<CoordinatorPolicy>(DEFAULT_POLICY);
  const [busy,setBusy]=useState(false);
  const [status,setStatus]=useState<""|"saved"|"restored">("");
  const [error,setError]=useState("");
  const [flags,setFlags]=useState<string[]|null>(null);
  const [confirming,setConfirming]=useState(false);
  const [preview,setPreview]=useState<{prompt:string;chars:number;approxTokens:number}|null>(null);
  const [previewing,setPreviewing]=useState(false);
  const area=useRef<HTMLTextAreaElement>(null);

  async function load(nextScope:PolicyScope=scope){
    try{const s=await policyGet(department);setState(s);setScope(nextScope);setPreview(null);if(nextScope!==scope)setStatus("");setDraft(draftFor(nextScope,s));setError("")}
    catch(e){setError(message(e))}
  }
  const message=(e:unknown)=>{const m=(e instanceof Error?e.message:String(e)).trim();return c.errors[m]??c.failed};
  useEffect(()=>{void load("department")},[department]);

  const stored=state?(scope==="global"?state.global:state.department):null;
  const base=state?draftFor(scope,state):DEFAULT_POLICY;
  const dirty=!samePolicy(draft,base);
  const limit=state?.limits.customChars??2000;
  const count=countPolicyText(draft.customRules);
  const over=overLimit(draft,stored,limit);
  const hasPrevious=state?(scope==="global"?state.hasPrevious.global:state.hasPrevious.department):false;
  const canRestoreDefault=!!stored;
  const set=(patch:Partial<CoordinatorPolicy>)=>{setDraft(d=>({...d,...patch}));setStatus("");setError("");setFlags(null);setConfirming(false);setPreview(null)};

  async function save(confirmed=false){
    if(busy||disabled||over||!dirty)return;
    setBusy(true);setError("");setStatus("");
    try{
      const result=await policySave(scope==="global"?"global":department,{...draft,customRules:draft.customRules.replace(/\r\n?/g,"\n").trim()},confirmed);
      if(!result.saved){setFlags(result.flags??[]);return}
      setFlags(null);setStatus("saved");await load(scope);
    }catch(e){setError(message(e))}finally{setBusy(false)}
  }
  async function restore(what:"default"|"previous"){
    if(busy||disabled)return;
    setBusy(true);setError("");setStatus("");
    try{await policyRestore(scope==="global"?"global":department,what);setFlags(null);setStatus("restored");await load(scope)}
    catch(e){setError(message(e))}finally{setBusy(false)}
  }
  async function togglePreview(){
    if(preview){setPreview(null);return}
    setPreviewing(true);setError("");
    try{setPreview(await policyPreview(department,draft,language))}catch(e){setError(message(e))}finally{setPreviewing(false)}
  }
  function requestClose(){if(!onClose)return;if(dirty&&!confirming){setConfirming(true);return}onClose()}
  const flagText=useMemo(()=>flags?c.flagged(flags.map(f=>c.flagNames[f]??f)):"",[flags,language]);

  return <section className={`agent-instructions ${styles.editor} is-${variant}`} aria-labelledby={`${id}-title`}
    onKeyDown={e=>{if(e.key==="Escape"&&onClose){e.preventDefault();e.stopPropagation();if(confirming)setConfirming(false);else requestClose()}}}>
    <div className={"agent-instructions-header"+(onClose?" panel-head":"")}>
      <strong id={`${id}-title`}>{scope==="global"?c.scopeGlobal:c.of+" "+subject}</strong>
      {onClose&&<button type="button" autoFocus className="agent-instructions-close" aria-label={c.close} onClick={requestClose}>×</button>}
    </div>

    {!state&&!error&&<small role="status">{c.loading}</small>}
    {!state&&error&&<small className="error" role="alert">{error}</small>}
    {state&&<>
      <div className={styles.context}>
      <fieldset className={styles.scope}><legend>{c.scope}</legend>
        <label><input type="radio" name={`${id}-scope`} checked={scope==="department"} disabled={busy||dirty||previewing} onChange={()=>void load("department")}/> {c.scopeDepartment}</label>
        <label><input type="radio" name={`${id}-scope`} checked={scope==="global"} disabled={busy||dirty||previewing} onChange={()=>void load("global")}/> {c.scopeGlobal}</label>
      </fieldset>
      <small className={styles.source}>{scope==="global"?c.labels.globalHint:c.source[state.source]}</small>
      </div>
      {dirty&&<small className={styles.source}>{c.scopeLocked}</small>}
      <strong className={styles.heading}>{c.labels.planning}</strong>
      <div className={styles.grid}>
        <label>{c.askMode}<select aria-label={c.askMode} aria-describedby={`${id}-askMode`} value={draft.askMode} disabled={disabled||busy} onChange={e=>set({askMode:e.target.value as CoordinatorPolicy["askMode"]})}>{(["balanced","plan_first"] as const).map(v=><option key={v} value={v}>{c.labels[v]}</option>)}</select><small id={`${id}-askMode`}>{c.ask[draft.askMode]}</small></label>
        <label>{c.labels.max}<select value={draft.maxQuestions} disabled={disabled||busy||draft.askMode==="plan_first"} onChange={e=>set({maxQuestions:Number(e.target.value)})}>{[1,2,3].map(n=><option key={n} value={n}>{n}</option>)}</select></label>
        <label>{c.labels.simple}<select aria-label={c.labels.simple} aria-describedby={`${id}-trivial`} value={draft.trivial} disabled={disabled||busy} onChange={e=>set({trivial:e.target.value as CoordinatorPolicy["trivial"]})}>{(["default","strict","generous"] as const).map(v=><option key={v} value={v}>{c.labels[v]}</option>)}</select><small id={`${id}-trivial`}>{c.triv[draft.trivial]}</small></label>
        <label>{c.labels.team}<select aria-label={c.labels.team} aria-describedby={`${id}-team`} value={draft.team} disabled={disabled||busy} onChange={e=>set({team:e.target.value as CoordinatorPolicy["team"]})}>{(["start_simple","whole_team"] as const).map(v=><option key={v} value={v}>{c.labels[v]}</option>)}</select><small id={`${id}-team`}>{c.teams[draft.team]}</small></label>
      </div>
      <label className={variant==="settings"?`${styles.check} settings-row`:styles.check}><span>{c.labels.parallel}<small>{c.labels.parallelHint}</small></span><input className={variant==="settings"?"theme-switch":undefined} role="switch" type="checkbox" checked={draft.parallelHints} disabled={disabled||busy} onChange={e=>set({parallelHints:e.target.checked})}/></label>
      <label className={styles.heading} htmlFor={`${id}-rules`}><strong>{c.rules}</strong></label>
      {(stored?.legacy||(!stored&&state.effective.legacy&&scope==="department"))&&<small className={styles.legacy} role="note">{c.legacy}</small>}
      <small id={`${id}-rules-hint`} className="agent-instructions-hint">{c.labels.rulesHint}</small>
      <textarea ref={area} id={`${id}-rules`} value={draft.customRules} rows={variant==="scene"?8:6} spellCheck disabled={disabled} readOnly={busy} aria-invalid={over||!!error} aria-describedby={`${id}-rules-hint ${id}-count`}
        onChange={e=>set({customRules:e.target.value})} onKeyDown={e=>{if(e.key==="Enter"&&(e.ctrlKey||e.metaKey)){e.preventDefault();void save()}}}/>
      <div className="agent-instructions-meta">
        <small id={`${id}-count`} className={"agent-instructions-count"+(over?" error":"")} aria-live="polite">{over?c.over(count-limit):c.count(count,limit)}</small>
        {dirty&&!over&&<small className="agent-instructions-dirty">● {c.unsaved}</small>}
      </div>
      <small className="agent-instructions-hint">{c.hint}</small>
      {flags&&<div className="agent-instructions-confirm" role="alert"><span>{flagText}</span>
        <span className="inline-actions"><button type="button" className="compact danger" disabled={busy} onClick={()=>void save(true)}>{c.saveAnyway}</button><button type="button" className="alt compact" onClick={()=>{setFlags(null);area.current?.focus()}}>{c.keepEditing}</button></span></div>}
      {error&&<small className="error" role="alert">{error}</small>}
      {status&&!dirty&&<small className="agent-instructions-saved" role="status">✓ {status==="saved"?c.saved:c.restored}</small>}
      {confirming?<div className="agent-instructions-confirm" role="alert"><span>{c.confirmClose}</span>
        <span className="inline-actions"><button type="button" className="compact danger" onClick={()=>onClose?.()}>{c.discardClose}</button><button type="button" className="alt compact" onClick={()=>setConfirming(false)}>{c.keepEditing}</button></span></div>
      :<div className="agent-instructions-actions">
        <button type="button" className="compact" disabled={disabled||busy||over||!dirty} onClick={()=>void save()}>{busy?c.saving:c.save}</button>
        <button type="button" className="alt compact" disabled={busy||!dirty} onClick={()=>{setDraft(base);setFlags(null);setError("");setPreview(null)}}>{c.discard}</button>
        <button type="button" className="alt compact" disabled={busy||disabled||!canRestoreDefault} onClick={()=>void restore("default")}>{c.restoreDefault}</button>
        <button type="button" className="alt compact" disabled={busy||disabled||!hasPrevious} onClick={()=>void restore("previous")}>{c.restorePrevious}</button>
        <button type="button" className="alt compact" disabled={previewing||busy} aria-expanded={!!preview} onClick={()=>void togglePreview()}>{previewing?c.previewing:preview?c.hidePreview:c.preview}</button>
      </div>}
      {preview&&<div className={styles.preview}><small>{c.previewNote(preview.chars,preview.approxTokens)}</small><pre tabIndex={0} aria-label={c.preview}>{preview.prompt}</pre></div>}
    </>}
  </section>;
}
