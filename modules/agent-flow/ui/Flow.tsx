import {useDataChanged} from "../../../web/dataChanged";
import React,{useCallback,useEffect,useRef,useState} from "react";
import {providerKey,providerLabel} from "../../../web/types";
import type {Language} from "../../../web/types";
import * as transport from "../../../web/transport";
import {findReferences} from "../../agents-chat";
import type {CoordinatorState,Flow,FlowOrderEntry,FlowStages,FlowStep,FlowStepStatus,PlanCriterionEdit,PlanTaskEdit,PlanSpec} from "./types";
import {approvePlan,cancelBlocker,discardPlan,editPlan,flowCommand,flowState,openReference,planMessage,setCoordinator as setCoordinatorRole,setCoordinatorEnabled,setAutoRun,setConfigWrites,setFlowStages,startFlow} from "./api";
import {coordinatorKey} from "./plan";
import {activateStage,allAtOnce,chain,deactivateStage,flatten,flowStages,joinStage,moveAgent,newStageAt,sameStages,stageIndexOf,stageOfStep,stagesOf,stagesText} from "./turns";
import {backgroundPollAllowed} from "../../notifications/ui/notify";
import {rememberCustom} from "./FlowMode";

/** Ordered flow of a department (phase D.1): the engine runs it; this UI shows its progress and sends the user's
 * choices. The scene's turn badges, greyed agents and bubbles (phase D.2) live in Scene.tsx. */
const PROVIDERS:Record<string,string>={codex:"Codex",claude:"Claude",antigravity:"Antigravity",grok:"Grok",cursor:"Cursor"};
const copy={
  es:{
    flow:"Flujo",title:(done:number,total:number)=>`Flujo del departamento · ${done}/${total}`,
    flowStatus:{running:"En curso",failed:"Detenido por un fallo",interrupted:"Interrumpido",done:"Terminado",stopped:"Detenido"},
    stepStatus:{pending:"Pendiente",running:"Trabajando…",waitingApproval:"Espera tu aprobación",done:"Hecho",failed:"Falló",skipped:"Saltado",stopped:"Detenido"} satisfies Record<FlowStepStatus,string>,
    stop:"Detener flujo",stopAll:"Detener todo",retry:"Reintentar paso",skip:"Pasar al siguiente",retryAll:"Reintentar los que fallaron",accept:"Continuar igual",acceptOne:(name:string)=>`Continuar igual con ${name}`,noFilesTag:"sin archivos",skipAll:"Pasar todos al siguiente",retryOne:(name:string)=>`Reintentar a ${name}`,skipOne:(name:string)=>`Pasar a ${name} al siguiente`,
    stageOf:(n:number,k:number)=>`etapa ${n}/${k}`,parallelTag:"a la vez",stillWorking:(names:string)=>`${names} sigue${names.includes(",")?"n":""} trabajando.`,details:"Ver detalles",hideDetails:"Ocultar detalles",close:"Cerrar",
    resumeIn:(s:number)=>`La app se cerró mientras trabajaba. El flujo continuará solo en ${s} s.`,resumeCancel:"Cancelar",resumeHeld:(names:string)=>`${names} espera tu decisión: ejecutó comandos o ya se reintentó varias veces.`,failedAt:(n:number,agent:string)=>`Falló el paso ${n} (${agent}).`,interruptedAt:(n:number,agent:string)=>`El motor se cerró durante el paso ${n} (${agent}).`,
    consolidationPending:(name:string)=>`La síntesis de ${name} empezará al terminar la etapa.`,consolidating:(name:string)=>`${name} está comparando las entregas en modo de solo lectura.`,consolidationDone:"El coordinador guardó la síntesis en el chat.",consolidationFailed:(name:string)=>`Falló la consolidación de ${name}. Puedes reintentarla o terminar el flujo y revisar las entregas por separado.`,consolidationSkipped:"Terminó sin la síntesis del coordinador; revisa las entregas por separado.",
    request:"Petición",attempts:(n:number)=>n===1?"1 intento":`${n} intentos`,model:"Modelo",defaultModel:"predeterminado del cliente",indications:"Tus indicaciones",
    skipHint:"«Pasar al siguiente» da a la siguiente etapa los resultados disponibles.",
    simulated:"simulado",live:"real",
    order:"Orden del flujo",orderHint:"Los mensajes sin @mención en el chat general van a los agentes activos, por etapas: los de una misma etapa trabajan a la vez, cada etapa recibe los resultados de la anterior y la última entrega. Con @nombre hablas solo con ese agente.",
    active:"Activos",inactive:"Inactivos",activate:"Activar",remove:"Quitar",up:"Subir",down:"Bajar",none:"Ningún agente activo: activa al menos uno para usar el flujo.",
    noAgents:"Este departamento no tiene agentes.",locked:"Hay un flujo sin terminar: el orden no se puede cambiar hasta que termine o lo detengas.",saving:"Guardando…",
    hintFlow:(names:string)=>`Flujo: ${names}`,hintAllAtOnce:(names:string)=>`Todos a la vez: ${names}`,hintSolo:(name:string)=>`Responderá ${name} (único agente activo)`,hintNone:"Sin agentes activos: actívalos en Configurar › Orden del flujo, o menciona a uno con @.",
    hintBusy:"Hay un flujo en curso: usa @nombre para dar indicaciones a un agente.",hintPaused:"El flujo está detenido por un fallo: reintenta, pasa al siguiente o detenlo antes de enviar otro.",
    bubbleFailed:"Mi paso falló.",openRef:"Abrir",refsTitle:"Archivos y carpetas mencionados",openFailed:"No se pudo abrir.",
    hintCoordinator:(name:string)=>`${name} (coordinador) planifica contigo; nada empieza hasta que apruebes el plan`,hintPlanning:"El coordinador está pensando: espera su respuesta.",hintQuestion:"El coordinador espera tu respuesta: escríbela aquí. También puedes pedir otra cosa mientras tanto.",hintChoose:"Hay una pregunta sin responder: elige en su tarjeta si este mensaje la responde o es una solicitud independiente.",hintDraft:"Hay un plan esperando tu decisión: apruébalo, edítalo o escribe tus cambios.",
  },
  en:{
    flow:"Flow",title:(done:number,total:number)=>`Department flow · ${done}/${total}`,
    flowStatus:{running:"Running",failed:"Stopped by a failure",interrupted:"Interrupted",done:"Finished",stopped:"Stopped"},
    stepStatus:{pending:"Pending",running:"Working…",waitingApproval:"Waiting for your approval",done:"Done",failed:"Failed",skipped:"Skipped",stopped:"Stopped"} satisfies Record<FlowStepStatus,string>,
    stop:"Stop flow",stopAll:"Stop all",retry:"Retry step",skip:"Pass to the next",retryAll:"Retry the failed ones",accept:"Continue anyway",acceptOne:(name:string)=>`Continue anyway with ${name}`,noFilesTag:"no files",skipAll:"Pass them all on",retryOne:(name:string)=>`Retry ${name}`,skipOne:(name:string)=>`Pass ${name} on`,
    stageOf:(n:number,k:number)=>`stage ${n}/${k}`,parallelTag:"at once",stillWorking:(names:string)=>`${names} ${names.includes(",")?"are":"is"} still working.`,details:"View details",hideDetails:"Hide details",close:"Close",
    resumeIn:(s:number)=>`The app was closed while this worked. The flow will continue by itself in ${s} s.`,resumeCancel:"Cancel",resumeHeld:(names:string)=>`${names} waits for your decision: it ran commands or was already retried several times.`,failedAt:(n:number,agent:string)=>`Step ${n} (${agent}) failed.`,interruptedAt:(n:number,agent:string)=>`The engine closed during step ${n} (${agent}).`,
    consolidationPending:(name:string)=>`${name}'s synthesis will start when the stage ends.`,consolidating:(name:string)=>`${name} is comparing the deliveries in read-only mode.`,consolidationDone:"The coordinator saved the synthesis in chat.",consolidationFailed:(name:string)=>`${name}'s consolidation failed. Retry it or finish the flow and review the deliveries separately.`,consolidationSkipped:"The flow ended without coordinator synthesis; review the deliveries separately.",
    request:"Request",attempts:(n:number)=>n===1?"1 attempt":`${n} attempts`,model:"Model",defaultModel:"client default",indications:"Your indications",
    skipHint:"“Pass to the next” gives the next stage the results available.",
    simulated:"simulated",live:"live",
    order:"Flow order",orderHint:"Messages without an @mention in the general chat go to the active agents, in stages: the agents of one stage work at the same time, each stage receives the results of the previous one and the last one delivers. With @name you talk to that agent only.",
    active:"Active",inactive:"Inactive",activate:"Activate",remove:"Remove",up:"Move up",down:"Move down",none:"No active agent: activate at least one to use the flow.",
    noAgents:"This department has no agents.",locked:"A flow is unfinished: the order cannot change until it ends or you stop it.",saving:"Saving…",
    hintFlow:(names:string)=>`Flow: ${names}`,hintAllAtOnce:(names:string)=>`All at once: ${names}`,hintSolo:(name:string)=>`${name} will answer (only active agent)`,hintNone:"No active agents: activate them in Configure › Flow order, or mention one with @.",
    hintBusy:"A flow is running: use @name to give an agent indications.",hintPaused:"The flow stopped on a failure: retry, pass on or stop it before sending another.",
    bubbleFailed:"My step failed.",openRef:"Open",refsTitle:"Files and folders mentioned",openFailed:"It could not be opened.",
    hintCoordinator:(name:string)=>`${name} (coordinator) plans with you; nothing starts until you approve the plan`,hintPlanning:"The coordinator is thinking: wait for its reply.",hintQuestion:"The coordinator is waiting for your answer: write it here. You can also ask for something else meanwhile.",hintChoose:"A question is unanswered: choose on its card whether this message answers it or is a separate request.",hintDraft:"A plan is waiting for your decision: approve it, edit it or write your changes.",
  },
};

/** Engine error codes in the user's language. */
export function flowErrorText(error:string,language:Language):string{
  const es=language==="es";
  const code=error.split(":")[0].trim();
  const known:Record<string,[string,string]>={
    "plan.checkout":["Revisa el proyecto, la rama base y los conflictos en Worktrees. Si ya se creó la rama de esta tarea, selecciona su worktree y usa Manual.","Check the project, base branch and conflicts in Worktrees. If this task branch already exists, select its worktree and use Manual."],
    "flow.noAgents":["No hay agentes activos en este departamento. Actívalos en Configurar › Orden del flujo, o menciona a uno con @nombre.","There are no active agents in this department. Activate them in Configure › Flow order, or mention one with @name."],
    "flow.busy":["Ya hay un flujo sin terminar en este departamento. Usa @nombre para dar indicaciones, o espera a que termine.","This department already has an unfinished flow. Use @name to give indications, or wait for it to end."],
    "advice.stale":["El grupo cambió desde que se mostró el aviso. Revisa el equipo y vuelve a intentarlo.","The group changed since the notice was shown. Check the team and try again."],
    "advice.nameTaken":["Ese nombre ya lo usa otro agente. Elige otro.","That name is already used by another agent. Pick another."],
    "advice.invalidName":["Nombre no válido: 1 a 24 letras, números, espacios, _ o -.","Invalid name: 1 to 24 letters, numbers, spaces, _ or -."],
    "advice.undoChanged":["Cambiaste el flujo después de aplicar el aviso, así que no se puede deshacer sin pisar tus cambios. Ajusta el flujo a mano.","You changed the flow after applying the notice, so it cannot be undone without overwriting your changes. Adjust the flow by hand."],
    "advice.alreadyUndone":["Este cambio ya se deshizo.","This change was already undone."],
    "config.alreadyApplying":["Este cambio ya se está aplicando o quedó a medias: decide con la tarjeta de cambio interrumpido.","This change is already being applied or was left half way: decide with the interrupted-change card."],
    "config.interrupted":["Un cambio de equipo quedó a medias en este departamento. Reanúdalo, deshazlo o déjalo como está antes de seguir.","A team change was left half way in this department. Resume it, undo it or leave it as it is before continuing."],
    "config.uncertain":["Hay pasos dudosos: no se puede reanudar. Deshaz lo aplicado o déjalo como está.","Some steps are uncertain, so it cannot be resumed. Undo what was applied or leave it as it is."],
    "config.partialStep":["Un paso falló después de escribir parte de su cambio. Lo anterior se deshizo; decide con la tarjeta de cambio interrumpido.","A step failed after writing part of its change. The earlier steps were put back; decide with the interrupted-change card."],
    "config.notInterrupted":["Ese cambio ya no está esperando una decisión.","That change is no longer waiting for a decision."],
    "config.stale":["El equipo cambió desde que se escribió la propuesta, así que no se aplicó nada. Pídela de nuevo.","The team changed since the proposal was written, so nothing was applied. Ask for it again."],
    "config.undoChanged":["Algo cambió después de aplicar este lote, así que no se puede deshacer sin pisar tus cambios. Ajusta la configuración a mano.","Something changed after this batch was applied, so it cannot be undone without overwriting your changes. Adjust the configuration by hand."],
    "config.alreadyUndone":["Este lote ya se deshizo.","This batch was already undone."],
    "config.accepted":["Ya aceptaste este lote: se queda como está y no se puede deshacer desde aquí.","You already accepted this batch: it stays as it is and cannot be undone from here."],
    "config.notPending":["Esta propuesta ya no está pendiente.","This proposal is no longer pending."],
    "config.notApplied":["Este lote no está aplicado.","This batch is not applied."],
    "config.pending":["Ya hay una propuesta pendiente en este departamento. Aplícala o descártala primero.","This department already has a pending proposal. Apply or dismiss it first."],
    "config.hasProblems":["Un cambio marcado tiene un problema (proveedor o modelo no disponible, agente ocupado o algo que parece una clave): corrígelo o desmárcalo antes de aplicar.","A ticked change has a problem (provider or model not available, busy agent, or something that looks like a key): fix it or untick it before applying."],
    "config.needsConfirmation":["Un cambio marcado tiene líneas señaladas: confirma que las leíste o desmárcalo.","A ticked change has flagged lines: confirm you read them or untick it."],
    "config.nothingToRestore":["No hay texto anterior que restaurar: la Skill o el agente ya no existen, o ya tienen ese texto.","There is no previous text to restore: the Skill or agent is gone, or already has that text."],
    "config.agentBusy":["El agente está trabajando: espera a que termine para cambiar sus Skills, instrucciones o ajustes.","The agent is working: wait until it finishes to change its Skills, instructions or settings."],
    "config.coordinatorSelf":["Las instrucciones, Skills y ajustes del coordinador solo los cambias tú, en Ajustes.","Only you change the coordinator's own instructions, Skills and settings, in Settings."],
    "config.skillExists":["Ese agente ya tiene una Skill con ese nombre.","That agent already has a Skill with that name."],
    "config.tooManySkills":["Ese agente ya tiene el máximo de Skills propias.","That agent already has the maximum number of own Skills."],
    "config.invalidSkill":["El texto de una Skill no es válido (descripción o contenido vacíos o demasiado largos).","A Skill's text is not valid (empty or too long description or content)."],
    "config.duplicateTarget":["Dos cambios tocan la misma Skill, o los mismos ajustes o instrucciones de un agente.","Two changes touch the same Skill, or the same agent's settings or instructions."],
    "config.tooMuchText":["La propuesta escribe demasiado texto de una vez.","The proposal writes too much text at once."],
    "config.unknownSource":["El agente que se iba a copiar no existe.","The agent to copy does not exist."],
    "config.invalidName":["Nombre de agente no válido: 1 a 24 letras, números, espacios, _ o -.","Invalid agent name: 1 to 24 letters, numbers, spaces, _ or -."],
    "config.invalidInstructions":["Las instrucciones de un agente no son válidas (más de 8.000 caracteres o caracteres de control).","An agent's instructions are not valid (more than 8,000 characters or control characters)."],
    "config.duplicateAgent":["Un agente aparece dos veces en el orden del flujo.","An agent appears twice in the flow order."],
    "config.nameTaken":["Ya existe un agente con ese nombre.","An agent with that name already exists."],
    "config.unknownAgent":["La propuesta nombra un agente que no existe.","The proposal names an agent that does not exist."],
    "config.notEditable":["Ese campo no se puede editar.","That field cannot be edited."],
    "config.disabled":["Las propuestas de configuración están apagadas en este departamento.","Configuration proposals are off in this department."],
    "config.nothingSelected":["Marca al menos un cambio.","Tick at least one change."],
    "config.dependency":["Un cambio marcado necesita otro que no está marcado.","A ticked change needs another one that is not ticked."],
    "config.rollbackIncomplete":["Un cambio falló y no se pudo revertir del todo lo que ya se había aplicado. Revisa la configuración y el panel de salida.","A change failed and what had already been applied could not be fully reverted. Check the configuration and the output panel."],
    "config.unsupportedKind":["Este tipo de cambio no está disponible.","This kind of change is not available."],
    "config.invalidChange":["La propuesta contiene un cambio no válido.","The proposal contains an invalid change."],
    "config.batchNotFound":["No se encontró esa propuesta.","That proposal was not found."],
    "advice.invalidRequest":["Solicitud no válida.","Invalid request."],
    "flow.locked":["Hay un flujo sin terminar: no se puede cambiar el orden ni mover a sus agentes hasta que termine o lo detengas.","A flow is unfinished: the order cannot change and its agents cannot move until it ends or you stop it."],
    "flow.noFiles":["Este paso terminó sin crear ni cambiar ningún archivo, pero el plan decía que debía producirlos. Reinténtalo, continúa igual con lo que entregó o detén el flujo.","This step ended without creating or changing any file, but the plan said it should produce files. Retry it, continue with what it delivered, or stop the flow."],
    "flow.notPaused":["El flujo ya no está esperando esa decisión.","The flow is no longer waiting for that choice."],
    "flow.notRunning":["El flujo ya terminó.","The flow already ended."],
    "flow.interrupted":["El motor se cerró mientras este paso trabajaba.","The engine closed while this step was working."],
    "flow.consolidationFailed":["No se pudo consolidar la entrega del coordinador. Reinténtala o termina el flujo y revisa las entregas por separado.","The coordinator could not consolidate the deliveries. Retry it or finish the flow and review them separately."],
    "flow.consolidationInterrupted":["El motor se cerró durante la consolidación. Reinténtala o termina el flujo.","The engine closed during consolidation. Retry it or finish the flow."],
    "flow.agentGone":["El agente ya no está en el departamento (se movió, ocultó o borró).","The agent is no longer in the department (moved, hidden or deleted)."],
    "flow.providerDisabled":["El proveedor de este agente está desactivado en Configuración.","This agent's provider is disabled in Settings."],
    "flow.agentNotInDepartment":["Ese agente no está en este departamento.","That agent is not in this department."],
    "flow.duplicateAgent":["Cada agente aparece una sola vez en el flujo. Para repetir un rol, duplica el agente.","Each agent appears once in the flow. To repeat a role, duplicate the agent."],
    "files.claimedInStage":["Otro agente de la misma etapa ya escribió ese archivo; cada uno escribe en su propia carpeta.","Another agent of the same stage already wrote that file; each one writes in its own folder."],
    "flow.invalidConversation":["El flujo solo se lanza desde el chat general del departamento.","A flow only starts from the department's general chat."],
    "flow.steeringTooLong":["Las indicaciones para este paso son demasiado largas.","The indications for this step are too long."],
    "refs.missing":["Ya no existe en las carpetas del departamento.","It no longer exists in the department folders."],
    "flow.coordinatorNoTurn":["El coordinador no tiene turno en el flujo: planifica antes de que empiece.","The coordinator has no turn in the flow: it plans before it starts."],
    "plan.noCoordinator":["Este departamento no tiene coordinador. Agrégalo en la escena.","This department has no coordinator. Add one in the scene."],
    "plan.disabled":["La planificación con el coordinador está apagada en este departamento.","Planning with the coordinator is off in this department."],
    "plan.busy":["El coordinador sigue trabajando en tu mensaje anterior. Espera su respuesta.","The coordinator is still working on your previous message. Wait for its reply."],
    "plan.blocked":["Esa solicitud espera tu respuesta a una pregunta del coordinador. Respóndela en el chat o cancela la solicitud.","That request is waiting for your answer to a question of the coordinator. Answer it in the chat or cancel the request."],
    "plan.needsChoice":["Hay solicitudes que esperan tu respuesta. Elige en la tarjeta de la pregunta si este mensaje la responde o es una solicitud independiente.","Some requests are waiting for your answer. Choose on the question's card whether this message answers it or is a separate request."],
    "plan.blockerClosed":["Esa pregunta ya se respondió.","That question was already answered."],
    "plan.blockerCancelled":["Esa solicitud ya se canceló.","That request was already cancelled."],
    "plan.blockerNotFound":["Esa pregunta ya no existe.","That question no longer exists."],
    "plan.notDraft":["Ese plan ya no es un borrador (se aprobó, se descartó o lo reemplazó otro).","That plan is no longer a draft (it was approved, discarded or replaced)."],
    "plan.layoutChanged":["Cambiaste las etapas del flujo después de hacer el plan. Pide al coordinador que lo revise con las etapas actuales.","You changed the flow stages after the plan was made. Ask the coordinator to revise it with the current stages."],
    "plan.agentNotInDepartment":["Ese agente no está en este departamento.","That agent is not in this department."],
    "plan.providerNotSupported":["Solo los agentes de Claude o Codex pueden ser coordinador (los otros proveedores no tienen aislamiento verificado).","Only Claude or Codex agents can be the coordinator (the other providers have no verified isolation)."],
    "plan.agentNotInPlan":["Ese agente no está en el plan.","That agent is not in the plan."],
    "plan.invalid":["El plan no es válido. Revisa que cada agente tenga su tarea (o un motivo para saltarlo) y que alguien trabaje.","The plan is not valid. Check that every agent has a task (or a reason to skip it) and that somebody works."],
    "plan.notFound":["Ese plan ya no existe.","That plan no longer exists."],
    "plan.disk":["No se pudo guardar el plan. Revisa permisos y espacio.","The plan could not be saved. Check permissions and disk space."],
  };
  const found=known[code];
  if(found)return found[es?0:1];
  return error.startsWith("flow.")?(es?`Error del flujo (${error}).`:`Flow error (${error}).`):error;
}

const unfinished=(flow:Flow|null|undefined)=>!!flow&&["running","failed","interrupted"].includes(flow.status);

/** The department's flow state, read from the engine: polled every second while a flow is unfinished. `onChange`
 * runs when the flow changes (a new revision), so the chat can reload the messages the agents posted. */
export function useFlow(departmentId:string|null,onChange?:()=>void){
  const [order,setOrder]=useState<FlowOrderEntry[]>([]);
  const [flow,setFlow]=useState<Flow|null>(null);
  const [error,setError]=useState("");
  const [busy,setBusy]=useState(false);
  // Planning with the coordinator: its state comes with the flow's (one poll), and its own error is kept apart.
  const [coordinator,setCoordinator]=useState<CoordinatorState|null>(null);
  const [planError,setPlanError]=useState("");
  const coordinatorSeen=useRef("");
  const current=useRef(departmentId);current.current=departmentId;
  const seen=useRef("");
  const changed=useRef(onChange);changed.current=onChange;
  const apply=useCallback((next:Flow|null)=>{setFlow(next);const key=next?`${next.id}:${next.revision}`:"";if(key!==seen.current){const first=seen.current==="";seen.current=key;if(!first||next)changed.current?.()}},[]);
  const applyCoordinator=useCallback((next:CoordinatorState|null)=>{setCoordinator(next);const key=coordinatorKey(next);if(key!==coordinatorSeen.current){const first=coordinatorSeen.current==="";coordinatorSeen.current=key;if(!first&&next)changed.current?.()}},[]);
  const refresh=useCallback(async()=>{const id=current.current;if(!id)return;try{const state=await flowState(id);if(current.current===id){setOrder(state.order);apply(state.flow);applyCoordinator(state.coordinator??null)}}catch{/* engine restarting: keep what is shown */}},[apply,applyCoordinator]);
  useEffect(()=>{setOrder([]);setFlow(null);setCoordinator(null);seen.current="";coordinatorSeen.current="";setError("");setPlanError("");if(departmentId)void refresh()},[departmentId,refresh]);
  useDataChanged(()=>{void refresh()});
  const live=unfinished(flow);
  const planning=!!coordinator?.busy;
  useEffect(()=>{if(!departmentId)return;const timer=setInterval(()=>{if(backgroundPollAllowed())void refresh()},live||planning?1000:5000);return()=>clearInterval(timer)},[departmentId,live,planning,refresh]);
  async function run<T>(work:()=>Promise<T>):Promise<T|undefined>{setBusy(true);setError("");try{return await work()}catch(e){setError(e instanceof Error?e.message:String(e));return undefined}finally{setBusy(false)}}
  async function runPlan<T>(work:()=>Promise<T>):Promise<T|undefined>{setBusy(true);setPlanError("");try{return await work()}catch(e){setPlanError(e instanceof Error?e.message:String(e));return undefined}finally{setBusy(false)}}
  async function saveStages(stages:FlowStages){if(!current.current)return;const id=current.current;const before=order;
    const at:Record<string,[number,number]>={};let n=0;stages.filter(s=>s.length).forEach((s,k)=>s.forEach(agent=>{n+=1;at[agent]=[n,k+1]}));
    setOrder(order.map(e=>({...e,position:at[e.agentId]?.[0]??null,stage:at[e.agentId]?.[1]??null})).sort((a,b)=>(a.position??1e9)-(b.position??1e9)));
    await run(async()=>{try{const r=await setFlowStages(id,stages);if(current.current===id)setOrder(r.order)}catch(e){if(current.current===id)setOrder(before);throw e}})}
  return {departmentId,order,flow,error,setError,busy,unfinished:live,refresh,
    active:order.filter(e=>e.position!==null),
    /** The saved stages (agent ids of each stage, in order). */
    stages:stagesOf(order),
    runningAgent:flow&&flow.status==="running"?flow.steps.find(s=>s.status==="running"||s.status==="waitingApproval")?.agentId??null:null,
    /** Every agent working now (several in a parallel stage, also while another agent of the stage failed). */
    runningAgents:flow&&live?flow.steps.filter(s=>s.status==="running"||s.status==="waitingApproval").map(s=>s.agentId):[],
    /** Shows the new stages at once (badges and drag feel immediate) and puts back the engine's order if it refuses. */
    saveStages,
    /** A chain in this order (one agent per stage). */
    async saveOrder(agentIds:string[]){await saveStages(agentIds.map(id=>[id]))},
    /** Throws the engine's error (the chat shows it where the message was typed). */
    async start(body:{conversationId:string;text:string;references:string[];mode:"simulated"|"live";language:Language;separateFrom?:string[]}){if(!current.current)throw Error("flow.invalidRequest");const r=await startFlow({departmentId:current.current,...body});apply(r.flow);void refresh();return r.flow},
    /** Planning with the coordinator. `coordinator` is null until the engine answers. */
    coordinator,planError,setPlanError,
    /** A message without @mention goes to the coordinator (the engine answers at once; the reply and the plan arrive by polling). Throws the engine's error, like `start`. */
    async sendToCoordinator(body:{conversationId:string;text:string;references:string[];mode:"simulated"|"live";language:Language}){if(!current.current)throw Error("flow.invalidRequest");await planMessage({departmentId:current.current,...body});void refresh()},
    /** Gives the coordinator role to an agent of the department (null removes it). The caller reloads the agents. */
    async designateCoordinator(agentId:string|null):Promise<boolean>{const id=current.current;if(!id)return false;return (await runPlan(async()=>{await setCoordinatorRole(id,agentId);await refresh();return true}))??false},
    async setPlanning(enabled:boolean):Promise<boolean>{const id=current.current;if(!id)return false;return (await runPlan(async()=>{await setCoordinatorEnabled(id,enabled);await refresh();return true}))??false},
    /** Autonomous mode 2: the coordinator's draft starts without the user's click (per department, off by default). */
    /** The second switch: the coordinator may leave configuration proposals (per department, off by default, under the coordinator switch). */
    async setConfigWrites(enabled:boolean):Promise<boolean>{const id=current.current;if(!id)return false;return (await runPlan(async()=>{await setConfigWrites(id,enabled);await refresh();return true}))??false},
    async setAutoRun(enabled:boolean):Promise<boolean>{const id=current.current;if(!id)return false;return (await runPlan(async()=>{await setAutoRun(id,enabled);await refresh();return true}))??false},
    /** Approves the draft: the normal flow starts with one task per agent. */
    async approvePlan(planId:string,checkout?:import("./api").CheckoutRequest):Promise<boolean>{return (await runPlan(async()=>{const r=await approvePlan(planId,checkout);if(checkout)window.dispatchEvent(new Event("sheansuke-worktrees-changed"));apply(r.flow);await refresh();return true}))??false},
    async editPlan(planId:string,edits:PlanTaskEdit[],criteria?:PlanCriterionEdit[],specs?:PlanSpec[]):Promise<boolean>{return (await runPlan(async()=>{await editPlan(planId,edits,criteria,specs);await refresh();return true}))??false},
    async discardPlan(planId:string):Promise<boolean>{return (await runPlan(async()=>{await discardPlan(planId);await refresh();return true}))??false},
    /** Drops the request that waits for an answer (never starts anything). */
    async cancelBlocker(blockerId:string):Promise<boolean>{const id=current.current;if(!id)return false;return (await runPlan(async()=>{try{await cancelBlocker(id,blockerId)}finally{await refresh()}return true}))??false},
    /** position: one failed step of a parallel stage; without it, every failed step. */
    async command(kind:"stop"|"retry"|"skip"|"accept"|"cancelResume",position?:number){if(!flow)return;const id=flow.id;await run(async()=>{const r=await flowCommand(kind,id,position);apply(r.flow)});void refresh()},
  };
}
export type FlowState=ReturnType<typeof useFlow>;

function stepIcon(status:FlowStepStatus){return {pending:"○",running:"◐",waitingApproval:"🔐",done:"✓",failed:"✕",skipped:"↷",stopped:"■"}[status]}

/** Progress of the department's flow above the chat composer, with its actions. Finished flows can be closed.
 * Steps are grouped by stage: the agents of one stage share their number and work at the same time. */
export function FlowPanel({state,language,isDeletedAgent,closedId,onClose}:{state:FlowState;language:Language;
  /** The status dock owns which finished flow was closed; without them the panel remembers it itself. */
  closedId?:string|null;onClose?:(flowId:string)=>void;
  /** Phase E: steps of agents deleted later keep their name and provider and are labelled "deleted agent". */
  isDeletedAgent?:(id:string)=>boolean}){
  const c=copy[language];
  const {flow}=state;
  const [closedHere,setClosedHere]=useState<string|null>(null);
  const closed=closedId!==undefined?closedId:closedHere;
  const setClosed=(id:string)=>{setClosedHere(id);onClose?.(id)};
  const [details,setDetails]=useState(false);
  useEffect(()=>{setDetails(false)},[flow?.id]);
  if(!flow||(!state.unfinished&&closed===flow.id))return null;
  const done=flow.steps.filter(s=>s.status==="done").length;
  const failed=flow.steps.filter(s=>s.status==="failed");
  const working=flow.steps.filter(s=>s.status==="running"||s.status==="waitingApproval");
  const paused=flow.status==="failed"||flow.status==="interrupted";
  const groups=flowStages(flow);
  const stages=groups.length;
  const chainOnly=stages===flow.steps.length;
  return <section className={`flow-panel is-${flow.status}`} aria-label={c.flow} aria-live="polite">
    <div className="flow-panel-head panel-head"><strong>{c.title(done,flow.steps.length)}</strong><span className={`flow-badge is-${flow.status}`}>{c.flowStatus[flow.status]} · {flow.mode==="live"?c.live:c.simulated}</span></div>
    {!!working.length&&stages>1&&<small>{language==="es"?"Etapa":"Stage"} {stageOfStep(working[0])} / {stages} · {working.map(s=>s.agentName).join(" + ")}</small>}
    <ol className="flow-steps">{groups.map(group=>group.map((s,i)=><li key={s.position} className={`flow-step is-${s.status}${group.length>1?" is-parallel":""}${group.length>1&&i>0?" is-parallel-next":""}`} aria-current={s.status==="running"||s.status==="waitingApproval"?"step":undefined}>
      <span className="flow-step-number" aria-hidden="true">{stageOfStep(s)}</span>
      <span className="flow-step-name"><b>{s.agentName}</b> <small className={`provider-${providerKey(s)}`}>{s.runtime==="ollama"?providerLabel(s):(PROVIDERS[s.provider]??s.provider)}</small>{group.length>1&&<small className="flow-step-parallel"> · ‖ {c.parallelTag}</small>}{!chainOnly&&<span className="visually-hidden"> · {c.stageOf(stageOfStep(s),stages)}</span>}{isDeletedAgent?.(s.agentId)&&<small className="deleted-agent-tag"> · {language==="es"?"agente eliminado":"deleted agent"}</small>}
        {s.status==="done"&&s.error==="flow.noFiles"&&<small className="flow-step-nofiles" title={flowErrorText("flow.noFiles",language)}>⚠ {c.noFilesTag}</small>}{s.status==="done"&&s.summary&&<small className="flow-step-summary">{s.summary}</small>}</span>
      <span className="flow-step-status"><span aria-hidden="true">{stepIcon(s.status)}</span> {c.stepStatus[s.status]}</span>
    </li>))}</ol>
    {paused&&failed.map(f=><div key={f.position} className="flow-panel-error" role="alert">
      <p>{flow.status==="interrupted"?c.interruptedAt(f.position,f.agentName):c.failedAt(f.position,f.agentName)} {f.error&&f.error!=="flow.interrupted"&&<span>{flowErrorText(f.error,language)}</span>}</p>
      {f.error==="flow.noFiles"&&<span className="flow-panel-step-actions"><button type="button" className="compact" disabled={state.busy} onClick={()=>void state.command("accept",f.position)}>{c.acceptOne(f.agentName)}</button></span>}
      {failed.length>1&&<span className="flow-panel-step-actions"><button type="button" className="compact" disabled={state.busy} onClick={()=>void state.command("retry",f.position)}>{c.retryOne(f.agentName)}</button><button type="button" className="alt compact" disabled={state.busy} onClick={()=>void state.command("skip",f.position)}>{c.skipOne(f.agentName)}</button></span>}
    </div>)}
    {flow.consolidation&&<div className={`flow-panel-consolidation is-${flow.consolidation.status}`} role={flow.consolidation.status==="failed"?"alert":"status"}>
      <b>{flow.consolidation.coordinatorName}</b>{" · "}
      {flow.consolidation.status==="pending"?c.consolidationPending(flow.consolidation.coordinatorName):flow.consolidation.status==="running"?c.consolidating(flow.consolidation.coordinatorName):flow.consolidation.status==="done"?c.consolidationDone:flow.consolidation.status==="failed"?c.consolidationFailed(flow.consolidation.coordinatorName):c.consolidationSkipped}
      {flow.consolidation.status==="failed"&&<span className="flow-panel-step-actions"><button type="button" className="compact" disabled={state.busy} onClick={()=>void state.command("retry")}>{c.retry}</button><button type="button" className="alt compact" disabled={state.busy} onClick={()=>void state.command("skip")}>{c.skip}</button></span>}
    </div>}
    {paused&&working.length>0&&<small className="flow-panel-working">{c.stillWorking(working.map(s=>s.agentName).join(", "))}</small>}
    {details&&<div className="flow-panel-details">
      <p><small>{c.request}</small><br/>{flow.request}</p>
      {flow.steps.filter(s=>s.attempts>0||s.error||s.steering).map(s=><p key={s.position}><b>{s.position}. {s.agentName}</b>{!chainOnly&&<> · {c.stageOf(stageOfStep(s),stages)}</>} · {c.attempts(s.attempts)} · {c.model}: {s.snapshot?.model??c.defaultModel}{s.summary&&<><br/><small>{s.summary}</small></>}{s.error&&<><br/><code>{flowErrorText(s.error,language)}</code></>}{s.steering&&<><br/><small>{c.indications}:</small> {s.steering}</>}</p>)}
      {paused&&<small>{c.skipHint}</small>}
    </div>}
    {flow.autoResume&&<AutoResumeNotice state={state} flow={flow} language={language}/>}
    {state.error&&<small role="alert" className="error">{flowErrorText(state.error,language)}</small>}
    <div className="flow-panel-actions">
      {flow.status==="running"&&<button type="button" className="compact danger" disabled={state.busy} onClick={()=>void state.command("stop")}>{c.stop}</button>}
      {paused&&<><button type="button" className="compact" disabled={state.busy} onClick={()=>void state.command("retry")}>{failed.length>1?c.retryAll:c.retry}</button><button type="button" className="alt compact" disabled={state.busy} onClick={()=>void state.command("skip")}>{failed.length>1?c.skipAll:c.skip}</button><button type="button" className="alt compact danger" disabled={state.busy} onClick={()=>void state.command("stop")}>{c.stopAll}</button></>}
      <button type="button" className="alt compact" aria-expanded={details} onClick={()=>setDetails(!details)}>{details?c.hideDetails:c.details}</button>
      {!state.unfinished&&<button type="button" className="alt compact" onClick={()=>setClosed(flow.id)}>{c.close}</button>}
    </div>
  </section>;
}

/** The flow was interrupted by the app closing and continues by itself after a short count: Cancel keeps it paused (Retry, Pass on and Stop stay available). */
function AutoResumeNotice({state,flow,language}:{state:FlowState;flow:Flow;language:Language}){
  const c=copy[language];
  const at=flow.autoResume?.at??0;
  const [left,setLeft]=useState(()=>Math.max(0,Math.ceil((at-Date.now())/1000)));
  useEffect(()=>{const tick=()=>setLeft(Math.max(0,Math.ceil((at-Date.now())/1000)));tick();const id=window.setInterval(tick,500);return()=>window.clearInterval(id)},[at]);
  const held=(flow.autoResume?.held??[]).map(p=>flow.steps.find(s=>s.position===p)?.agentName).filter(Boolean).join(", ");
  return <div className="flow-panel-error" role="status"><p>{c.resumeIn(left)}{held&&<> {c.resumeHeld(held)}</>}</p>
    <span className="flow-panel-step-actions"><button type="button" className="alt compact" disabled={state.busy} onClick={()=>void state.command("cancelResume")}>{c.resumeCancel}</button></span></div>
}

/** Bubble over the desk of an agent whose step failed (instead of its thought bubble). Its buttons act on that step
 * only (in a parallel stage several agents can fail at once). */
export function FlowFailureBubble({state,agentId,language}:{state:FlowState;agentId:string;language:Language}){
  const c=copy[language];
  const flow=state.flow;
  if(!flow||!(flow.status==="failed"||flow.status==="interrupted"))return null;
  const step=flow.steps.find(s=>s.status==="failed"&&s.agentId===agentId);
  if(!step)return null;
  return <span className="thought file-approval-bubble flow-failure-bubble" role="group" aria-label={c.bubbleFailed}>
    <span>{c.bubbleFailed}</span>
    <span className="file-approval-bubble-op" title={step.error??""}>{step.error?flowErrorText(step.error,language):""}</span>
    <span className="file-approval-bubble-actions">{step.error==="flow.noFiles"&&<button type="button" disabled={state.busy} onClick={()=>void state.command("accept",step.position)}>{c.accept}</button>}<button type="button" disabled={state.busy} onClick={()=>void state.command("retry",step.position)}>{c.retry}</button><button type="button" className="alt" disabled={state.busy} onClick={()=>void state.command("skip",step.position)}>{c.skip}</button><button type="button" className="alt" disabled={state.busy} onClick={()=>void state.command("stop")}>{c.stopAll}</button></span>
  </span>;
}

const orderCopy={
  es:{handle:(name:string,n:number)=>`Etapa ${n}: ${name}. Arrastra a otra etapa o a un hueco, o usa las flechas arriba y abajo para moverlo`,moved:(name:string,n:number,shared:boolean)=>`${name} ahora está en la etapa ${n}${shared?" (a la vez con otros)":""}.`,
    activateAll:"Activar todos (de izquierda a derecha)",lockedTitle:"Hay un flujo en curso",lockedBody:"La activación y el orden se desbloquean cuando termine o lo detengas (también si está detenido por un fallo).",
    dragHint:"Arrastra un agente (asa ⠿) sobre otra etapa para que trabajen a la vez, o a un hueco para darle su propia etapa. Con el teclado: enfoca el asa y usa ↑ ↓. Activar añade al agente como última etapa.",
    stage:(n:number)=>`Etapa ${n}`,parallel:(k:number)=>`${k} a la vez`,newStage:"Soltar aquí: etapa nueva",
    shortcuts:"Atajos",chain:"Cadena",chainHint:"Uno detrás de otro, en el orden actual",allAtOnce:"Todos a la vez",allAtOnceHint:"Todos los activos en una sola etapa",
    earlier:(name:string)=>`Mover antes: ${name}`,later:(name:string)=>`Mover después: ${name}`},
  en:{handle:(name:string,n:number)=>`Stage ${n}: ${name}. Drag onto another stage or a gap, or use the up and down arrows to move it`,moved:(name:string,n:number,shared:boolean)=>`${name} is now in stage ${n}${shared?" (at the same time as others)":""}.`,
    activateAll:"Activate all (left to right)",lockedTitle:"A flow is running",lockedBody:"Activation and order unlock when it ends or you stop it (also while it is stopped by a failure).",
    dragHint:"Drag an agent (⠿ handle) onto another stage so they work at the same time, or onto a gap to give it its own stage. With the keyboard: focus the handle and use ↑ ↓. Activating adds the agent as the last stage.",
    stage:(n:number)=>`Stage ${n}`,parallel:(k:number)=>`${k} at once`,newStage:"Drop here: new stage",
    shortcuts:"Shortcuts",chain:"Chain",chainHint:"One after another, in the current order",allAtOnce:"All at once",allAtOnceHint:"Every active agent in a single stage",
    earlier:(name:string)=>`Move earlier: ${name}`,later:(name:string)=>`Move later: ${name}`},
};

/** Active agents in stages, with drag-and-drop between stages and gaps, keyboard, ↑↓ and the "Chain" / "All at once"
 * shortcuts (inside Configure and in Settings). sceneOrder: the agents left to right in the scene, for "activate all". */
export function FlowOrder({state,language,disabled,sceneOrder}:{state:FlowState;language:Language;disabled?:boolean;sceneOrder?:string[]}){
  const c=copy[language];const o=orderCopy[language];
  const stages=state.stages;
  const entry=(id:string)=>state.order.find(e=>e.agentId===id);
  const inactive=state.order.filter(e=>e.position===null);
  const activeCount=flatten(stages).length;
  const locked=state.unfinished||!!disabled;
  const [dragging,setDragging]=useState<string|null>(null);
  const [over,setOver]=useState<string|null>(null);
  const [announce,setAnnounce]=useState("");
  const refocus=useRef<string|null>(null);
  const list=useRef<HTMLOListElement>(null);
  useEffect(()=>{if(refocus.current){const id=refocus.current;refocus.current=null;list.current?.querySelector<HTMLButtonElement>(`[data-flow-handle="${CSS.escape(id)}"]`)?.focus()}});
  const blocked=locked||state.busy;
  const save=(next:FlowStages,moved?:string,keepFocus?:boolean)=>{
    if(sameStages(next,stages))return;
    if(moved){const i=stageIndexOf(next,moved);setAnnounce(o.moved(entry(moved)?.name??"",i+1,(next[i]?.length??0)>1));if(keepFocus)refocus.current=moved}else setAnnounce("");
    void state.saveStages(next)};
  const dropOn=(target:string)=>{const id=dragging;setDragging(null);setOver(null);if(!id||blocked)return;
    if(target.startsWith("stage:"))save(joinStage(stages,id,Number(target.slice(6))),id);else save(newStageAt(stages,id,Number(target.slice(4))),id)};
  const zone=(key:string)=>({
    onDragOver:(ev:React.DragEvent)=>{if(!dragging||blocked)return;ev.preventDefault();ev.dataTransfer.dropEffect="move";if(over!==key)setOver(key)},
    onDrop:(ev:React.DragEvent)=>{ev.preventDefault();ev.stopPropagation();dropOn(key)},
  });
  const gap=(i:number)=><li key={`gap-${i}`} className={"flow-stage-gap"+(dragging?" is-visible":"")+(over===`gap:${i}`?" is-drop-target":"")} aria-hidden="true" {...zone(`gap:${i}`)}>{dragging&&<span>{o.newStage}</span>}</li>;
  return <section className={"flow-order"+(state.unfinished?" is-locked":"")} aria-labelledby="flow-order-title">
    <div className="space-folders-heading"><strong id="flow-order-title">{c.order}</strong><small>{c.orderHint}</small></div>
    {state.unfinished&&<p className="flow-order-locked" role="status"><span aria-hidden="true">🔒</span> <b>{o.lockedTitle}.</b> {o.lockedBody}</p>}
    {state.order.length===0?<small>{c.noAgents}</small>:<>
      <small className="flow-order-label">{c.active}</small>
      {activeCount===0&&<small>{c.none}</small>}
      {activeCount>1&&<div className="flow-order-shortcuts" role="group" aria-label={o.shortcuts}>
        <button type="button" className="alt compact" disabled={blocked||sameStages(chain(stages),stages)} title={o.chainHint} onClick={()=>{rememberCustom(state.departmentId,stages);save(chain(stages))}}><span aria-hidden="true">1→2→3</span> {o.chain}</button>
        <button type="button" className="alt compact" disabled={blocked||sameStages(allAtOnce(stages),stages)} title={o.allAtOnceHint} onClick={()=>{rememberCustom(state.departmentId,stages);save(allAtOnce(stages))}}><span aria-hidden="true">‖</span> {o.allAtOnce}</button>
      </div>}
      {activeCount>1&&!locked&&<small className="flow-order-hint">{o.dragHint}</small>}
      <ol ref={list} className={"flow-stages"+(dragging?" is-dragging":"")} onDragLeave={e=>{if(!e.currentTarget.contains(e.relatedTarget as Node))setOver(null)}}>
        {stages.flatMap((stage,i)=>[gap(i),<li key={`stage-${stage[0]}`} className={"flow-stage"+(stage.length>1?" is-parallel":"")+(over===`stage:${i}`?" is-drop-target":"")} aria-label={o.stage(i+1)+(stage.length>1?` · ${o.parallel(stage.length)}`:"")} {...zone(`stage:${i}`)}>
          <div className="flow-stage-head" aria-hidden="true"><span className="flow-order-number">{i+1}</span><b>{o.stage(i+1)}</b>{stage.length>1&&<small>‖ {o.parallel(stage.length)}</small>}</div>
          <ul className="flow-order-list">{stage.map(id=>{const e=entry(id);if(!e)return null;return <li key={id}
            className={"flow-order-row is-active"+(dragging===id?" is-dragging":"")}
            draggable={!blocked} onDragStart={ev=>{setDragging(id);ev.dataTransfer.effectAllowed="move";ev.dataTransfer.setData("text/plain",id)}}
            onDragEnd={()=>{setDragging(null);setOver(null)}}>
            <button type="button" className="flow-order-handle" data-flow-handle={id} aria-disabled={blocked||undefined} aria-label={o.handle(e.name,i+1)} title={blocked&&state.unfinished?o.lockedTitle:o.handle(e.name,i+1)}
              onKeyDown={ev=>{if(blocked)return;if(ev.key==="ArrowUp"){ev.preventDefault();save(moveAgent(stages,id,-1),id,true)}else if(ev.key==="ArrowDown"){ev.preventDefault();save(moveAgent(stages,id,1),id,true)}else if(ev.key==="Home"){ev.preventDefault();save(newStageAt(stages,id,0),id,true)}else if(ev.key==="End"){ev.preventDefault();save(newStageAt(stages,id,stages.length),id,true)}}}><span aria-hidden="true">⠿</span></button>
            <span className="flow-order-name"><b>{e.name}</b> <small>{e.runtime==="ollama"?providerLabel(e):(PROVIDERS[e.provider]??e.provider)}</small></span>
            <span className="flow-order-actions">
              <button type="button" className="alt compact" disabled={blocked||sameStages(moveAgent(stages,id,-1),stages)} aria-label={o.earlier(e.name)} title={o.earlier(e.name)} onClick={()=>save(moveAgent(stages,id,-1),id)}>↑</button>
              <button type="button" className="alt compact" disabled={blocked||sameStages(moveAgent(stages,id,1),stages)} aria-label={o.later(e.name)} title={o.later(e.name)} onClick={()=>save(moveAgent(stages,id,1),id)}>↓</button>
              <button type="button" className="alt compact" disabled={blocked} aria-label={`${c.remove}: ${e.name}`} onClick={()=>save(deactivateStage(stages,id))}>{c.remove}</button>
            </span>
          </li>})}</ul>
        </li>]).concat(stages.length?[gap(stages.length)]:[])}
      </ol>
      {inactive.length>0&&<><small className="flow-order-label">{c.inactive}</small>
      <ul className="flow-order-list">{inactive.map(e=><li key={e.agentId} className="flow-order-row is-inactive">
        <span className="flow-order-handle is-empty" aria-hidden="true"/>
        <span className="flow-order-name"><b>{e.name}</b> <small>{e.runtime==="ollama"?providerLabel(e):(PROVIDERS[e.provider]??e.provider)}</small></span>
        <span className="flow-order-actions"><button type="button" className="compact" disabled={blocked} aria-label={`${c.activate}: ${e.name}`} onClick={()=>save(activateStage(stages,e.agentId))}>{c.activate}</button></span>
      </li>)}</ul>
      {inactive.length>1&&sceneOrder&&<button type="button" className="alt compact flow-order-all" disabled={blocked} onClick={()=>save(sceneOrder.filter(id=>inactive.some(e=>e.agentId===id)).reduce((acc,id)=>activateStage(acc,id),stages))}>{o.activateAll}</button>}</>}
    </>}
    <span className="visually-hidden" role="status" aria-live="polite">{announce}</span>
    {state.busy&&<small>{c.saving}</small>}
    {state.error&&<small role="alert" className="error">{flowErrorText(state.error,language)}</small>}
  </section>;
}

/** FlowOrder for any department (Settings lists every department, not only the one in the scene). */
export function FlowOrderFor({departmentId,language,disabled}:{departmentId:string;language:Language;disabled?:boolean}){
  const state=useFlow(departmentId);
  return <FlowOrder state={state} language={language} disabled={disabled}/>;
}

/** Discreet line under the composer: who a message without @mention goes to ("ana → beto + caro → dani"). */
export function FlowHint({state,language,coordinatorName}:{state:FlowState;language:Language;
  /** Name of the department's coordinator (a message without @ goes to it while planning is on). */
  coordinatorName?:string}){
  const c=copy[language];
  const flow=state.flow;
  const nameOf=(id:string)=>state.order.find(e=>e.agentId===id)?.name??"?";
  let text:string;
  if(flow&&flow.status==="running")text=c.hintBusy;
  else if(flow&&(flow.status==="failed"||flow.status==="interrupted"))text=c.hintPaused;
  else if(state.coordinator?.enabled&&state.coordinator.agentId)text=state.coordinator.busy?c.hintPlanning:state.coordinator.blockers?.length?c.hintQuestion:state.coordinator.plan?.status==="draft"?c.hintDraft:c.hintCoordinator(coordinatorName??"…");
  else if(state.coordinator?.blockers?.length)text=c.hintChoose;
  else if(state.active.length===0)text=c.hintNone;
  else if(state.active.length===1)text=c.hintSolo(state.active[0].name);
  else if(state.stages.length===1)text=c.hintAllAtOnce(state.stages[0].map(nameOf).join(" + "));
  else text=c.hintFlow(stagesText(state.stages,nameOf));
  return <small className="flow-hint" aria-live="polite">⇢ {text}</small>;
}

/** The "#" references written in a text that exist in the department (files and folders), checked by the engine. */
export function useFoundReferences(text:string,departmentId:string):transport.ReferenceCheck[]{
  const refs=findReferences(text).slice(0,10);
  const key=refs.join("\n");
  const [found,setFound]=useState<transport.ReferenceCheck[]>([]);
  useEffect(()=>{let alive=true;setFound([]);if(!refs.length||!departmentId)return;transport.checkReferences(departmentId,refs).then(list=>{if(alive)setFound(list.filter(r=>r.status==="file"||r.status==="dir"))}).catch(()=>{});return()=>{alive=false}},[key,departmentId]);
  return found;
}

/** Under an agent's reply: the "#" references it wrote that exist in the department, with a button that shows each
 * one in the system file browser (a file is selected in its folder, never opened or run). */
export function ReplyReferences({text,departmentId,language}:{text:string;departmentId:string;language:Language}){
  const c=copy[language];
  const found=useFoundReferences(text,departmentId);
  const [problem,setProblem]=useState("");
  if(!found.length)return null;
  return <div className="reply-references" role="group" aria-label={c.refsTitle}>
    {found.map(r=><button key={r.ref} type="button" className="alt compact reply-reference" title={r.path} onClick={()=>{setProblem("");openReference(departmentId,r.ref).catch(e=>setProblem(flowErrorText(e instanceof Error?e.message:String(e),language)||c.openFailed))}}><span aria-hidden="true">{r.status==="dir"?"📁":"📄"}</span> {r.ref} <small>· {c.openRef}</small></button>)}
    {problem&&<small role="alert" className="error">{problem}</small>}
  </div>;
}

export type {Flow,FlowStep};
