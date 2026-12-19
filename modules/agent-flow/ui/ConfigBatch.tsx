import React,{useEffect,useState} from "react";
import type {Language} from "../../../web/types";
import {configAccept,configApply,configDismiss,configEdit,configLeave,configRestore,configResume,configUndo,configUndoPartial} from "./api";
import {originOf} from "./agentOrigin";
import {compositionOf,dependentsOf,toggleChange,type BatchComposition} from "./batchTicks";
import {applyCheck,confirmedToSend,diffCounts,foldDiff,isSkillKind,type SkillMeta} from "./skillChange";
import {fieldRows,isSeriousRisk,isSettingsKind,type SettingsMeta,type SettingsRisk} from "./settingsChange";
import {charsInfo,isInstructionsKind,type InstructionsMeta} from "./instructionsChange";
import type {ConfigAgentMeta,ConfigPending} from "./types";
import type {FlowState} from "./Flow";
import {flowErrorText} from "./Flow";

/** The batch of configuration changes the coordinator proposed (engine: modules/orchestration/config_batch.rs). One row per change with a
 * checkbox and the FULL text that would be written; one Apply for the ticked ones; one Undo per applied batch. Nothing runs by itself:
 * Apply, Undo and Dismiss are this card's buttons. */
const copy={
  es:{
    title:"Propuesta de configuración",intro:"El coordinador propone estos cambios. Marca los que quieras y pulsa Aplicar; no se borra nada.",
    keep:"Incluir este cambio",replaces:"Reemplaza:",writes:"Se escribirá:",noText:"No se puede mostrar este tipo de cambio.",
    needs:(n:number)=>n===1?"Desmarcarlo desmarca 1 cambio que depende de él.":`Desmarcarlo desmarca ${n} cambios que dependen de él.`,
    belongs:"Depende de otro cambio.",
    count:(n:number,t:number)=>`${n} de ${t} cambios marcados`,
    makeup:(m:BatchComposition)=>[m.agents>0&&(m.agents===1?"1 agente nuevo":`${m.agents} agentes nuevos`),m.flow>0&&"orden del flujo",m.skills>0&&(m.skills===1?"1 Skill":`${m.skills} Skills`),m.settings>0&&(m.settings===1?"ajustes de 1 agente":`ajustes de ${m.settings} agentes`),m.instructions>0&&(m.instructions===1?"instrucciones de 1 agente":`instrucciones de ${m.instructions} agentes`),m.other>0&&(m.other===1?"1 cambio más":`${m.other} cambios más`)].filter(Boolean).join(" + "),
    why:"Por qué:",apply:"Aplicar los marcados",working:"Aplicando…",dismiss:"Descartar",
    stale:"El equipo cambió desde que se escribió esta propuesta: no se puede aplicar. Descártala y pídela de nuevo.",
    locked:"Hay un flujo sin terminar: espera a que termine para aplicar.",
    provider:"Proveedor",model:"Modelo",effort:"Pensamiento",byDefault:"Por defecto",copies:(n:string,isNew:boolean)=>isNew?`Copia la configuración de ${n}, otro agente nuevo de esta propuesta.`:`Copia la configuración de ${n}.`,scratch:"Creado desde cero (no hay agente que copiar): elige su proveedor, modelo y nivel de pensamiento.",suggested:"Sugerido por el coordinador:",
    blocked:"No se puede aplicar mientras haya un problema.",
    problem:(p:string)=>({providerUnavailable:"Este proveedor no está disponible en tu equipo.",modelUnavailable:"Este modelo no está entre los que elegiste para el proveedor.",effortNeedsModel:"El nivel de pensamiento necesita un modelo.",effortInvalid:"Ese nivel de pensamiento no existe para este proveedor.",
      agentBusy:"El agente está trabajando ahora: espera a que termine para aplicar este cambio (o desmárcalo y aplica el resto).",secretInText:"El texto nuevo contiene algo que parece una clave o un token. No se puede aplicar: desmárcalo y pide el cambio sin ese dato.",invalidSkill:"El texto de esta Skill no es válido.",agentGone:"El agente ya no existe."} as Record<string,string>)[p]??p,
    interruptedTitle:"Cambio de equipo interrumpido",interruptedNote:"La app se cerró mientras aplicaba un cambio. Mientras no decidas, el departamento queda bloqueado: no arranca ningún flujo.",doneLabel:"Aplicado",todoLabel:"Falta",uncertainLabel:"Puede haberse aplicado (no se sabe)",resume:"Reanudar",resumeHint:"Aplica solo lo que falta.",undoPartial:"Deshacer lo aplicado",leave:"Dejar como está",uncertainBlocks:"Hay pasos dudosos: no se puede reanudar. Deshaz lo aplicado o déjalo como está.",skippedAfterUndo:(n:string[])=>`No se deshizo porque cambió después: ${n.join(", ")}.`,
    appliedTitle:"Lote de configuración aplicado",undo:"Deshacer",undoNote:"Deshacer revierte todo el lote (se rechaza si algo cambió después, para no pisar tus cambios). Aceptar lo da por bueno: la tarjeta se cierra y ya no se puede deshacer.",
    accept:"Aceptar",acceptOnly:"Aceptar lo da por bueno y cierra esta tarjeta.",
    skillNew:(skill:string,agent:string,isNew:boolean)=>`Skill nueva «${skill}» para ${agent}${isNew?" (agente nuevo de esta propuesta)":""}`,skillEdit:(skill:string,agent:string)=>`Cambia la Skill «${skill}» de ${agent}`,
    lines:(a:number,r:number)=>`+${a} / −${r} líneas`,rewrite:"Reescritura: cambia más de la mitad del texto.",unchanged:(n:number)=>n===1?"… 1 línea sin cambios":`… ${n} líneas sin cambios`,
    fullText:"Ver el texto completo",outdated:"La Skill cambió desde esta propuesta: no se puede mostrar la diferencia.",
    flag:(f:string)=>({url:"enlaces",command:"comandos",credentialFile:"archivos de credenciales o contraseñas",injection:"frases tipo «ignora las instrucciones»",encodedBlob:"texto codificado largo"} as Record<string,string>)[f]??f,
    flagged:(list:string)=>`Atención: el texto nuevo añade ${list}. Puede venir de un archivo con instrucciones ocultas.`,confirmFlags:"Leí las líneas señaladas y quiero aplicarlas",needsConfirm:"Confirma las líneas señaladas de los cambios marcados, o desmárcalos.",
    budget:(b:{limit:number;reducedBefore:number;reducedAfter:number})=>b.reducedAfter>b.reducedBefore?`Límite de Skills (${b.limit.toLocaleString("es")} caracteres): con este cambio ${b.reducedAfter-b.reducedBefore} Skill(s) más pasarían a enviarse solo con nombre y descripción cuando las Skills van en las instrucciones.`:`Cabe en el límite de Skills (${b.limit.toLocaleString("es")} caracteres).`,
    settingsOf:(agent:string)=>`Cambia los ajustes de ${agent} (agente existente)`,from:"Ahora",to:"Después",unchangedField:"sin cambio",inFlowNote:"Está en el flujo: los próximos flujos usarán estos ajustes.",
    gone:"Este agente ya no existe en el departamento.",
    instructionsOf:(agent:string)=>`Cambia las instrucciones de ${agent} (agente existente)`,instructionsOutdated:"Las instrucciones cambiaron desde esta propuesta: no se puede mostrar la diferencia.",
    chars:(n:number,l:number)=>`${n.toLocaleString("es")} / ${l.toLocaleString("es")} caracteres`,instructionsInFlow:"Está en el flujo: los próximos flujos usarán estas instrucciones.",
    instructionsNote:"Su próxima respuesta en el chat empieza una sesión nueva con estas instrucciones. Las instrucciones del coordinador solo las cambias tú, en Ajustes.",
    risk:(r:SettingsRisk)=>({newSession:"Su próxima respuesta en el chat empieza una sesión nueva (con el historial reciente como texto); no se pierde el chat.",
      providerSwitch:"Cambia de proveedor: cambian las herramientas, cómo maneja archivos, las aprobaciones y el coste. El historial no pasa a una sesión del otro proveedor.",
      effortUp:"Sube el nivel de pensamiento: más coste y respuestas más lentas.",quotaLow:"Al proveedor elegido le queda poca cuota (última lectura de la app, puede estar desactualizada).",
      quotaExhausted:"El proveedor elegido no tiene cuota según la última lectura: sus turnos pueden fallar hasta que se reinicie."} as Record<string,string>)[r]??r,
    undoBlocked:"No se puede deshacer: algo de este lote cambió después (por ejemplo editaste la Skill, las instrucciones o los ajustes a mano).",restore:"Restaurar versión anterior…",restoreNote:"Crea una propuesta nueva que devuelve el texto anterior frente al actual; la revisas y la aplicas como cualquier otra.",
  },
  en:{
    title:"Configuration proposal",intro:"The coordinator proposes these changes. Tick the ones you want and press Apply; nothing is deleted.",
    keep:"Include this change",replaces:"Replaces:",writes:"Will write:",noText:"This kind of change cannot be shown.",
    needs:(n:number)=>n===1?"Unticking it unticks 1 change that depends on it.":`Unticking it unticks ${n} changes that depend on it.`,
    belongs:"Depends on another change.",
    count:(n:number,t:number)=>`${n} of ${t} changes ticked`,
    makeup:(m:BatchComposition)=>[m.agents>0&&(m.agents===1?"1 new agent":`${m.agents} new agents`),m.flow>0&&"flow order",m.skills>0&&(m.skills===1?"1 Skill":`${m.skills} Skills`),m.settings>0&&(m.settings===1?"settings of 1 agent":`settings of ${m.settings} agents`),m.instructions>0&&(m.instructions===1?"instructions of 1 agent":`instructions of ${m.instructions} agents`),m.other>0&&(m.other===1?"1 more change":`${m.other} more changes`)].filter(Boolean).join(" + "),
    why:"Why:",apply:"Apply ticked changes",working:"Applying…",dismiss:"Dismiss",
    stale:"The team changed since this proposal was written: it cannot be applied. Dismiss it and ask again.",
    locked:"A flow is unfinished: wait for it to end before applying.",
    provider:"Provider",model:"Model",effort:"Thinking level",byDefault:"Default",copies:(n:string,isNew:boolean)=>isNew?`Copies the configuration of ${n}, another new agent of this proposal.`:`Copies the configuration of ${n}.`,scratch:"Created from scratch (there is no agent to copy): choose its provider, model and thinking level.",suggested:"Suggested by the coordinator:",
    blocked:"It cannot be applied while there is a problem.",
    problem:(p:string)=>({providerUnavailable:"This provider is not available on your PC.",modelUnavailable:"This model is not among the ones you selected for the provider.",effortNeedsModel:"The thinking level needs a model.",effortInvalid:"That thinking level does not exist for this provider.",
      agentBusy:"The agent is working right now: wait until it finishes to apply this change (or untick it and apply the rest).",secretInText:"The new text contains something that looks like a key or token. It cannot be applied: untick it and ask for the change without it.",invalidSkill:"This Skill's text is not valid.",agentGone:"The agent no longer exists."} as Record<string,string>)[p]??p,
    interruptedTitle:"Team change interrupted",interruptedNote:"The app closed while applying a change. Until you decide the department is locked: no flow starts.",doneLabel:"Applied",todoLabel:"Still to do",uncertainLabel:"May have been applied (unknown)",resume:"Resume",resumeHint:"Applies only what is left.",undoPartial:"Undo what was applied",leave:"Leave as it is",uncertainBlocks:"Some steps are uncertain: it cannot be resumed. Undo what was applied or leave it as it is.",skippedAfterUndo:(n:string[])=>`Not undone because it changed afterwards: ${n.join(", ")}.`,
    appliedTitle:"Configuration batch applied",undo:"Undo",undoNote:"Undo reverts the whole batch (refused if anything changed afterwards, so your changes are not overwritten). Accept keeps it: the card closes and it can no longer be undone.",
    accept:"Accept",acceptOnly:"Accept keeps it and closes this card.",
    skillNew:(skill:string,agent:string,isNew:boolean)=>`New Skill "${skill}" for ${agent}${isNew?" (a new agent of this proposal)":""}`,skillEdit:(skill:string,agent:string)=>`Changes the Skill "${skill}" of ${agent}`,
    lines:(a:number,r:number)=>`+${a} / −${r} lines`,rewrite:"Rewrite: more than half of the text changes.",unchanged:(n:number)=>n===1?"… 1 unchanged line":`… ${n} unchanged lines`,
    fullText:"Show the full text",outdated:"The Skill changed since this proposal: the difference cannot be shown.",
    flag:(f:string)=>({url:"links",command:"commands",credentialFile:"credential files or passwords",injection:"\"ignore the instructions\"-style phrases",encodedBlob:"long encoded text"} as Record<string,string>)[f]??f,
    flagged:(list:string)=>`Careful: the new text adds ${list}. It may come from a file with hidden instructions.`,confirmFlags:"I read the flagged lines and want to apply them",needsConfirm:"Confirm the flagged lines of the ticked changes, or untick them.",
    budget:(b:{limit:number;reducedBefore:number;reducedAfter:number})=>b.reducedAfter>b.reducedBefore?`Skills budget (${b.limit.toLocaleString("en")} characters): with this change ${b.reducedAfter-b.reducedBefore} more Skill(s) would be sent with name and description only when Skills go in the instructions.`:`Fits in the Skills budget (${b.limit.toLocaleString("en")} characters).`,
    settingsOf:(agent:string)=>`Changes the settings of ${agent} (an existing agent)`,from:"Now",to:"After",unchangedField:"unchanged",inFlowNote:"It is in the flow: the next flows use these settings.",
    gone:"This agent no longer exists in the department.",
    instructionsOf:(agent:string)=>`Changes the instructions of ${agent} (an existing agent)`,instructionsOutdated:"The instructions changed since this proposal: the difference cannot be shown.",
    chars:(n:number,l:number)=>`${n.toLocaleString("en")} / ${l.toLocaleString("en")} characters`,instructionsInFlow:"It is in the flow: the next flows use these instructions.",
    instructionsNote:"Its next chat reply starts a new session with these instructions. Only you change the coordinator's own instructions, in Settings.",
    risk:(r:SettingsRisk)=>({newSession:"Its next chat reply starts a new session (with the recent history as text); the chat is not lost.",
      providerSwitch:"Switches provider: tools, file handling, approvals and cost change. The history does not move into a session of the other provider.",
      effortUp:"Raises the thinking level: more cost and slower replies.",quotaLow:"The chosen provider has little quota left (the app's last reading, may be out of date).",
      quotaExhausted:"The chosen provider has no quota left in the last reading: its turns may fail until the reset."} as Record<string,string>)[r]??r,
    undoBlocked:"It cannot be undone: something in this batch changed afterwards (for example you edited the Skill, the instructions or the settings by hand).",restore:"Restore previous version…",restoreNote:"Creates a new proposal that puts the previous text back against the current one; you review and apply it like any other.",
  },
};
const errorText=(e:unknown,language:Language)=>flowErrorText(e instanceof Error?e.message:String(e),language);

/** The provider, model and thinking level dropdowns (new agents and settings of existing ones). The options are what the user enabled. */
function SetupFields({setup:meta,available,disabled,language,onPatch}:{setup:{provider:string;model:string|null;effort:string|null};available:ConfigAgentMeta["available"];disabled:boolean;language:Language;onPatch:(p:Record<string,string|null>)=>void}){
  const c=copy[language];
  const current=available.find(p=>p.id===meta.provider);
  const models=current?.models??null;
  return <>
    <label>{c.provider} <select value={meta.provider} disabled={disabled} onChange={e=>onPatch({provider:e.target.value,model:null,effort:null})}>
      {!current&&<option value={meta.provider}>{meta.provider} ⚠</option>}
      {available.map(p=><option key={p.id} value={p.id}>{p.id}</option>)}
    </select></label>
    <label>{c.model} {models?
      <select value={meta.model??""} disabled={disabled} onChange={e=>onPatch({model:e.target.value||null,effort:null})}>
        <option value="">{c.byDefault}</option>
        {meta.model&&!models.includes(meta.model)&&<option value={meta.model}>{meta.model} ⚠</option>}
        {models.map(m=><option key={m} value={m}>{m}</option>)}
      </select>:
      <input type="text" defaultValue={meta.model??""} disabled={disabled} maxLength={100} aria-label={c.model} onBlur={e=>{const v=e.target.value.trim();if(v!==(meta.model??""))onPatch({model:v||null,effort:null})}}/>}
    </label>
    <label>{c.effort} <select value={meta.effort??""} disabled={disabled||!meta.model} onChange={e=>onPatch({effort:e.target.value||null})}>
      <option value="">{c.byDefault}</option>
      {meta.effort&&!(current?.efforts??[]).includes(meta.effort)&&<option value={meta.effort}>{meta.effort} ⚠</option>}
      {(current?.efforts??[]).map(x=><option key={x} value={x}>{x}</option>)}
    </select></label>
  </>;
}

/** Editable provider, model and thinking level of a new agent. The coordinator only suggests; the options are what the user enabled. */
function AgentEditor({meta,disabled,language,onPatch}:{meta:ConfigAgentMeta;disabled:boolean;language:Language;onPatch:(p:Record<string,string|null>)=>void}){
  const c=copy[language];
  const asked=meta.suggested;
  const origin=originOf(meta);
  return <div className="config-editor">
    <small className="advice-small">{origin.kind==="copy"?c.copies(origin.from,origin.isNew):c.scratch}</small>
    {(asked.provider||asked.model||asked.effort)&&<small className="advice-small">{c.suggested} {[asked.provider,asked.model,asked.effort].filter(Boolean).join(" · ")}</small>}
    {meta.reason&&<small className="advice-small">{c.why} {meta.reason}</small>}
    <SetupFields setup={meta} available={meta.available} disabled={disabled} language={language} onPatch={onPatch}/>
  </div>;
}

/** A settings change of an existing agent: "from X to Y" per field, the coordinator's reason, the risks, and the same dropdowns as a new
 * agent (the user may change the values before Apply). */
function SettingsView({meta,disabled,language,onPatch}:{meta:SettingsMeta;disabled:boolean;language:Language;onPatch:(p:Record<string,string|null>)=>void}){
  const c=copy[language];
  if(meta.gone||!meta.to)return <small role="status">{c.gone}</small>;
  const label={provider:c.provider,model:c.model,effort:c.effort};
  const show=(v:string|null)=>v??c.byDefault;
  return <div className="config-editor config-settings">
    <small className="advice-small">{c.settingsOf(meta.agent)}</small>
    <table className="config-setup-diff">
      <thead><tr><th scope="col"></th><th scope="col">{c.from}</th><th scope="col">{c.to}</th></tr></thead>
      <tbody>{fieldRows(meta).map(r=><tr key={r.field} className={r.changed?"is-changed":undefined}>
        <th scope="row">{label[r.field]}</th><td>{show(r.from)}</td><td>{r.changed?<strong>{show(r.to)}</strong>:<span className="advice-small">{c.unchangedField}</span>}</td>
      </tr>)}</tbody>
    </table>
    {meta.reason&&<small className="advice-small">{c.why} {meta.reason}</small>}
    {(meta.risks??[]).map(r=><small key={r} className={isSeriousRisk(r)?"config-warning":"advice-small"} role={isSeriousRisk(r)?"note":undefined}>{isSeriousRisk(r)?"⚠ ":""}{c.risk(r)}</small>)}
    {meta.inFlow&&<small className="advice-small">{c.inFlowNote}</small>}
    <SetupFields setup={meta.to} available={meta.available} disabled={disabled} language={language} onPatch={onPatch}/>
  </div>;
}

/** A Skill change: who gets it, the line diff (edits) with a rewrite marker, detector warnings and the budget impact. */
function SkillView({kind,meta,text,language}:{kind:string;meta:SkillMeta;text:string|null;language:Language}){
  const c=copy[language];
  const [full,setFull]=useState(false);
  const diff=meta.diff??[];
  const counts=diffCounts(diff);
  return <div className="config-skill">
    <small className="advice-small">{kind==="skill.create"?c.skillNew(meta.skill,meta.agent,!!meta.agentIsNew):c.skillEdit(meta.skill,meta.agent)}{diff.length>0&&<> · {c.lines(counts.added,counts.removed)}</>}</small>
    {meta.rewrite&&<small className="config-warning" role="note">⚠ {c.rewrite}</small>}
    {meta.outdated&&<small role="status">{c.outdated}</small>}
    {meta.budget&&<small className="advice-small">{c.budget(meta.budget)}</small>}
    {kind==="skill.edit"&&diff.length>0&&<pre className="config-diff" tabIndex={0}>{foldDiff(diff).map((l,i)=>l.op==="skip"
      ?<span key={i} className="diff-skip">{c.unchanged(l.count)}{"\n"}</span>
      :<span key={i} className={`diff-${l.op}`}>{l.op==="add"?"+ ":l.op==="del"?"− ":"  "}{l.text}{"\n"}</span>)}</pre>}
    {(kind==="skill.create"||full)&&text!==null&&<pre className="config-text" tabIndex={0}>{text}</pre>}
    {kind==="skill.edit"&&text!==null&&<button type="button" className="link-button" aria-expanded={full} onClick={()=>setFull(f=>!f)}>{c.fullText}</button>}
  </div>;
}

/** An instructions change of an existing agent: the line diff with a rewrite marker, the coordinator's reason, the length against the
 * limit and a "show full text" toggle (detector warnings and the second tick are shown on the row, like Skills). */
function InstructionsView({meta,text,language}:{meta:InstructionsMeta;text:string|null;language:Language}){
  const c=copy[language];
  const [full,setFull]=useState(false);
  const diff=meta.diff??[];
  const counts=diffCounts(diff);
  const size=charsInfo(meta);
  return <div className="config-skill config-instructions">
    <small className="advice-small">{c.instructionsOf(meta.agent)}{diff.length>0&&<> · {c.lines(counts.added,counts.removed)}</>}{size&&<> · <span className={size.near?"config-warning":undefined}>{c.chars(size.chars,size.limit)}</span></>}</small>
    {meta.reason&&<small className="advice-small">{c.why} {meta.reason}</small>}
    {meta.rewrite&&<small className="config-warning" role="note">⚠ {c.rewrite}</small>}
    {meta.outdated&&<small role="status">{c.instructionsOutdated}</small>}
    {!meta.outdated&&<small className="advice-small">{c.instructionsNote}</small>}
    {meta.inFlow&&<small className="advice-small">{c.instructionsInFlow}</small>}
    {diff.length>0&&<pre className="config-diff" tabIndex={0}>{foldDiff(diff).map((l,i)=>l.op==="skip"
      ?<span key={i} className="diff-skip">{c.unchanged(l.count)}{"\n"}</span>
      :<span key={i} className={`diff-${l.op}`}>{l.op==="add"?"+ ":l.op==="del"?"− ":"  "}{l.text}{"\n"}</span>)}</pre>}
    {(full||diff.length===0)&&text!==null&&<pre className="config-text" tabIndex={0}>{text}</pre>}
    {diff.length>0&&text!==null&&<button type="button" className="link-button" aria-expanded={full} onClick={()=>setFull(f=>!f)}>{c.fullText}</button>}
  </div>;
}

function Pending({pending,state,language,departmentId}:{pending:ConfigPending;state:FlowState;language:Language;departmentId:string}){
  const c=copy[language];
  const all=pending.changes.map(ch=>ch.id);
  const [ticked,setTicked]=useState<Set<string>>(new Set(all));
  // Flagged changes the user confirmed a second time ("I read the flagged lines"); never pre-ticked.
  const [confirmed,setConfirmed]=useState<Set<string>>(new Set());
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState("");
  // A new draft (a different batch) starts with everything ticked and nothing confirmed.
  useEffect(()=>{setTicked(new Set(pending.changes.map(ch=>ch.id)));setConfirmed(new Set());setError("")},[pending.id]);
  const locked=state.unfinished||!!state.coordinator?.configBatches?.locked;
  // A ticked change with a problem (an unavailable provider or model, a busy agent, a key in the text) blocks Apply until it is fixed or unticked;
  // a ticked, flagged change needs its second confirmation.
  const check=applyCheck(pending.changes,ticked,confirmed);
  const blocked=check.blocked;
  const run=async(f:()=>Promise<unknown>)=>{setBusy(true);setError("");try{await f();await state.refresh()}catch(e){setError(errorText(e,language))}finally{setBusy(false)}};
  return <section className="advice-notice config-batch" aria-label={c.title}>
    <p className="advice-head"><strong>{c.title}</strong></p>
    <small className="advice-small">{c.intro}</small>
    <ul className="config-changes">
      {pending.changes.map(ch=>{
        const downstream=dependentsOf(pending.changes,ch.id).length;
        return <li key={ch.id} className="config-change">
          <label className="config-change-head"><input type="checkbox" checked={ticked.has(ch.id)} disabled={busy} aria-label={`${c.keep}: ${ch.label}`}
            onChange={()=>setTicked(t=>toggleChange(pending.changes,t,ch.id))}/> <strong>{ch.label}</strong>{ch.problems.length>0&&<span role="img" aria-label={c.problem(ch.problems[0])}> ⚠</span>}</label>
          {ch.problems.map(p=><small key={p} role="alert" className="error">{c.problem(p)}</small>)}
          {(ch.flags?.length??0)>0&&<div className="config-flags" role="note">
            <small className="config-warning">⚠ {c.flagged((ch.flags??[]).map(c.flag).join(", "))}</small>
            <label className="config-confirm"><input type="checkbox" checked={confirmed.has(ch.id)} disabled={busy||!ticked.has(ch.id)}
              onChange={()=>setConfirmed(s=>{const n=new Set(s);if(n.has(ch.id))n.delete(ch.id);else n.add(ch.id);return n})}/> {c.confirmFlags}</label>
          </div>}
          {ch.dependsOn.length>0&&<small className="advice-small">{c.belongs}</small>}
          {downstream>0&&<small className="advice-small">{c.needs(downstream)}</small>}
          <details className="config-details" open={ch.problems.length>0||(ch.flags?.length??0)>0||isSkillKind(ch.kind)||isSettingsKind(ch.kind)||isInstructionsKind(ch.kind)}>
            <summary>{ch.kind}</summary>
            {ch.kind==="agent.create"&&!!ch.meta&&<AgentEditor meta={ch.meta as ConfigAgentMeta} disabled={busy} language={language} onPatch={patch=>void run(()=>configEdit(departmentId,pending.id,ch.id,patch))}/>}
            {isSettingsKind(ch.kind)&&!!ch.meta?<SettingsView meta={ch.meta as SettingsMeta} disabled={busy} language={language} onPatch={patch=>void run(()=>configEdit(departmentId,pending.id,ch.id,patch))}/>:
             isInstructionsKind(ch.kind)&&!!ch.meta?<InstructionsView meta={ch.meta as InstructionsMeta} text={ch.text} language={language}/>:
             isSkillKind(ch.kind)&&!!ch.meta?<SkillView kind={ch.kind} meta={ch.meta as SkillMeta} text={ch.text} language={language}/>:ch.text===null?<small className="advice-small">{c.noText}</small>:<>
              {ch.before!==null&&<><small className="advice-small">{c.replaces}</small><pre className="config-text is-before" tabIndex={0}>{ch.before}</pre></>}
              <small className="advice-small">{c.writes}</small><pre className="config-text" tabIndex={0}>{ch.text}</pre></>}
          </details>
        </li>;
      })}
    </ul>
    {pending.stale&&<small role="status">{c.stale}</small>}
    {locked&&<small role="status">{c.locked}</small>}
    {blocked&&<small role="status">{c.blocked}</small>}
    {!blocked&&check.unconfirmed.length>0&&<small role="status">{c.needsConfirm}</small>}
    <small className="advice-small">{c.makeup(compositionOf(pending.changes))} · {c.count(ticked.size,pending.changes.length)}</small>
    <span className="inline-actions">
      <button type="button" className="compact" disabled={busy||locked||pending.stale||ticked.size===0||blocked||check.unconfirmed.length>0} onClick={()=>void run(()=>configApply(departmentId,pending.id,pending.changes.filter(ch=>ticked.has(ch.id)).map(ch=>ch.id),confirmedToSend(pending.changes,ticked,confirmed)))}>{busy?c.working:c.apply}</button>
      <button type="button" className="alt compact" disabled={busy} onClick={()=>void run(()=>configDismiss(departmentId,pending.id))}>{c.dismiss}</button>
    </span>
    {error&&<small role="alert" className="error">{error}</small>}
  </section>;
}

/** The pending proposal and the applied batches that can still be undone. Nothing is shown unless the engine has one. */
export function ConfigBatches({state,language,departmentId}:{state:FlowState;language:Language;departmentId:string}){
  const c=copy[language];
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState("");
  const batches=state.coordinator?.configBatches;
  if(!batches)return null;
  async function act(f:()=>Promise<unknown>){setBusy(true);setError("");try{await f();await state.refresh()}catch(e){setError(errorText(e,language))}finally{setBusy(false)}}
  return <>
    {batches.interrupted&&<section className="advice-notice" aria-label={c.interruptedTitle}>
      <p className="advice-head"><strong>⚠ {c.interruptedTitle}</strong></p>
      <small className="advice-small">{c.interruptedNote}</small>
      <ul className="config-list">
        {batches.interrupted.applied.map(l=><li key={"a"+l}><small>✓ {c.doneLabel}: {l}</small></li>)}
        {batches.interrupted.uncertain.map(l=><li key={"u"+l}><small>? {c.uncertainLabel}: {l}</small></li>)}
        {batches.interrupted.todo.map(l=><li key={"t"+l}><small>○ {c.todoLabel}: {l}</small></li>)}
      </ul>
      {batches.interrupted.uncertain.length>0&&<small role="status">{c.uncertainBlocks}</small>}
      <span className="inline-actions">
        <button type="button" className="compact" disabled={busy||state.unfinished||batches.interrupted.uncertain.length>0} title={c.resumeHint} onClick={()=>void act(()=>configResume(departmentId,batches.interrupted!.id))}>{c.resume}</button>
        <button type="button" className="alt compact" disabled={busy||state.unfinished} onClick={()=>void act(()=>configUndoPartial(batches.interrupted!.id).then(r=>{if(r.skipped.length)setError(c.skippedAfterUndo(r.skipped))}))}>{c.undoPartial}</button>
        <button type="button" className="alt compact" disabled={busy} onClick={()=>void act(()=>configLeave(batches.interrupted!.id))}>{c.leave}</button>
      </span>
      {error&&<small role="alert" className="error">{error}</small>}
    </section>}
    {batches.pending&&<Pending pending={batches.pending} state={state} language={language} departmentId={departmentId}/>}
    {batches.applied.map(b=><section key={b.id} className="advice-notice is-applied" aria-label={c.appliedTitle}>
      <p className="advice-head"><strong>{c.appliedTitle}</strong> <small>{b.labels.join(" · ")}</small></p>
      <small className="advice-small">{b.undoable===false?`${c.undoBlocked} ${c.acceptOnly}`:c.undoNote}</small>
      {b.restorable&&<small className="advice-small">{c.restoreNote}</small>}
      <span className="inline-actions">
        <button type="button" className="compact" disabled={busy} onClick={()=>void act(()=>configAccept(b.id))}>{c.accept}</button>
        {b.undoable!==false&&<button type="button" className="alt compact" disabled={busy||state.unfinished} onClick={()=>void act(()=>configUndo(b.id))}>{c.undo}</button>}
        {b.restorable&&<button type="button" className="alt compact" disabled={busy||!!batches.pending} onClick={()=>void act(()=>configRestore(b.id))}>{c.restore}</button>}
      </span>
      {error&&<small role="alert" className="error">{error}</small>}
    </section>)}
  </>;
}

/** Whether there is anything for the card to show (the dock must stay on screen for a pending proposal). */
export const hasConfigBatches=(state:FlowState)=>{const b=state.coordinator?.configBatches;return !!b&&(!!b.pending||!!b.interrupted||b.applied.length>0)};
