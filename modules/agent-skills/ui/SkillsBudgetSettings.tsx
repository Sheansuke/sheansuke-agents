import React,{useCallback,useEffect,useId,useState} from "react";
import type {Language} from "../../../web/types";
import * as api from "./api";
import {parseBudgetInput,type SkillsBudgetSetting} from "./rules";

const copy={
  en:{title:"Skills text sent per turn",
    intro:"Every turn sends each agent its active skills: the list always, and the full content of as many skills as fit in this limit. Skills that do not fit go as name and description only, or are not sent; the agent's skills panel lists which.",
    limited:"Limit",limitLabel:"Characters per turn",unlimited:"No limit",
    unlimitedHint:"Every active skill is sent whole.",
    tokens:(chars:string,tokens:string)=>`${chars} characters ≈ ${tokens} tokens`,
    cost:"More skills text costs more tokens on every new chat. Codex and Gemini already send about 10,000–13,000 tokens of fixed prompt, and Gemini only starts caching it from the third turn. Raise the limit only if skills are being left out and you need them whole. When an agent has file tools, skills are read on demand and the limit only caps the list of names and descriptions.",
    codex:(limit:string)=>`Codex accepts about ${limit} characters of instructions plus skills on its command line, even with no limit. Beyond that, its skills are cut back automatically and a warning appears in the Output tab.`,
    range:(min:string,max:string,def:string)=>`${min} to ${max} characters (default ${def}).`,
    save:"Save",saving:"Saving…",reset:"Use default",saved:"Saved. It applies from the next message or step.",
    loading:"Loading…",reload:"Reload",invalid:(min:string,max:string)=>`Enter a whole number from ${min} to ${max}.`,
    errors:{"skill.budgetInvalid":"That limit is not accepted. Use a whole number within the range, or no limit.","skill.disk":"The setting could not be saved or read."} as Record<string,string>},
  es:{title:"Texto de skills enviado por turno",
    intro:"Cada turno envía a cada agente sus skills activas: la lista siempre, y el contenido completo de las que quepan en este límite. Las que no caben van solo con nombre y descripción, o no se envían; el panel de skills del agente indica cuáles.",
    limited:"Límite",limitLabel:"Caracteres por turno",unlimited:"Sin límite",
    unlimitedHint:"Todas las skills activas se envían completas.",
    tokens:(chars:string,tokens:string)=>`${chars} caracteres ≈ ${tokens} tokens`,
    cost:"Más texto de skills cuesta más tokens en cada chat nuevo. Codex y Gemini ya envían unos 10.000–13.000 tokens de prompt fijo, y Gemini solo empieza a cachearlo desde el tercer turno. Sube el límite solo si se quedan skills fuera y las necesitas completas. Cuando un agente tiene herramientas de archivos, las skills se leen a demanda y el límite solo acota la lista de nombres y descripciones.",
    codex:(limit:string)=>`Codex acepta unos ${limit} caracteres de instrucciones más skills en su línea de comandos, incluso sin límite. Por encima, sus skills se recortan solas y aparece un aviso en la pestaña Salida.`,
    range:(min:string,max:string,def:string)=>`De ${min} a ${max} caracteres (por defecto ${def}).`,
    save:"Guardar",saving:"Guardando…",reset:"Usar el valor por defecto",saved:"Guardado. Se aplica desde el próximo mensaje o paso.",
    loading:"Cargando…",reload:"Recargar",invalid:(min:string,max:string)=>`Escribe un número entero de ${min} a ${max}.`,
    errors:{"skill.budgetInvalid":"Ese límite no se acepta. Usa un número entero dentro del rango, o sin límite.","skill.disk":"No se pudo guardar ni leer el ajuste."} as Record<string,string>},
};

/** Settings › Agents: the one global limit of skills text sent with each turn (default 16,000 characters, or no limit). */
export function SkillsBudgetSettings({language,disabled}:{language:Language;disabled?:boolean}){
  const c=copy[language==="es"?"es":"en"];
  const id=useId();
  const n=(value:number)=>value.toLocaleString(language);
  const [setting,setSetting]=useState<SkillsBudgetSetting|null>(null);
  const [limited,setLimited]=useState(true);
  const [draft,setDraft]=useState("");
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState("");
  const [saved,setSaved]=useState(false);
  const show=useCallback((next:SkillsBudgetSetting)=>{setSetting(next);setLimited(next.budget!==null);setDraft(String(next.budget??next.default))},[]);
  const message=(e:unknown)=>{const code=e instanceof Error?e.message:"";return c.errors[code]??c.errors["skill.disk"]};
  const load=useCallback(async()=>{setError("");try{show(await api.getSkillsBudget())}catch(e){setError(message(e))}},[show,language]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(()=>{void load()},[load]);
  const parsed=setting&&limited?parseBudgetInput(draft,setting):null;
  const invalid=!!setting&&limited&&parsed===null;
  const dirty=!!setting&&(limited?parsed!==setting.budget:setting.budget!==null);
  async function save(next:number|null){
    setBusy(true);setError("");setSaved(false);
    try{show(await api.setSkillsBudget(next));setSaved(true)}catch(e){setError(message(e))}finally{setBusy(false)}
  }
  return <section className="settings-skills-budget" aria-labelledby={`${id}-title`}>
    <h3 id={`${id}-title`}>{c.title}</h3>
    <p className="agent-instructions-hint">{c.intro}</p>
    {!setting&&!error&&<p role="status">{c.loading}</p>}
    {error&&<p className="error" role="alert">{error} <button type="button" className="alt compact" onClick={()=>void load()}>{c.reload}</button></p>}
    {setting&&<form onSubmit={e=>{e.preventDefault();if(!invalid)void save(limited?parsed:null)}}>
      <fieldset className="skills-budget-mode" disabled={disabled||busy}>
        <legend className="visually-hidden">{c.title}</legend>
        <label><input type="radio" name={`${id}-mode`} checked={limited} onChange={()=>{setLimited(true);setSaved(false)}}/> {c.limited}</label>
        <label className="skills-budget-field">{c.limitLabel}
          <input type="text" inputMode="numeric" value={draft} disabled={!limited} aria-invalid={invalid} aria-describedby={`${id}-range`}
            onChange={e=>{setDraft(e.target.value);setSaved(false)}}/>
        </label>
        <label><input type="radio" name={`${id}-mode`} checked={!limited} onChange={()=>{setLimited(false);setSaved(false)}}/> {c.unlimited} <small>({c.unlimitedHint})</small></label>
      </fieldset>
      <small id={`${id}-range`} className={invalid?"error":undefined}>{invalid?c.invalid(n(setting.min),n(setting.max)):c.range(n(setting.min),n(setting.max),n(setting.default))}{parsed!==null&&limited&&<> {c.tokens(n(parsed),n(Math.round(parsed/4)))}.</>}</small>
      <p className="agent-instructions-hint skills-budget-warning" role="note">⚠ {c.cost}</p>
      <p className="agent-instructions-hint">{c.codex(n(setting.codexLimit))}</p>
      <span className="inline-actions">
        <button type="submit" className="compact" disabled={disabled||busy||invalid||!dirty}>{busy?c.saving:c.save}</button>
        <button type="button" className="alt compact" disabled={disabled||busy||(setting.budget===setting.default)} onClick={()=>void save(setting.default)}>{c.reset}</button>
      </span>
      {saved&&<small className="agent-instructions-saved" role="status">✓ {c.saved}</small>}
    </form>}
  </section>;
}
