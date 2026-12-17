import React,{useEffect,useId,useMemo,useRef,useState} from "react";
import type {DepartmentAgent,Language} from "../../../web/types";
import {DEFAULT_POLICY,countPolicyText,draftFor,overLimit,policyGet,policyPreview,policyRestore,policySave,samePolicy,type CoordinatorPolicy,type PolicyScope,type PolicyState} from "./coordinatorPolicy";

const copy={
  en:{title:"Coordinator policy",of:"Policy of",close:"Close",
    hint:"How the coordinator decides and writes plans. What the app itself enforces (plan and change formats, safety rules, quota rules, never changing itself) cannot be changed here. Changing it can lower the quality of its plans: if something goes wrong, use Restore default.",
    scope:"Applies to",scopeLocked:"Save or discard your changes to switch.",scopeDepartment:"This department",scopeGlobal:"Every department without its own policy",
    source:{department:"This department has its own policy.",global:"This department follows the global policy.",default:"No policy saved yet: the built-in behavior applies."},
    legacy:"Your previous instructions for the coordinator were moved to “Your own rules”. Nothing was lost.",
    askMode:"Questions",ask:{balanced:"Balanced: decide, ask only when it changes the plan",plan_first:"Plan first: assume and propose a draft"},
    maxQuestions:"Most questions at a time",trivial:"Trivial requests",triv:{default:"Default: one short step skips the full plan",strict:"Strict: only one short step of one agent",generous:"Generous: small requests one agent can finish"},
    team:"Team use",teams:{start_simple:"Start simple: one agent when it can do it well",whole_team:"Whole team: a task for every active agent"},
    parallel:"Suggest parallel stages when parts are independent (it can only suggest, never change the flow)",
    rules:"Your own rules",rulesHint:"Plain instructions in your words, for example tone or what to always include in a plan. They never override the app's rules.",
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
    hint:"Cómo decide y redacta planes el coordinador. Lo que la propia app exige (formatos de plan y de cambios, reglas de seguridad y de cuota, no modificarse a sí mismo) no se puede cambiar aquí. Cambiarla puede bajar la calidad de sus planes: si algo sale mal, usa Restaurar valores por defecto.",
    scope:"Se aplica a",scopeLocked:"Guarda o descarta los cambios para cambiar de ámbito.",scopeDepartment:"Este departamento",scopeGlobal:"Todos los departamentos sin política propia",
    source:{department:"Este departamento tiene su propia política.",global:"Este departamento sigue la política global.",default:"Aún no hay política guardada: se usa el comportamiento integrado."},
    legacy:"Tus instrucciones anteriores del coordinador se movieron a «Tus propias reglas». No se perdió nada.",
    askMode:"Preguntas",ask:{balanced:"Equilibrado: decide y pregunta solo si cambia el plan",plan_first:"Plan primero: asume y propone un borrador"},
    maxQuestions:"Máximo de preguntas a la vez",trivial:"Peticiones triviales",triv:{default:"Por defecto: un paso corto salta el plan completo",strict:"Estricto: solo un paso corto de un agente",generous:"Generoso: peticiones pequeñas que un agente termina"},
    team:"Uso del equipo",teams:{start_simple:"Empezar simple: un agente si puede hacerlo bien",whole_team:"Todo el equipo: una tarea para cada agente activo"},
    parallel:"Sugerir etapas en paralelo cuando las partes son independientes (solo sugiere, nunca cambia el flujo)",
    rules:"Tus propias reglas",rulesHint:"Instrucciones en tus palabras, por ejemplo el tono o qué incluir siempre en un plan. Nunca pasan por encima de las reglas de la app.",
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
export function CoordinatorPolicyEditor({agent,language,disabled=false,onClose,variant="settings"}:{agent:DepartmentAgent;language:Language;disabled?:boolean;onClose?:()=>void;variant?:"scene"|"settings"}){
  const c=copy[language];
  const department=agent.departmentId??"";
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
    try{const s=await policyGet(department);setState(s);setScope(nextScope);setDraft(draftFor(nextScope,s));setError("")}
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

  return <section className={`agent-instructions coordinator-policy is-${variant}`} aria-labelledby={`${id}-title`}
    onKeyDown={e=>{if(e.key==="Escape"&&onClose){e.preventDefault();e.stopPropagation();if(confirming)setConfirming(false);else requestClose()}}}>
    <div className={"agent-instructions-header"+(onClose?" panel-head":"")}>
      <strong id={`${id}-title`}>{c.of} {agent.name}</strong>
      {onClose&&<button type="button" className="agent-instructions-close" aria-label={c.close} onClick={requestClose}>×</button>}
    </div>
    <p className="agent-instructions-hint">{c.hint}</p>
    {!state&&!error&&<small role="status">{c.loading}</small>}
    {state&&<>
      <fieldset className="policy-scope"><legend>{c.scope}</legend>
        <label><input type="radio" name={`${id}-scope`} checked={scope==="department"} disabled={busy||dirty} onChange={()=>void load("department")}/> {c.scopeDepartment}</label>
        <label><input type="radio" name={`${id}-scope`} checked={scope==="global"} disabled={busy||dirty} onChange={()=>void load("global")}/> {c.scopeGlobal}</label>
      </fieldset>
      {dirty&&<small className="policy-source">{c.scopeLocked}</small>}
      <small className="policy-source">{c.source[state.source]}</small>
      {(stored?.legacy||(!stored&&state.effective.legacy&&scope==="department"))&&<small className="policy-legacy" role="note">ℹ {c.legacy}</small>}
      <div className="policy-grid">
        <label>{c.askMode}<select value={draft.askMode} disabled={disabled||busy} onChange={e=>set({askMode:e.target.value as CoordinatorPolicy["askMode"]})}>{(["balanced","plan_first"] as const).map(v=><option key={v} value={v}>{c.ask[v]}</option>)}</select></label>
        <label>{c.maxQuestions}<select value={draft.maxQuestions} disabled={disabled||busy||draft.askMode==="plan_first"} onChange={e=>set({maxQuestions:Number(e.target.value)})}>{[1,2,3].map(n=><option key={n} value={n}>{n}</option>)}</select></label>
        <label>{c.trivial}<select value={draft.trivial} disabled={disabled||busy} onChange={e=>set({trivial:e.target.value as CoordinatorPolicy["trivial"]})}>{(["default","strict","generous"] as const).map(v=><option key={v} value={v}>{c.triv[v]}</option>)}</select></label>
        <label>{c.team}<select value={draft.team} disabled={disabled||busy} onChange={e=>set({team:e.target.value as CoordinatorPolicy["team"]})}>{(["start_simple","whole_team"] as const).map(v=><option key={v} value={v}>{c.teams[v]}</option>)}</select></label>
      </div>
      <label className="policy-check"><input type="checkbox" checked={draft.parallelHints} disabled={disabled||busy} onChange={e=>set({parallelHints:e.target.checked})}/> {c.parallel}</label>
      <label htmlFor={`${id}-rules`}><strong>{c.rules}</strong></label>
      <small id={`${id}-rules-hint`} className="agent-instructions-hint">{c.rulesHint}</small>
      <textarea ref={area} id={`${id}-rules`} value={draft.customRules} rows={variant==="scene"?8:6} spellCheck disabled={disabled} readOnly={busy} aria-invalid={over||!!error} aria-describedby={`${id}-rules-hint ${id}-count`}
        onChange={e=>set({customRules:e.target.value})} onKeyDown={e=>{if(e.key==="Enter"&&(e.ctrlKey||e.metaKey)){e.preventDefault();void save()}}}/>
      <div className="agent-instructions-meta">
        <small id={`${id}-count`} className={"agent-instructions-count"+(over?" error":"")} aria-live="polite">{over?c.over(count-limit):c.count(count,limit)}</small>
        {dirty&&!over&&<small className="agent-instructions-dirty">● {c.unsaved}</small>}
      </div>
      {flags&&<div className="agent-instructions-confirm" role="alert"><span>{flagText}</span>
        <span className="inline-actions"><button type="button" className="compact danger" disabled={busy} onClick={()=>void save(true)}>{c.saveAnyway}</button><button type="button" className="alt compact" onClick={()=>{setFlags(null);area.current?.focus()}}>{c.keepEditing}</button></span></div>}
      {error&&<small className="error" role="alert">{error}</small>}
      {status&&!dirty&&<small className="agent-instructions-saved" role="status">✓ {status==="saved"?c.saved:c.restored}</small>}
      {confirming?<div className="agent-instructions-confirm" role="alert"><span>{c.confirmClose}</span>
        <span className="inline-actions"><button type="button" className="compact danger" onClick={()=>onClose?.()}>{c.discardClose}</button><button type="button" className="alt compact" onClick={()=>setConfirming(false)}>{c.keepEditing}</button></span></div>
      :<div className="agent-instructions-actions">
        <button type="button" className="compact" disabled={disabled||busy||over||!dirty} onClick={()=>void save()}>{busy?c.saving:c.save}</button>
        <button type="button" className="alt compact" disabled={busy||!dirty} onClick={()=>{setDraft(base);setFlags(null);setError("")}}>{c.discard}</button>
        <button type="button" className="alt compact" disabled={busy||disabled||!canRestoreDefault} onClick={()=>void restore("default")}>{c.restoreDefault}</button>
        <button type="button" className="alt compact" disabled={busy||disabled||!hasPrevious} onClick={()=>void restore("previous")}>{c.restorePrevious}</button>
        <button type="button" className="alt compact" disabled={previewing||busy} aria-expanded={!!preview} onClick={()=>void togglePreview()}>{previewing?c.previewing:preview?c.hidePreview:c.preview}</button>
      </div>}
      {preview&&<div className="policy-preview"><small>{c.previewNote(preview.chars,preview.approxTokens)}</small><pre tabIndex={0} aria-label={c.preview}>{preview.prompt}</pre></div>}
    </>}
  </section>;
}
