import type {Language} from "../../../web/types";
import type {OutputEntry} from "./api";

type Words={
  who:(e:OutputEntry)=>string;
  ops:Record<string,string>;outcomes:Record<string,string>;
  kinds:Record<string,(e:OutputEntry,who:string)=>string>;
  file:(who:string,op:string,detail:string,outcome:string)=>string;
  mcp:(who:string,detail:string,outcome:string)=>string;
  ask:(who:string,detail:string,outcome:string)=>string;
  requested:(who:string,op:string,detail:string)=>string;
  approved:(op:string,detail:string)=>string;rejected:(op:string,detail:string)=>string;
  fallback:(e:OutputEntry)=>string;
};
const en:Words={
  who:e=>e.agentName||e.agentId||"An agent",
  ops:{list:"listed",read:"read",find:"searched",write:"wrote",edit:"edited",createFolder:"created the folder",move:"moved",delete:"deleted",restore:"restored",agentDelete:"deleted the agent",agentRestore:"restored the agent",chatDelete:"deleted the chat",chatRestore:"restored the chat",mcp:"MCP call",ask:"request"},
  outcomes:{done:"",failed:" (failed)",rejected:" (rejected)",expired:" (no answer in time)"},
  kinds:{
    "chat.simulated":(_,w)=>`${w} replied in simulation`,
    "chat.started":(e,w)=>`${w} is replying${e.detail?` (${e.detail})`:""}`,
    "chat.done":(_,w)=>`${w} replied`,
    "chat.failed":(e,w)=>`${w}'s reply failed${e.detail?`: ${e.detail}`:""}`,
    "chat.skillsReduced":(e,w)=>`${w}: skills cut back to ${e.detail??"?"} characters to fit Codex's command line (Codex accepts about 30,000 characters of instructions in total)`,
    "flow.started":e=>`Flow started (${e.detail??"?"} ${e.detail==="1"?"step":"steps"})`,
    "flow.stepStarted":(e,w)=>`${w} is working on step ${e.detail??""}`,
    "flow.stepDone":(e,w)=>`${w} finished step ${e.detail??""}`,
    "flow.stepFailed":(e,w)=>`${w}'s step failed${e.detail?`: ${e.detail}`:""}`,
    "flow.noFilesRetry":(e,w)=>`${w} ended step ${e.detail??""} without saving files: trying once more with a reminder`,
    "flow.noFiles":(e,w)=>`${w} finished step ${e.detail??""} without creating or changing files, as the plan expected: the flow waits for you`,
    "flow.stopped":e=>`Flow stopped at step ${e.detail??""}`,
    "flow.autoResumed":e=>`The app was reopened: ${e.detail??""} interrupted step(s) continued by themselves`,
    "flow.finished":()=>"Flow finished",
    "plan.proposed":e=>`The coordinator proposed a plan (${e.detail??""})`,
    "plan.blockerAsked":()=>"The coordinator asked something indispensable: that request waits for your answer",
    "plan.blockerResolved":()=>"The coordinator's question was answered: the new plan will wait for your approval",
    "plan.blockerCancelled":()=>"You cancelled the request that waited for an answer",
    "plan.approved":e=>`You approved the plan (${e.detail??""})`,
    "plan.discarded":e=>`You discarded the plan (${e.detail??""})`,
    "plan.autoApproved":e=>`The plan started by itself (${e.detail??""}), because this department runs plans without approval`,
    "plan.autoRefused":e=>`The plan did not start by itself (${e.detail??""}): it waits for your approval`,
    "plan.autoRunOn":()=>"You turned on running plans without approval in this department",
    "plan.autoRunOff":()=>"You turned off running plans without approval in this department",
    "inbound.autoOn":e=>`You turned on automatic accepting for ${e.detail??"a tool"}`,
    "inbound.autoOff":e=>`You turned off automatic accepting for ${e.detail??"a tool"}`,
    "inbound.autoAccepted":e=>`A request from ${e.detail??"another tool"} was accepted automatically`,
    "inbound.autoApplied":e=>`A change from ${e.detail??"another tool"} was applied automatically`,
    "inbound.autoRefused":e=>`A request or change from ${e.detail??"another tool"} could not be handled automatically: it waits for you`,
    "inbound.submitted":e=>`Another tool (${e.detail??"?"}) left a request in the Inbox`,
    "inbound.refused":e=>`A request from another tool was refused (${e.detail??"?"})`,
    "inbound.accepted":e=>`You accepted a request from ${e.detail??"another tool"}`,
    "inbound.rejected":e=>`You rejected a request from ${e.detail??"another tool"}`,
    "inbound.created":e=>`Another tool (${e.detail??"?"}) created a department or an agent`,
    "inbound.proposed":e=>`Another tool (${e.detail??"?"}) proposed a change that waits for your Apply`,
    "inbound.proposalApplied":e=>`You applied a change proposed by ${e.detail??"another tool"}`,
    "inbound.proposalNotApplied":e=>`A change proposed by ${e.detail??"another tool"} could not be applied`,
    "inbound.proposalRejected":e=>`You rejected a change proposed by ${e.detail??"another tool"}`,
    "activity.started":(_,w)=>`${w} started working`,
    "activity.thinking":(e,w)=>`${w} is thinking: ${e.detail??""}`,
    "activity.tool":(e,w)=>`${w} uses ${e.detail??"a tool"}`,
    "activity.toolFailed":(e,w)=>`${w}: a tool failed${e.detail?` · ${e.detail}`:""}`,
    "activity.message":(e,w)=>`${w} writes: ${e.detail??""}`,
    "activity.plan":(e,w)=>`${w}'s plan: ${e.detail??""}`,
    "activity.warning":(e,w)=>`${w}'s client reports: ${e.detail??""}`,
    "activity.error":(e,w)=>`${w}'s client failed${e.detail?`: ${e.detail}`:""}`,
    "activity.tools":(e,w)=>`${w} was offered ${e.detail??"tools"}`,
    "activity.steer":(e,w)=>`${w}: message sent during the turn · ${e.detail??""}`,
    "activity.interrupted":(_,w)=>`${w}'s turn was interrupted`,
    "codex.fallback":(e,w)=>`${w}: Codex app-server unavailable, using the old mode (file tools may be hidden from the model)${e.detail?` · ${e.detail}`:""}`,
    "activity.idle":(e,w)=>`${w} has shown no activity for ${e.detail??"?"} min (it may still be thinking; you can stop it)`,
  },
  file:(w,op,d,o)=>`${w} ${op} ${d}${o}`,
  mcp:(w,d,o)=>`${w} called ${d}${o}`,
  ask:(w,d,o)=>`${w} asked for approval: ${d}${o}`,
  requested:(w,op,d)=>`${w} is waiting for your approval: ${op} ${d}`,
  approved:(op,d)=>`You approved: ${op} ${d}`,rejected:(op,d)=>`You rejected: ${op} ${d}`,
  fallback:e=>`${e.kind}${e.detail?` · ${e.detail}`:""}`,
};
const es:Words={
  who:e=>e.agentName||e.agentId||"Un agente",
  ops:{list:"listó",read:"leyó",find:"buscó en",write:"escribió",edit:"editó",createFolder:"creó la carpeta",move:"movió",delete:"eliminó",restore:"restauró",agentDelete:"eliminó el agente",agentRestore:"restauró el agente",chatDelete:"eliminó el chat",chatRestore:"restauró el chat",mcp:"llamada MCP",ask:"petición"},
  outcomes:{done:"",failed:" (falló)",rejected:" (rechazado)",expired:" (sin respuesta a tiempo)"},
  kinds:{
    "chat.simulated":(_,w)=>`${w} respondió en simulación`,
    "chat.started":(e,w)=>`${w} está respondiendo${e.detail?` (${e.detail})`:""}`,
    "chat.done":(_,w)=>`${w} respondió`,
    "chat.failed":(e,w)=>`Falló la respuesta de ${w}${e.detail?`: ${e.detail}`:""}`,
    "chat.skillsReduced":(e,w)=>`${w}: skills reducidas a ${e.detail??"?"} caracteres para caber en la línea de comandos de Codex (admite unos 30.000 caracteres en total)`,
    "flow.started":e=>`Flujo iniciado (${e.detail??"?"} ${e.detail==="1"?"paso":"pasos"})`,
    "flow.stepStarted":(e,w)=>`${w} trabaja en el paso ${e.detail??""}`,
    "flow.stepDone":(e,w)=>`${w} terminó el paso ${e.detail??""}`,
    "flow.stepFailed":(e,w)=>`Falló el paso de ${w}${e.detail?`: ${e.detail}`:""}`,
    "flow.noFilesRetry":(e,w)=>`${w} terminó el paso ${e.detail??""} sin guardar archivos: lo intento una vez más con un recordatorio`,
    "flow.noFiles":(e,w)=>`${w} terminó el paso ${e.detail??""} sin crear ni cambiar archivos, como pedía el plan: el flujo te espera`,
    "flow.stopped":e=>`Flujo detenido en el paso ${e.detail??""}`,
    "flow.autoResumed":e=>`La app se reabrió: ${e.detail??""} paso(s) interrumpido(s) continuaron solos`,
    "flow.finished":()=>"Flujo terminado",
    "plan.proposed":e=>`El coordinador propuso un plan (${e.detail??""})`,
    "plan.blockerAsked":()=>"El coordinador preguntó algo indispensable: esa solicitud espera tu respuesta",
    "plan.blockerResolved":()=>"Se respondió la pregunta del coordinador: el nuevo plan esperará tu aprobación",
    "plan.blockerCancelled":()=>"Cancelaste la solicitud que esperaba una respuesta",
    "plan.approved":e=>`Aprobaste el plan (${e.detail??""})`,
    "plan.discarded":e=>`Descartaste el plan (${e.detail??""})`,
    "plan.autoApproved":e=>`El plan empezó solo (${e.detail??""}), porque este departamento ejecuta planes sin aprobación`,
    "plan.autoRefused":e=>`El plan no empezó solo (${e.detail??""}): espera tu aprobación`,
    "plan.autoRunOn":()=>"Activaste ejecutar planes sin aprobación en este departamento",
    "plan.autoRunOff":()=>"Apagaste ejecutar planes sin aprobación en este departamento",
    "inbound.autoOn":e=>`Activaste la aceptación automática para ${e.detail??"una herramienta"}`,
    "inbound.autoOff":e=>`Apagaste la aceptación automática para ${e.detail??"una herramienta"}`,
    "inbound.autoAccepted":e=>`Una petición de ${e.detail??"otra herramienta"} se aceptó automáticamente`,
    "inbound.autoApplied":e=>`Un cambio de ${e.detail??"otra herramienta"} se aplicó automáticamente`,
    "inbound.autoRefused":e=>`Una petición o cambio de ${e.detail??"otra herramienta"} no se pudo gestionar automáticamente: te espera`,
    "inbound.submitted":e=>`Otra herramienta (${e.detail??"?"}) dejó una petición en la bandeja`,
    "inbound.refused":e=>`Se rechazó una petición de otra herramienta (${e.detail??"?"})`,
    "inbound.accepted":e=>`Aceptaste una petición de ${e.detail??"otra herramienta"}`,
    "inbound.rejected":e=>`Rechazaste una petición de ${e.detail??"otra herramienta"}`,
    "inbound.created":e=>`Otra herramienta (${e.detail??"?"}) creó un departamento o un agente`,
    "inbound.proposed":e=>`Otra herramienta (${e.detail??"?"}) propuso un cambio que espera tu Aplicar`,
    "inbound.proposalApplied":e=>`Aplicaste un cambio propuesto por ${e.detail??"otra herramienta"}`,
    "inbound.proposalNotApplied":e=>`No se pudo aplicar un cambio propuesto por ${e.detail??"otra herramienta"}`,
    "inbound.proposalRejected":e=>`Rechazaste un cambio propuesto por ${e.detail??"otra herramienta"}`,
    "activity.started":(_,w)=>`${w} empezó a trabajar`,
    "activity.thinking":(e,w)=>`${w} piensa: ${e.detail??""}`,
    "activity.tool":(e,w)=>`${w} usa ${e.detail??"una herramienta"}`,
    "activity.toolFailed":(e,w)=>`${w}: falló una herramienta${e.detail?` · ${e.detail}`:""}`,
    "activity.message":(e,w)=>`${w} escribe: ${e.detail??""}`,
    "activity.plan":(e,w)=>`Plan de ${w}: ${e.detail??""}`,
    "activity.warning":(e,w)=>`El cliente de ${w} avisa: ${e.detail??""}`,
    "activity.error":(e,w)=>`Falló el cliente de ${w}${e.detail?`: ${e.detail}`:""}`,
    "activity.tools":(e,w)=>`${w} recibió ${e.detail??"herramientas"}`,
    "activity.steer":(e,w)=>`${w}: mensaje enviado durante el turno · ${e.detail??""}`,
    "activity.interrupted":(_,w)=>`Se interrumpió el turno de ${w}`,
    "codex.fallback":(e,w)=>`${w}: app-server de Codex no disponible, uso el modo anterior (el modelo puede no ver las herramientas de archivos)${e.detail?` · ${e.detail}`:""}`,
    "activity.idle":(e,w)=>`${w} lleva ${e.detail??"?"} min sin actividad visible (puede seguir pensando; puedes detenerlo)`,
  },
  file:(w,op,d,o)=>`${w} ${op} ${d}${o}`,
  mcp:(w,d,o)=>`${w} llamó a ${d}${o}`,
  ask:(w,d,o)=>`${w} pidió aprobación: ${d}${o}`,
  requested:(w,op,d)=>`${w} espera tu aprobación: ${op} ${d}`,
  approved:(op,d)=>`Aprobaste: ${op} ${d}`,rejected:(op,d)=>`Rechazaste: ${op} ${d}`,
  fallback:e=>`${e.kind}${e.detail?` · ${e.detail}`:""}`,
};
const words=(language:Language)=>language==="es"?es:en;

/** The entry as a sentence in the UI language (the engine only sends codes and names). */
export function describe(entry:OutputEntry,language:Language):string{
  const w=words(language),who=w.who(entry),detail=entry.detail??"";
  const known=w.kinds[entry.kind];
  if(known)return known(entry,who);
  const [source,a,b]=entry.kind.split(".");
  if(source==="approval"&&(a==="requested"||a==="approved"||a==="rejected")){
    const op=w.ops[b]??b??"";
    if(a==="requested")return w.requested(who,op,detail);
    return a==="approved"?w.approved(op,detail):w.rejected(op,detail);
  }
  if(b!==undefined&&(source==="file"||source==="mcp"||source==="approval"||source==="agents"||(source==="chat"&&(a==="chatDelete"||a==="chatRestore")))){
    const outcome=w.outcomes[b]??"";
    if(a==="mcp")return w.mcp(who,detail,outcome);
    if(a==="ask")return w.ask(who,detail,outcome);
    if(a==="agentDelete"||a==="agentRestore"||a==="chatDelete"||a==="chatRestore")return `${w.ops[a]} ${detail}${outcome}`;
    return w.file(who,w.ops[a]??a,detail,outcome);
  }
  return w.fallback(entry);
}

const ui={
  en:{title:"Output",empty:"Nothing yet. What the agents do (replies, flow steps, what the model is doing, files, MCP calls, approvals) appears here while the app is open.",
    scope:"Show",thisDepartment:"This department",allDepartments:"All departments",clear:"Clear",follow:"Follow new entries",
    dropped:"Older entries were dropped: only the newest 2000 are kept.",unavailable:"The activity log is not available right now.",
    sources:{chat:"Chat",plan:"Plan",flow:"Flow",file:"Files",mcp:"MCP",inbound:"Inbox",approval:"Approval",agents:"Agents",activity:"Model"} as Record<string,string>,
    levels:{info:"Info",success:"Done",warning:"Attention",error:"Error"} as Record<string,string>,newEntries:(n:number)=>`${n} new`},
  es:{title:"Output",empty:"Aún no hay nada. Lo que hacen los agentes (respuestas, pasos de flujos, lo que hace el modelo, archivos, llamadas MCP, aprobaciones) aparece aquí mientras la app está abierta.",
    scope:"Mostrar",thisDepartment:"Este departamento",allDepartments:"Todos los departamentos",clear:"Limpiar",follow:"Seguir las nuevas entradas",
    dropped:"Se descartaron entradas antiguas: solo se guardan las 2000 más recientes.",unavailable:"El registro de actividad no está disponible ahora.",
    sources:{chat:"Chat",plan:"Plan",flow:"Flujo",file:"Archivos",mcp:"MCP",inbound:"Bandeja",approval:"Aprobación",agents:"Agentes",activity:"Modelo"} as Record<string,string>,
    levels:{info:"Info",success:"Hecho",warning:"Atención",error:"Error"} as Record<string,string>,newEntries:(n:number)=>`${n} nuevas`},
};
export const outputText=(language:Language)=>ui[language];
