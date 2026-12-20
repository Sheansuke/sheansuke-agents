import React,{useCallback,useEffect,useId,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import * as api from "./api";
import {addRule,approxTokens,canAdd,cleanRule,countChars,editRule,flattenPaste,MAX_RULE_CHARS,MAX_RULES,moveRule,removeRule,ruleProblem,toggleRule,toInput,type GuardrailsView,type RuleInput} from "./rules";

const copy={
  en:{agentTitle:(name:string)=>`Guardrails of ${name}`,departmentTitle:(name:string)=>`Department guardrails: ${name}`,close:"Close",
    hintAgent:"Short always/never rules for this agent. They are added at the end of every turn. They are guidance for the model: the app does not check or enforce them.",
    hintDepartment:"Short always/never rules for every agent of this department. They are added at the end of every turn and win over an agent's own rules if they conflict. They are guidance for the model: the app does not check or enforce them.",
    departmentRules:"Department rules (edited in the department's settings)",departmentRulesNone:"The department has no active rules.",
    loading:"Loading guardrails…",empty:"No rules yet. Add the first one below, for example “don't install packages by your own”.",reload:"Reload",
    listLabel:"Rules",rule:(text:string)=>`Rule: ${text}`,enable:(text:string)=>`Rule active: ${text}`,off:"off",
    edit:"Edit",editLabel:(text:string)=>`Edit rule: ${text}`,moveUp:"Move up",moveDown:"Move down",remove:"Delete",
    moveUpLabel:(text:string)=>`Move up: ${text}`,moveDownLabel:(text:string)=>`Move down: ${text}`,removeLabel:(text:string)=>`Delete rule: ${text}`,
    save:"Save",cancel:"Cancel",add:"Add",newLabel:"New rule",newPlaceholder:"always use typescript",limit:(max:number)=>`Limit reached: ${max} rules.`,
    count:(n:number)=>`${n} / ${MAX_RULE_CHARS}`,
    counter:(active:number,chars:string)=>`${active} active ${active===1?"rule":"rules"} · ${chars} characters added to every turn`,
    tokens:(n:string)=>`≈ ${n} tokens (approximate; the real count depends on the provider)`,
    saved:"Saved. It applies from the next message or step.",saving:"Saving…",
    errors:{"guardrail.empty":"Write the rule first.","guardrail.invalid":"A rule is one line of plain text, without line breaks or control characters.","guardrail.tooLong":`A rule can have at most ${MAX_RULE_CHARS} characters.`,
      "guardrail.tooMany":`At most ${MAX_RULES} rules per level.`,"guardrail.ownerNotFound":"This agent or department no longer exists. Reload the page.","guardrail.disk":"The rules could not be saved or read."} as Record<string,string>},
  es:{agentTitle:(name:string)=>`Guardrails de ${name}`,departmentTitle:(name:string)=>`Guardrails del departamento: ${name}`,close:"Cerrar",
    hintAgent:"Reglas cortas de «siempre» o «nunca» para este agente. Se añaden al final de cada turno. Son una guía para el modelo: la app no las comprueba ni las impone.",
    hintDepartment:"Reglas cortas de «siempre» o «nunca» para todos los agentes de este departamento. Se añaden al final de cada turno y, si chocan, ganan a las reglas propias del agente. Son una guía para el modelo: la app no las comprueba ni las impone.",
    departmentRules:"Reglas del departamento (se editan en los ajustes del departamento)",departmentRulesNone:"El departamento no tiene reglas activas.",
    loading:"Cargando guardrails…",empty:"Aún no hay reglas. Añade la primera abajo, por ejemplo «no instales paquetes por tu cuenta».",reload:"Recargar",
    listLabel:"Reglas",rule:(text:string)=>`Regla: ${text}`,enable:(text:string)=>`Regla activa: ${text}`,off:"desactivada",
    edit:"Editar",editLabel:(text:string)=>`Editar regla: ${text}`,moveUp:"Subir",moveDown:"Bajar",remove:"Borrar",
    moveUpLabel:(text:string)=>`Subir: ${text}`,moveDownLabel:(text:string)=>`Bajar: ${text}`,removeLabel:(text:string)=>`Borrar regla: ${text}`,
    save:"Guardar",cancel:"Cancelar",add:"Añadir",newLabel:"Nueva regla",newPlaceholder:"usa siempre typescript",limit:(max:number)=>`Límite alcanzado: ${max} reglas.`,
    count:(n:number)=>`${n} / ${MAX_RULE_CHARS}`,
    counter:(active:number,chars:string)=>`${active} ${active===1?"regla activa":"reglas activas"} · ${chars} caracteres añadidos a cada turno`,
    tokens:(n:string)=>`≈ ${n} tokens (aproximado; el número real depende del proveedor)`,
    saved:"Guardado. Se aplica desde el próximo mensaje o paso.",saving:"Guardando…",
    errors:{"guardrail.empty":"Escribe primero la regla.","guardrail.invalid":"Una regla es una línea de texto plano, sin saltos de línea ni caracteres de control.","guardrail.tooLong":`Una regla puede tener como máximo ${MAX_RULE_CHARS} caracteres.`,
      "guardrail.tooMany":`Como máximo ${MAX_RULES} reglas por nivel.`,"guardrail.ownerNotFound":"Este agente o departamento ya no existe. Recarga la página.","guardrail.disk":"No se pudieron guardar ni leer las reglas."} as Record<string,string>},
};

/** The Guardrails checklist of a department or an agent: short always/never rules (guidance only in v1), saved as a whole list on
 * every change so the counter always shows what the engine will send. For an agent, the department's rules appear below, read only. */
export function GuardrailsEditor({owner,name,language,disabled=false,variant="settings",onClose}:{owner:api.GuardrailOwner;name:string;language:Language;disabled?:boolean;variant?:"scene"|"settings";onClose?:()=>void}){
  const c=copy[language==="es"?"es":"en"];
  const id=useId();
  const [view,setView]=useState<GuardrailsView|null>(null);
  const [error,setError]=useState("");
  const [busy,setBusy]=useState(false);
  const [saved,setSaved]=useState(false);
  const [draft,setDraft]=useState("");
  const [editing,setEditing]=useState<number|null>(null);
  const [editDraft,setEditDraft]=useState("");
  const latest=useRef(0);
  const message=(e:unknown)=>{const code=(e instanceof Error?e.message:String(e)).trim();return c.errors[code]??c.errors["guardrail.disk"]};
  const load=useCallback(async()=>{
    const ticket=++latest.current;setError("");
    try{const next=await api.getGuardrails(owner);if(ticket===latest.current)setView(next)}
    catch(e){if(ticket===latest.current)setError(message(e))}
  },[owner.kind,owner.id,language]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(()=>{setView(null);setEditing(null);setDraft("");setSaved(false);void load()},[load]);
  /** Saves the new whole list; a stale answer (the owner changed meanwhile) is dropped. */
  async function apply(next:RuleInput[]){
    if(busy)return false;
    const ticket=++latest.current;setBusy(true);setError("");setSaved(false);
    try{const stored=await api.saveGuardrails(owner,next);if(ticket!==latest.current)return false;setView(stored);setSaved(true);return true}
    catch(e){if(ticket===latest.current)setError(message(e));return false}
    finally{if(ticket===latest.current)setBusy(false)}
  }
  const rules=view?toInput(view.rules):[];
  const locked=disabled||busy;
  const draftProblem=draft.trim()?ruleProblem(draft):null;
  const editProblem=editing!==null?ruleProblem(editDraft):null;
  async function add(e:React.FormEvent){
    e.preventDefault();
    if(locked||!view||!canAdd(rules))return;
    const problem=ruleProblem(draft);
    if(problem){setError(c.errors[`guardrail.${problem}`]);return}
    if(await apply(addRule(rules,draft)))setDraft("");
  }
  async function commitEdit(){
    if(editing===null||locked)return;
    const problem=ruleProblem(editDraft);
    if(problem){setError(c.errors[`guardrail.${problem}`]);return}
    if(cleanRule(editDraft)===rules[editing].text){setEditing(null);return}
    if(await apply(editRule(rules,editing,editDraft)))setEditing(null);
  }
  const count=view?.chars??0;
  const hint=owner.kind==="agent"?c.hintAgent:c.hintDepartment;
  const title=owner.kind==="agent"?c.agentTitle(name):c.departmentTitle(name);
  return <section className={`agent-instructions guardrails is-${variant}`} aria-labelledby={`${id}-title`}
    onKeyDown={e=>{if(e.key==="Escape"){e.stopPropagation();if(editing!==null){e.preventDefault();setEditing(null)}else if(onClose){e.preventDefault();onClose()}}}}>
    <div className={"agent-instructions-header"+(onClose?" panel-head":"")}>
      <strong id={`${id}-title`}>{title}</strong>
      {onClose&&<button type="button" className="agent-instructions-close" aria-label={c.close} onClick={onClose}>×</button>}
    </div>
    <details className="agent-instructions-hint"><summary title={hint}>{language==="es"?"Guía para el modelo, sin aplicación obligatoria":"Model guidance only · How rules work"}</summary>{hint}</details>
    {!view&&!error&&<small role="status">{c.loading}</small>}
    {!view&&error&&<div className="agent-instructions-confirm" role="alert"><span>{error}</span><button type="button" className="alt compact" onClick={()=>void load()}>{c.reload}</button></div>}
    {view&&<>
      {view.rules.length===0
        ?<small className="agent-instructions-empty">{c.empty}</small>
        :<ul className="guardrails-list" aria-label={c.listLabel}>{view.rules.map((rule,index)=><li key={rule.id} className={"guardrails-item"+(rule.enabled?"":" is-off")}>
          <input type="checkbox" checked={rule.enabled} disabled={locked} aria-label={c.enable(rule.text)} onChange={()=>void apply(toggleRule(rules,index))}/>
          {editing===index
            ?<span className="guardrails-edit">
              <input value={editDraft} aria-label={c.editLabel(rule.text)} aria-invalid={!!editProblem} autoFocus disabled={locked}
                onChange={e=>setEditDraft(flattenPaste(e.target.value))}
                onKeyDown={e=>{if(e.key==="Enter"){e.preventDefault();void commitEdit()}}}/>
              <small className={"guardrails-count"+(countChars(editDraft)>MAX_RULE_CHARS?" error":"")}>{c.count(countChars(editDraft))}</small>
              <button type="button" className="compact" disabled={locked||!!editProblem} onClick={()=>void commitEdit()}>{c.save}</button>
              <button type="button" className="alt compact" disabled={busy} onClick={()=>setEditing(null)}>{c.cancel}</button>
            </span>
            :<>
              <span className="guardrails-text">{rule.text}{!rule.enabled&&<small className="guardrails-off"> · {c.off}</small>}</span>
              <span className="guardrails-actions">
                <button type="button" className="alt compact" disabled={locked||index===0} aria-label={c.moveUpLabel(rule.text)} title={c.moveUp} onClick={()=>void apply(moveRule(rules,index,index-1))}>↑</button>
                <button type="button" className="alt compact" disabled={locked||index===rules.length-1} aria-label={c.moveDownLabel(rule.text)} title={c.moveDown} onClick={()=>void apply(moveRule(rules,index,index+1))}>↓</button>
                <button type="button" className="alt compact" disabled={locked} aria-label={c.editLabel(rule.text)} onClick={()=>{setEditing(index);setEditDraft(rule.text);setError("")}}>{c.edit}</button>
                <button type="button" className="alt compact danger" disabled={locked} aria-label={c.removeLabel(rule.text)} onClick={()=>{if(editing!==null)setEditing(null);void apply(removeRule(rules,index))}}>{c.remove}</button>
              </span>
            </>}
        </li>)}</ul>}
      {canAdd(rules)
        ?<form className="guardrails-add" onSubmit={e=>void add(e)}>
          <label className="visually-hidden" htmlFor={`${id}-new`}>{c.newLabel}</label>
          <input id={`${id}-new`} value={draft} placeholder={c.newPlaceholder} disabled={locked} aria-invalid={!!draftProblem} aria-describedby={`${id}-count`}
            onChange={e=>{setDraft(flattenPaste(e.target.value));setError("");setSaved(false)}}/>
          <button type="submit" className="compact" disabled={locked||!draft.trim()||!!draftProblem}>{c.add}</button>
          <small id={`${id}-count`} className={"guardrails-count"+(countChars(draft)>MAX_RULE_CHARS?" error":"")}>{c.count(countChars(draft))}</small>
        </form>
        :<small className="guardrails-limit">{c.limit(MAX_RULES)}</small>}
      {error&&<small className="error" role="alert">{error}</small>}
      {busy&&<small role="status">{c.saving}</small>}
      {saved&&!busy&&!error&&<small className="agent-instructions-saved" role="status">✓ {c.saved}</small>}
      <div className="guardrails-counter" aria-live="polite">
        <small>{c.counter(view.activeRules,count.toLocaleString(language))}</small>
        {count>0&&<small className="guardrails-approx">{c.tokens(approxTokens(count).toLocaleString(language))}</small>}
      </div>
      {owner.kind==="agent"&&<div className="guardrails-department">
        <strong>{c.departmentRules}</strong>
        {view.departmentRules.some(rule=>rule.enabled)
          ?<ul aria-label={c.departmentRules}>{view.departmentRules.filter(rule=>rule.enabled).map(rule=><li key={rule.id}>{rule.text}</li>)}</ul>
          :<small>{c.departmentRulesNone}</small>}
      </div>}
    </>}
  </section>;
}
