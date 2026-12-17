import React,{useEffect,useRef,useState} from "react";
import {MAX_AGENT_INSTRUCTIONS,type DepartmentAgent,type Language} from "../../../web/types";
import {useFileDrop} from "../../../web/useFileDrop";
import {CoordinatorPolicyEditor} from "./CoordinatorPolicyEditor";
import {checkDroppedMarkdown,combineInstructions,countText,decodeMarkdown,normalizeText} from "./instructionsFile";

const copy={
  en:{title:"Instructions",of:"Instructions for",close:"Close",
    hint:"Define its personality, its job, its goal, what it is in charge of and how it works. They are sent to the agent on every run: in direct chat and in its step of the flow.",
    placeholder:"Role: You are the web team's code reviewer.\nGoal: Every change ships without bugs or tech debt.\nResponsibilities:\n- Review proposals and point out risks.\n- Suggest concrete tests.\nHow you work:\n- Start with a 2-line summary, then the details.\n- If something is unclear, ask before assuming.\nPersonality and tone: Direct, kind and brief.",
    count:(n:number)=>`${n.toLocaleString("en")} / ${MAX_AGENT_INSTRUCTIONS.toLocaleString("en")} characters`,
    over:(extra:number)=>`${extra.toLocaleString("en")} characters over the ${MAX_AGENT_INSTRUCTIONS.toLocaleString("en")} limit. Shorten the text to save it.`,
    save:"Save instructions",saving:"Saving…",discard:"Discard changes",shortcut:"Ctrl+Enter saves.",
    saved:"Instructions saved. They apply from the next message or step.",cleared:"Instructions removed. The agent uses its default behavior.",
    unsaved:"Unsaved changes",changedElsewhere:"These instructions were changed elsewhere (for example by an outside tool) while you were editing.",loadNew:"Load the new text",keepMine:"Keep my text",empty:"No instructions yet: the agent uses its default behavior.",
    confirmClose:"You have unsaved changes.",discardClose:"Discard and close",keepEditing:"Keep editing",
    errors:{"instructions.tooLong":`The instructions exceed ${MAX_AGENT_INSTRUCTIONS.toLocaleString("en")} characters.`,"instructions.invalid":"The text contains invisible control characters. Remove them (for example, paste it again as plain text).","instructions.agentNotFound":"This agent no longer exists. Reload the page."} as Record<string,string>,
    failed:"The instructions could not be saved. Check that the app is still running and try again.",
    dropHint:"Drop a .md file here to use it as the instructions",
    dropNotMarkdown:(name:string)=>`“${name}” is not a Markdown file. Drop a .md file.`,dropMany:"Drop a single .md file at a time.",
    dropTooBig:`That file is too large: the instructions can have up to ${MAX_AGENT_INSTRUCTIONS.toLocaleString("en")} characters.`,
    dropNotUtf8:"The file is not UTF-8 text, so it cannot be read.",dropInvalid:"The file contains invisible control characters. Remove them and try again.",dropEmpty:"The file is empty.",
    dropReadFailed:"The file could not be read.",
    importTooLong:(name:string,n:number)=>`“${name}” has ${n.toLocaleString("en")} characters, over the ${MAX_AGENT_INSTRUCTIONS.toLocaleString("en")} limit. Shorten it and drop it again.`,
    importAsk:(name:string)=>`Use “${name}” as the instructions? The current text in the box would be affected. Nothing is saved until you press Save.`,
    importReplace:"Replace the text",importAppend:"Add after the text",importCancel:"Cancel",
    importAppendTooLong:(n:number)=>`Adding it would make ${n.toLocaleString("en")} characters, over the limit: only replacing is possible.`,
    imported:(name:string)=>`“${name}” loaded into the box. Review it and press Save to apply it.`},
  es:{title:"Instrucciones",of:"Instrucciones de",close:"Cerrar",
    hint:"Define su personalidad, su trabajo, su meta, de qué se encarga y cómo lo hace. Se envían al agente en cada ejecución: en el chat directo y en su paso del flujo.",
    placeholder:"Rol: Eres la revisora de código del equipo web.\nMeta: Que cada cambio llegue sin errores ni deuda técnica.\nResponsabilidades:\n- Revisar propuestas y señalar riesgos.\n- Proponer pruebas concretas.\nCómo trabajas:\n- Empieza con un resumen de 2 líneas y luego los detalles.\n- Si algo no está claro, pregunta antes de suponer.\nPersonalidad y tono: Directa, amable y breve.",
    count:(n:number)=>`${n.toLocaleString("es")} / ${MAX_AGENT_INSTRUCTIONS.toLocaleString("es")} caracteres`,
    over:(extra:number)=>`Sobran ${extra.toLocaleString("es")} caracteres del límite de ${MAX_AGENT_INSTRUCTIONS.toLocaleString("es")}. Acorta el texto para poder guardarlo.`,
    save:"Guardar instrucciones",saving:"Guardando…",discard:"Descartar cambios",shortcut:"Ctrl+Enter guarda.",
    saved:"Instrucciones guardadas. Se aplican desde el próximo mensaje o paso.",cleared:"Instrucciones borradas. El agente usa su comportamiento por defecto.",
    unsaved:"Cambios sin guardar",changedElsewhere:"Estas instrucciones se cambiaron desde otro lugar (por ejemplo una herramienta externa) mientras editabas.",loadNew:"Cargar el texto nuevo",keepMine:"Mantener mi texto",empty:"Aún sin instrucciones: el agente usa su comportamiento por defecto.",
    confirmClose:"Tienes cambios sin guardar.",discardClose:"Descartar y cerrar",keepEditing:"Seguir editando",
    errors:{"instructions.tooLong":`Las instrucciones superan los ${MAX_AGENT_INSTRUCTIONS.toLocaleString("es")} caracteres.`,"instructions.invalid":"El texto tiene caracteres de control invisibles. Quítalos (por ejemplo, pégalo de nuevo como texto sin formato).","instructions.agentNotFound":"Este agente ya no existe. Recarga la página."} as Record<string,string>,
    failed:"No se pudieron guardar las instrucciones. Comprueba que la app sigue abierta y vuelve a intentarlo.",
    dropHint:"Suelta un archivo .md aquí para usarlo como instrucciones",
    dropNotMarkdown:(name:string)=>`«${name}» no es un archivo Markdown. Suelta un archivo .md.`,dropMany:"Suelta un solo archivo .md cada vez.",
    dropTooBig:`El archivo es demasiado grande: las instrucciones admiten hasta ${MAX_AGENT_INSTRUCTIONS.toLocaleString("es")} caracteres.`,
    dropNotUtf8:"El archivo no es texto UTF-8, así que no se puede leer.",dropInvalid:"El archivo tiene caracteres de control invisibles. Quítalos e inténtalo de nuevo.",dropEmpty:"El archivo está vacío.",
    dropReadFailed:"No se pudo leer el archivo.",
    importTooLong:(name:string,n:number)=>`«${name}» tiene ${n.toLocaleString("es")} caracteres, más del límite de ${MAX_AGENT_INSTRUCTIONS.toLocaleString("es")}. Acórtalo y suéltalo de nuevo.`,
    importAsk:(name:string)=>`¿Usar «${name}» como instrucciones? Afectaría al texto que hay ahora en el cuadro. No se guarda nada hasta que pulses Guardar.`,
    importReplace:"Reemplazar el texto",importAppend:"Añadir después del texto",importCancel:"Cancelar",
    importAppendTooLong:(n:number)=>`Al añadirlo habría ${n.toLocaleString("es")} caracteres, más del límite: solo se puede reemplazar.`,
    imported:(name:string)=>`«${name}» cargado en el cuadro. Revísalo y pulsa Guardar para aplicarlo.`},
};

/** Same cleaning as the engine: Windows line ends become \n and surrounding blank space is dropped. */
export function normalizeInstructions(text:string){return text.replace(/\r\n?/g,"\n").trim()}
/** Characters as the engine counts them (Unicode code points, so an emoji counts once). */
export function countInstructions(text:string){return Array.from(normalizeInstructions(text)).length}

/**
 * Editor for an agent's instructions with an explicit save. Used in the scene's agent panel (variant "scene", retro look)
 * and in Settings > Agents. onSave resolves when saved and rejects with the engine's message (an "instructions.*" code).
 */
export function AgentInstructionsEditor(props:{agent:DepartmentAgent;language:Language;disabled?:boolean;onSave:(id:string,instructions:string)=>Promise<void>;onClose?:()=>void;variant?:"scene"|"settings"}){
  // A department's coordinator has a policy instead of an instructions box (docs/design/coordinator-policy.md).
  if(props.agent.isCoordinator&&props.agent.departmentId)return <CoordinatorPolicyEditor departmentId={props.agent.departmentId} subject={props.agent.name} language={props.language} disabled={props.disabled} onClose={props.onClose} variant={props.variant}/>;
  return <PlainInstructionsEditor {...props}/>;
}
function PlainInstructionsEditor({agent,language,disabled=false,onSave,onClose,variant="settings"}:{agent:DepartmentAgent;language:Language;disabled?:boolean;
  onSave:(id:string,instructions:string)=>Promise<void>;onClose?:()=>void;variant?:"scene"|"settings"}){
  const c=copy[language];
  const [draft,setDraft]=useState(agent.instructions);
  const [saving,setSaving]=useState(false);
  const [status,setStatus]=useState<""|"saved"|"cleared">("");
  const [error,setError]=useState("");
  const [confirming,setConfirming]=useState(false);
  const [incoming,setIncoming]=useState<{name:string;text:string}|null>(null);
  const [loaded,setLoaded]=useState("");
  const area=useRef<HTMLTextAreaElement>(null);
  const saved=agent.instructions;
  const dirty=normalizeInstructions(draft)!==saved;
  // Keep showing what is stored when it changes elsewhere (other panel, duplicate) and nothing is being edited here.
  const last=useRef(saved);
  const [external,setExternal]=useState<string|null>(null);
  useEffect(()=>{if(last.current!==saved){if(normalizeInstructions(draft)===last.current){setDraft(saved);setExternal(null)}else if(normalizeInstructions(draft)!==saved)setExternal(saved);else setExternal(null);last.current=saved}},[saved]);
  useEffect(()=>{area.current?.focus()},[]);
  const count=countInstructions(draft);
  const over=count>MAX_AGENT_INSTRUCTIONS;
  const id=`instructions-${variant}-${agent.id}`;
  async function save(){
    if(saving||disabled||over||!dirty)return;
    setSaving(true);setError("");setStatus("");
    try{const clean=normalizeInstructions(draft);await onSave(agent.id,clean);setDraft(clean);setStatus(clean?"saved":"cleared");setConfirming(false)}
    catch(e){const message=e instanceof Error?e.message:String(e);setError(c.errors[message.trim()]??c.failed)}
    finally{setSaving(false);requestAnimationFrame(()=>area.current?.focus())}
  }
  /** A dropped .md file only fills the box (the explicit Save still applies it). With text already there, the user picks replace or append. */
  async function dropFiles(files:File[]){
    setError("");setStatus("");setLoaded("");
    if(saving||disabled)return;
    const check=checkDroppedMarkdown(files,MAX_AGENT_INSTRUCTIONS);
    if(check==="none")return;
    if(check==="many"){setError(c.dropMany);return}
    if(check==="notMarkdown"){setError(c.dropNotMarkdown(files[0].name));return}
    if(check==="tooBig"){setError(c.dropTooBig);return}
    let decoded:ReturnType<typeof decodeMarkdown>;
    try{decoded=decodeMarkdown(await files[0].arrayBuffer())}catch{setError(c.dropReadFailed);return}
    if(!decoded.ok){setError({notUtf8:c.dropNotUtf8,invalid:c.dropInvalid,empty:c.dropEmpty}[decoded.reason]);return}
    const name=files[0].name;
    const length=countText(decoded.text);
    if(length>MAX_AGENT_INSTRUCTIONS){setError(c.importTooLong(name,length));return}
    if(!normalizeText(draft)){applyImport(name,decoded.text,"replace");return}
    setConfirming(false);setIncoming({name,text:decoded.text});
  }
  function applyImport(name:string,text:string,mode:"replace"|"append"){
    setDraft(combineInstructions(draft,text,mode));setIncoming(null);setError("");setStatus("");setConfirming(false);setLoaded(name);
    requestAnimationFrame(()=>area.current?.focus());
  }
  const drop=useFileDrop({enabled:!disabled&&!saving,onFiles:files=>void dropFiles(files)});
  function requestClose(){if(!onClose)return;if(dirty&&!confirming){setConfirming(true);return}onClose()}
  return <section className={`agent-instructions is-${variant}${drop.over?" is-drop-target":""}`} aria-labelledby={`${id}-title`} {...drop.props}
    onKeyDown={e=>{if(e.key==="Escape"&&onClose){e.preventDefault();e.stopPropagation();if(incoming){setIncoming(null);area.current?.focus()}else if(confirming){setConfirming(false);area.current?.focus()}else requestClose()}}}>
    <div className={"agent-instructions-header"+(onClose?" panel-head":"")}>
      <strong id={`${id}-title`}>{c.of} {agent.name}</strong>
      {onClose&&<button type="button" className="agent-instructions-close" aria-label={c.close} onClick={requestClose}>×</button>}
    </div>
    {drop.over&&<p className="drop-banner" role="status">⇪ {c.dropHint}</p>}
    <p id={`${id}-hint`} className="agent-instructions-hint">{c.hint}</p>
    <label className="visually-hidden" htmlFor={id}>{c.of} {agent.name}</label>
    <textarea ref={area} id={id} value={draft} rows={variant==="scene"?12:10} spellCheck disabled={disabled} readOnly={saving} aria-busy={saving}
      placeholder={c.placeholder} aria-describedby={`${id}-hint ${id}-count${error?` ${id}-error`:""}`} aria-invalid={over||!!error}
      onChange={e=>{setDraft(e.target.value);setStatus("");setError("");setLoaded("");setConfirming(false)}}
      onKeyDown={e=>{if(e.key==="Enter"&&(e.ctrlKey||e.metaKey)){e.preventDefault();void save()}}}/>
    <div className="agent-instructions-meta">
      <small id={`${id}-count`} className={"agent-instructions-count"+(over?" error":"")} aria-live="polite">{over?c.over(count-MAX_AGENT_INSTRUCTIONS):c.count(count)}</small>
      {dirty&&!over&&<small className="agent-instructions-dirty">● {c.unsaved}</small>}
    </div>
    {external!==null&&dirty&&<div className="agent-instructions-confirm" role="alert">
      <span>{c.changedElsewhere}</span>
      <span className="inline-actions"><button type="button" className="compact danger" onClick={()=>{setDraft(external);setExternal(null);setError("");setStatus("")}}>{c.loadNew}</button><button type="button" className="alt compact" onClick={()=>setExternal(null)}>{c.keepMine}</button></span>
    </div>}
    {error&&<small id={`${id}-error`} className="error" role="alert">{error}</small>}
    {loaded&&!incoming&&<small className="agent-instructions-saved" role="status">✓ {c.imported(loaded)}</small>}
    {incoming&&(()=>{const joined=countText(combineInstructions(draft,incoming.text,"append"));const tooLong=joined>MAX_AGENT_INSTRUCTIONS;
      return <div className="agent-instructions-confirm" role="alert">
        <span>{c.importAsk(incoming.name)}{tooLong&&<> {c.importAppendTooLong(joined)}</>}</span>
        <span className="inline-actions">
          <button type="button" className="compact danger" autoFocus onClick={()=>applyImport(incoming.name,incoming.text,"replace")}>{c.importReplace}</button>
          <button type="button" className="alt compact" disabled={tooLong} onClick={()=>applyImport(incoming.name,incoming.text,"append")}>{c.importAppend}</button>
          <button type="button" className="alt compact" onClick={()=>{setIncoming(null);area.current?.focus()}}>{c.importCancel}</button>
        </span>
      </div>})()}
    {status&&!dirty&&<small className="agent-instructions-saved" role="status">✓ {status==="saved"?c.saved:c.cleared}</small>}
    {!status&&!dirty&&!saved&&<small className="agent-instructions-empty">{c.empty}</small>}
    {confirming?<div className="agent-instructions-confirm" role="alert">
      <span>{c.confirmClose}</span>
      <span className="inline-actions"><button type="button" className="compact danger" onClick={()=>onClose?.()}>{c.discardClose}</button><button type="button" className="alt compact" onClick={()=>{setConfirming(false);area.current?.focus()}}>{c.keepEditing}</button></span>
    </div>:<div className="agent-instructions-actions">
      <button type="button" className="compact" disabled={disabled||saving||over||!dirty} onClick={()=>void save()}>{saving?c.saving:c.save}</button>
      <button type="button" className="alt compact" disabled={saving||!dirty} onClick={()=>{setDraft(saved);setError("");area.current?.focus()}}>{c.discard}</button>
      <small className="agent-instructions-shortcut">{c.shortcut}</small>
    </div>}
  </section>;
}
