import React from "react";
import type {Language} from "../../../web/types";
import {elapsed,modelShown,platformName,providerName,skillCounts,tokens,usageSource} from "./logic";
import type {RunRecord,SkillDelivery,Source} from "./types";

/** "Run details" of one agent turn (a chat reply or a flow step): provider, model, time, tokens, instructions and skills, each
 *  value tagged with where it comes from. Shows only what the engine recorded; a value the provider did not give reads "—". */
const copy={
  en:{
    title:"Run details",simulated:"Simulated: no provider call, no tokens",failed:"ended with an error",
    provider:"Provider",model:"Model",requested:"Requested",time:"Time",tokensIn:"Input",tokensOut:"Output",cacheRead:"Cache read",cacheWrite:"Cache write",
    instructions:"Instructions",chars:(n:number)=>`${n.toLocaleString("en-US")} characters`,noInstructions:"none",
    guardrails:"Guardrails",noGuardrails:"none active",guardrailsUsed:(d:number,a:number,n:number)=>`${d} department + ${a} agent rules · ${n.toLocaleString("en-US")} characters`,
    skills:"Skills",noSkills:"none active",budget:(n:number|null)=>n===null?"budget: no limit":`budget: ${n.toLocaleString("en-US")} characters`,
    clientDefault:"client default",effort:"thinking",in:"in",out:"out",
    excludesCache:"Claude counts input without the cache reads.",includesCache:"Codex counts input including the cached part.",
    source:{measured:"Measured",reported:"Reported",derived:"Derived",requested:"Requested",none:"Not reported"} as Record<Source,string>,
    sourceHint:{measured:"Measured by the app on your computer.",reported:"Reported by the provider's own client for this turn.",derived:"Computed by the app from the provider's running total for the session.",requested:"What the app asked for; the provider did not say which model ran.",none:"The provider did not report this value."} as Record<Source,string>,
    delivery:{full:"full",onDemand:"on demand",catalogOnly:"catalog only",omitted:"omitted"} as Record<SkillDelivery,string>,
    deliveryHint:{full:"Its whole content went with the instructions.",onDemand:"Listed with its path; the agent reads it with the file tools when needed.",catalogOnly:"Only its name and description went: its content was over the skills budget.",omitted:"Not sent: over the skills budget, or not reachable this turn."} as Record<SkillDelivery,string>,
  },
  es:{
    title:"Detalles de la ejecución",simulated:"Simulado: sin llamada al proveedor ni tokens",failed:"terminó con error",
    provider:"Proveedor",model:"Modelo",requested:"Solicitado",time:"Tiempo",tokensIn:"Entrada",tokensOut:"Salida",cacheRead:"Caché leída",cacheWrite:"Caché escrita",
    instructions:"Instrucciones",chars:(n:number)=>`${n.toLocaleString("es-ES")} caracteres`,noInstructions:"ninguna",
    guardrails:"Guardrails",noGuardrails:"ninguna activa",guardrailsUsed:(d:number,a:number,n:number)=>`${d} del departamento + ${a} del agente · ${n.toLocaleString("es-ES")} caracteres`,
    skills:"Skills",noSkills:"ninguna activa",budget:(n:number|null)=>n===null?"presupuesto: sin límite":`presupuesto: ${n.toLocaleString("es-ES")} caracteres`,
    clientDefault:"predeterminado del cliente",effort:"razonamiento",in:"entrada",out:"salida",
    excludesCache:"Claude cuenta la entrada sin las lecturas de caché.",includesCache:"Codex cuenta la entrada incluyendo la parte en caché.",
    source:{measured:"Medido",reported:"Informado",derived:"Calculado",requested:"Solicitado",none:"No informado"} as Record<Source,string>,
    sourceHint:{measured:"Medido por la app en tu equipo.",reported:"Informado por el cliente oficial del proveedor en este turno.",derived:"Calculado por la app a partir del total acumulado de la sesión que informa el proveedor.",requested:"Lo que pidió la app; el proveedor no dijo qué modelo usó.",none:"El proveedor no informó este valor."} as Record<Source,string>,
    delivery:{full:"completa",onDemand:"bajo demanda",catalogOnly:"solo catálogo",omitted:"omitida"} as Record<SkillDelivery,string>,
    deliveryHint:{full:"Su contenido completo fue con las instrucciones.",onDemand:"Listada con su ruta; el agente la lee con las herramientas de archivos cuando la necesita.",catalogOnly:"Solo fueron su nombre y descripción: su contenido superaba el presupuesto de skills.",omitted:"No se envió: superaba el presupuesto de skills o no era accesible en este turno."} as Record<SkillDelivery,string>,
  },
};

function Tag({source,c}:{source:Source;c:typeof copy.en}){
  return <span className={`rd-tag is-${source}`} title={c.sourceHint[source]}>{c.source[source]}</span>;
}
function Num({value,c}:{value:number|null|undefined;c:typeof copy.en}){
  const text=tokens(value);
  return text===null?<span className="rd-missing" title={c.sourceHint.none} aria-label={c.source.none}>—</span>:<b>{text}</b>;
}

export function RunDetails({run,simulated,language,className}:{run?:RunRecord|null;simulated?:boolean;language:Language;className?:string}){
  const c=copy[language==="es"?"es":"en"];
  if(!run){
    return simulated?<p className={`run-details is-simulated ${className??""}`}><span className="rd-tag is-none">{c.source.none}</span> {c.simulated}</p>:null;
  }
  const shown=modelShown(run);
  const source=usageSource(run);
  const u=run.usage;
  const counts=skillCounts(run.skills);
  const platform=platformName(run.provider,run.runtime);
  const summary=[providerName(run.provider,run.runtime),shown.model??c.clientDefault,elapsed(run.elapsedMs)];
  return <details className={`run-details ${className??""}`}>
    <summary>
      <span className="rd-title">{c.title}</span>
      <span className="rd-line">{summary.join(" · ")}
        {u&&<> · <Num value={u.input} c={c}/> {c.in} / <Num value={u.output} c={c}/> {c.out}</>}
        {counts.length>0&&<> · {c.skills}: {counts.map(x=>`${x.count} ${c.delivery[x.delivery]}`).join(", ")}</>}
        {!run.ok&&<> · <span className="rd-failed">{c.failed}</span></>}
      </span>
    </summary>
    <dl className="rd-grid">
      <dt>{c.provider}</dt><dd>{providerName(run.provider,run.runtime)}{platform&&<small> · {language==="es"?"vía":"via"} {platform}</small>}</dd>
      <dt>{c.model}</dt><dd>{shown.model??c.clientDefault} <Tag source={shown.source} c={c}/>
        {run.reportedModel&&run.requestedModel&&run.requestedModel!==run.reportedModel&&<small> · {c.requested}: {run.requestedModel}</small>}
        {run.requestedEffort&&<small> · {c.effort}: {run.requestedEffort}</small>}</dd>
      <dt>{c.time}</dt><dd>{elapsed(run.elapsedMs)} <Tag source="measured" c={c}/></dd>
      <dt>{c.tokensIn}</dt><dd><Num value={u?.input} c={c}/> <Tag source={u?.input!=null?source:"none"} c={c}/></dd>
      <dt>{c.tokensOut}</dt><dd><Num value={u?.output} c={c}/> <Tag source={u?.output!=null?source:"none"} c={c}/></dd>
      <dt>{c.cacheRead}</dt><dd><Num value={u?.cacheRead} c={c}/> <Tag source={u?.cacheRead!=null?source:"none"} c={c}/></dd>
      <dt>{c.cacheWrite}</dt><dd><Num value={u?.cacheWrite} c={c}/> <Tag source={u?.cacheWrite!=null?source:"none"} c={c}/></dd>
      <dt>{c.instructions}</dt><dd>{run.instructionsChars>0?c.chars(run.instructionsChars):c.noInstructions} <Tag source="measured" c={c}/></dd>
      <dt>{c.guardrails}</dt><dd>{(run.guardrailsDepartment??0)+(run.guardrailsAgent??0)===0?c.noGuardrails:c.guardrailsUsed(run.guardrailsDepartment,run.guardrailsAgent,run.guardrailsChars)} <Tag source="measured" c={c}/></dd>
      <dt>{c.skills}</dt><dd>{run.skills.length===0?c.noSkills:<>
        <ul className="rd-skills">{run.skills.map(s=><li key={`${s.origin}/${s.name}`}><code>{s.name}</code> <span className={`rd-delivery is-${s.delivery}`} title={c.deliveryHint[s.delivery]}>{c.delivery[s.delivery]}</span></li>)}</ul>
        <small>{c.budget(run.skillsBudget)}</small> <Tag source="measured" c={c}/></>}</dd>
    </dl>
    {u?.inputCounts&&<p className="rd-note">{c[u.inputCounts]}</p>}
  </details>;
}
