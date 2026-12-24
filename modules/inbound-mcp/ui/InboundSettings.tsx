import React,{useEffect,useRef,useState} from "react";
import type {DepartmentInfo,Language} from "../../../web/types";
import {simulationAvailable} from "../../../web/simulation";
import {departmentDisplayName} from "../../../web/i18n";
import {createInboundToken,inboundOverview,setInboundTokenConfig,setInboundTokenAuto,setInboundTokenBacklog,testInbound,revokeInboundToken,rotateInboundToken,setInboundEnabled,setInboundPort} from "./api";
import {inboundErrorText} from "./errors";
import {CONFIG_TOOLS,COOLDOWN_CHOICES,MCP_TOOLS,cooldownLabel,errorCode,parsePort,timeLabel,tokenReach} from "./logic";
import type {InboundConfig,InboundLimits,InboundMode,InboundOverview,InboundScope,InboundSecret,InboundToken} from "./types";
import {inboundChanged} from "./useInbound";
import {ClientConfigs} from "./ClientConfigs";
import {TokenBacklog,backlogBadge} from "./TokenBacklog";
import type {BacklogAccess,BacklogLevel} from "./TokenBacklog";

const copy={
  es:{
    autoLabel:"Aceptar automáticamente lo que envíe esta herramienta",autoOn:"activado",autoOff:"apagado",
    autoHint:"Apagado por defecto. Con esto, sus tareas y cambios propuestos se aceptan al llegar, sin que pulses Aceptar o Aplicar.",
    autoBadge:"⚡ Auto",autoBadgeTitle:(mode:string)=>`Esta herramienta se acepta sola (${mode})`,
    autoWarnTitle:(name:string)=>`¿Aceptar solo lo que envíe «${name}»?`,
    autoWarn:"Esta herramienta podrá cambiar las instrucciones, habilidades y el flujo de tus agentes, y empezar a planificar, sin preguntarte. Tus reglas de archivos siguen valiendo: todo lo que esté fuera de las carpetas del departamento y todo borrado seguirá pidiéndote confirmación. Quien tenga este token puede hacerlo, así que mantenlo privado.",
    autoRules:"Una tarea automática a la vez por departamento (las demás esperan en la bandeja, en orden). Lo que falle se queda visible con su motivo y no se reintenta solo. Apagar el modo no toca lo que ya esperaba.",
    autoModeLabel:"Cuando acepte una tarea, usar",autoSimulated:"Simulado (sin gastar tu cuota)",autoLive:"Real (usa tu cuota de Claude/Codex)",
    autoYes:"Sí, aceptar automáticamente",autoTurnOff:"Apagar",
    title:"Dejar que otras herramientas se conecten",
    intro:"Un servidor MCP local para que Codex, Claude Code u otro programa de este equipo hable con el coordinador de un departamento: puede leer el estado y el plan, y dejar peticiones en la bandeja de Tareas. Nada empieza hasta que tú aceptas la petición, y el plan del coordinador sigue necesitando tu aprobación.",
    switchLabel:"Permitir que otras herramientas se conecten",
    off:"Apagado. Nadie puede conectarse.",on:(url:string)=>`Encendido: escucha solo en este equipo, en ${url}`,
    starting:"Encendido, pero el servidor no está en marcha.",
    rules:["Solo este equipo (127.0.0.1): ninguna otra máquina ni página web puede llamar.","Cada llave pertenece a UN departamento, salvo que tú crees a propósito una llave de «todos los departamentos». Se puede revocar. Se muestra una sola vez; la app guarda solo su huella.","Solo se aceptan peticiones si el coordinador del departamento está encendido.","Los textos que llegan son de otra herramienta, no tuyos: los ves en la bandeja y decides."],
    port:"Puerto",portHint:"Fijo, para que las herramientas guarden la dirección. Si está ocupado, la app lo dice.",savePort:"Guardar puerto",
    tokens:"Llaves",noTokens:"Todavía no hay llaves.",revoked:"revocada",lastUsed:(t:string)=>t?`último uso ${t}`:"sin usar todavía",created:(t:string)=>`creada ${t}`,
    revoke:"Revocar",rotate:"Renovar",revokeQuestion:(n:string)=>`¿Revocar la llave «${n}»? Deja de funcionar al instante. Las peticiones que ya dejó siguen en la bandeja.`,
    rotateQuestion:(n:string)=>`¿Renovar la llave «${n}»? La actual deja de funcionar y se crea otra igual (mismo nombre y departamento).`,confirmRevoke:"Revocar",confirmRotate:"Renovar",cancel:"Cancelar",
    create:"Crear llave",name:"Nombre de la herramienta",nameHint:"Por ejemplo codex-portatil. Aparece en la bandeja y en el chat cuando aceptas.",department:"Departamento",createButton:"Crear llave",
    secretTitle:(n:string)=>`Llave «${n}» creada`,secretWarn:"Cópiala ahora: no se vuelve a mostrar. Si la pierdes, renuévala.",secretKeep:"Una llave es un secreto: quien la tenga puede dejar peticiones en la bandeja de ese departamento. No la pegues en chats ni la subas a repositorios. Puedes revocarla cuando quieras.",
    url:"Dirección",secret:"Llave",copy:"Copiar",copied:"Copiado",done:"Ya la copié",
    connect:"Cómo conectar una herramienta",examples:"Ejemplos de conexión",examplesNote:"La sintaxis sale de la ayuda de «mcp add» de cada herramienta; no se probó de punta a punta con todas las versiones.",
    claude:"Claude Code",codexWindows:"Codex (Windows PowerShell)",codexUnix:"Codex (macOS / Linux)",json:"JSON genérico",testWindows:"Probar desde PowerShell",testUnix:"Probar desde macOS / Linux",
    needs:"Para que funcione: esta app debe estar abierta con el interruptor encendido. Codex lee la llave de una variable de entorno del proceso que lo lanza: guárdala (setx o tu perfil), abre una terminal nueva y reinicia Codex. Si Codex corre en un entorno aislado, puede que no llegue a 127.0.0.1.",
    test:"Probar la conexión",testing:"Probando…",testOk:(ms:number)=>`El puerto responde (${ms} ms).`,testDown:"Nadie escucha en ese puerto: enciende el interruptor y revisa el puerto.",
    toolsTitle:"Qué herramientas ofrece este servidor",toolsCols:["Herramienta","Tipo","Qué puede hacer","Qué no puede hacer"],kindRead:"Lectura",kindWrite:"Escritura",
    toolInfo:{
      get_app_context:["Describe la app, el alcance de esta llave y cómo preparar una migración.","No lee el entorno de origen ni cambia la configuración."],
      list_departments:["Lista los departamentos a los que esta llave puede enviar (solo id y nombre). Una llave de un departamento ve solo el suyo.","No muestra nada más de los departamentos ni los de otras llaves."],
      submit_task:["Deja una petición PENDIENTE en la bandeja del departamento elegido. Es lo único que escribe.","No ejecuta nada: no empieza hasta que tú la aceptas en la app y apruebas el plan del coordinador."],
      list_tasks:["Lista el estado de las tareas del departamento de la llave y las peticiones que esa misma llave dejó en la bandeja. Una llave de todos los departamentos lista solo sus propias peticiones.","No lee chats, salidas de los agentes ni archivos."],
      get_task_status:["Estado de una tarea del departamento o de una petición propia: pasos, resumen y error que reportaron los agentes, y las rutas de los archivos que cambiaron.","No lee el contenido de tus archivos ni tus chats; no reintenta ni detiene nada."],
      get_plan:["El plan de una tarea y su archivo plan.md tal como lo escribió la app.","No lo puede editar (cambiarlo no tiene efecto) ni aprobarlo."],
      get_office_status:["Un resumen corto de la oficina: coordinador, agentes (configurados y, solo si la app lo confirma, ejecutándose o esperando aprobación), tareas en curso, pausadas o esperando tu decisión, y lo que espera tu respuesta.","Solo lee. Los agentes necesitan acceso a la configuración; una llave de todos los departamentos ve solo lo que ella misma pidió."],
      get_office_events:["Qué cambió desde la última consulta de la herramienta, con un cursor: peticiones propias, planes, flujos, aprobaciones pendientes y cambios de configuración. Solo identidades, tipos y horas, sin texto de tus tareas.","Es una consulta, no una suscripción: la app no avisa a la herramienta. Conserva los últimos 5.000 eventos o 30 días."],
    } as Record<string,[string,string]>,
    toolsNever:"Ninguna herramienta puede ejecutar un agente, aprobar un plan, detener o reintentar una tarea, leer tus archivos, leer tus chats ni las salidas de los agentes, ni editar nada. Nada se ejecuta hasta que aceptas la petición en la bandeja y apruebas el plan.",
    configLabel:"Acceso a agentes y departamentos",configNone:"Solo tareas",configRead:"Leer agentes, instrucciones y orden del flujo",configWrite:"Leer, crear agentes/departamentos vacíos y proponer cambios",
    configWarn:"Atención: con «escribir», la herramienta crea departamentos y agentes VACÍOS al instante (sin instrucciones, sin skills, fuera del flujo). Instrucciones, skills, orden del flujo y mover agentes solo son propuestas: nada cambia hasta que pulses Aplicar en Tareas. Nunca puede tocar carpetas, aprobaciones, MCPs, borrar ni elegir modelos.",
    cooldown:"Enfriamiento entre creaciones",burstDepartments:"Departamentos seguidos",burstAgents:"Agentes seguidos",
    callsPerMin:"Llamadas por minuto (0 = sin límite)",maxProposals:"Propuestas pendientes (0 = sin límite)",
    limitsHint:"Todos los límites vienen apagados: sin enfriamiento no hay espera ni lotes. Si los activas, tras gastar el lote la herramienta espera el enfriamiento antes de crear más. Aun apagados, la app mantiene techos fijos solo contra bucles: 300 llamadas por minuto y 500 propuestas pendientes por llave, y 100 agentes por departamento y 100 departamentos creados así.",
    saveConfig:"Guardar acceso",configBadge:{none:"solo tareas",read:"lee configuración",write:"lee y propone"} as Record<string,string>,custom:"Otro",
    configToolInfo:{
      list_agents:["Lista los agentes de un departamento: id, nombre, proveedor, modelo, flujo y cuánto miden sus instrucciones.","No muestra carpetas ni archivos."],
      get_agent:["Un agente con el texto de sus instrucciones.","No lee chats ni archivos."],
      get_flow:["Etapas del flujo, agentes inactivos y si hay un flujo en marcha.","No lo cambia."],
      get_coordinator:["Quién es el coordinador, si la planificación está encendida y quién podría serlo.","No lo cambia."],
      get_proposal_status:["Estado de una propuesta de esta misma llave.","No ve las de otras llaves."],
      list_models:["Los modelos de un proveedor y el nivel de razonamiento que ofrece cada uno, según el cliente oficial y marcados con tu selección en Ajustes.","Solo lee. No inventa modelos: si el cliente no responde, lo dice."],
      create_department:["Crea un departamento VACÍO al instante (solo llaves de todos los departamentos). Limitado por enfriamiento y lote.","Sin carpetas extra, agentes, instrucciones ni skills."],
      create_agent:["Crea un agente VACÍO al instante, fuera del flujo, con el modelo y nivel que pida (opcionales). Limitado por enfriamiento y lote.","Sin instrucciones ni skills; el proveedor debe estar activado y el modelo y nivel deben ser compatibles: nunca se sustituyen."],
      propose_set_agent_model:["Propone el modelo y el nivel de razonamiento de un agente que ya existe.","No cambia nada hasta Aplicar; se rechaza si el agente está trabajando."],
      propose_set_instructions:["Propone nuevas instrucciones para un agente.","No cambia nada hasta que pulses Aplicar."],
      propose_add_skill:["Propone una skill (solo un SKILL.md) para un agente o para el departamento.","Sin archivos ni scripts; no cambia nada hasta Aplicar."],
      propose_set_flow:["Propone el orden y las etapas del flujo.","No cambia nada hasta Aplicar; falla si hay un flujo en marcha."],
      propose_set_coordinator:["Propone quién es el coordinador del departamento y si planifica.","No cambia nada hasta Aplicar; falla si hay un flujo en marcha."],
      propose_move_agent:["Propone mover un agente a otro departamento (solo llaves de todos los departamentos).","No cambia nada hasta Aplicar."],
    } as Record<string,[string,string]>,
    scopeLabel:"Alcance de la llave",scopeOne:"Un departamento",scopeAll:"Todos los departamentos",
    scopeAllWarn:"Atención: esta llave puede ver los nombres de todos tus departamentos y elegir a cuál enviar una petición. Sigue sin poder ejecutar nada: cada petición espera en la bandeja de ese departamento hasta que tú la aceptes. Créala solo para herramientas en las que confíes.",
    allBadge:"Todos los departamentos",oneBadge:"Un departamento",scopeOneNote:"Solo puede enviar a este departamento y no ve los nombres de los demás.",scopeAllNote:"Puede ver todos los departamentos y elegir a cuál enviar.",
    activity:"Actividad reciente",noActivity:"Sin actividad todavía.",outcome:{ok:"hecho",refused:"rechazada"} as Record<string,string>,
    loading:"Cargando…",loadFailed:"No se pudo leer el estado.",retry:"Reintentar",
  },
  en:{
    autoLabel:"Auto-accept what this tool sends",autoOn:"on",autoOff:"off",
    autoHint:"Off by default. With it, its tasks and proposed changes are accepted on arrival, without you pressing Accept or Apply.",
    autoBadge:"⚡ Auto",autoBadgeTitle:(mode:string)=>`This tool is accepted automatically (${mode})`,
    autoWarnTitle:(name:string)=>`Accept everything "${name}" sends by itself?`,
    autoWarn:"This tool will be able to change your agents' instructions, skills and flow, and start planning, without asking you. Your file rules still apply: anything outside the department's folders and every delete still asks. Anyone who holds this token can do this, so keep it private.",
    autoRules:"One automatic task at a time per department (the rest wait in the Inbox, in order). Anything that fails stays visible with its reason and is not retried by itself. Turning the mode off does not touch what was already waiting.",
    autoModeLabel:"When it accepts a task, use",autoSimulated:"Simulated (does not use your quota)",autoLive:"Live (uses your Claude/Codex quota)",
    autoYes:"Yes, accept automatically",autoTurnOff:"Turn off",
    title:"Let other tools connect",
    intro:"A local MCP server so Codex, Claude Code or another program on this computer can talk to a department's coordinator: it can read status and the plan, and leave requests in the Tasks Inbox. Nothing starts until you accept a request, and the coordinator's plan still needs your approval.",
    switchLabel:"Allow other tools to connect",
    off:"Off. Nobody can connect.",on:(url:string)=>`On: listening on this computer only, at ${url}`,
    starting:"On, but the server is not running.",
    rules:["This computer only (127.0.0.1): no other machine or web page can call it.","Each token belongs to ONE department unless you deliberately create an \"all departments\" token. It can be revoked. It is shown once; the app keeps only its fingerprint.","Requests are accepted only while the department's coordinator is on.","Text that arrives comes from another tool, not from you: you see it in the Inbox and decide."],
    port:"Port",portHint:"Fixed, so tools can keep the address. If it is busy, the app says so.",savePort:"Save port",
    tokens:"Tokens",noTokens:"No tokens yet.",revoked:"revoked",lastUsed:(t:string)=>t?`last used ${t}`:"not used yet",created:(t:string)=>`created ${t}`,
    revoke:"Revoke",rotate:"Rotate",revokeQuestion:(n:string)=>`Revoke the token “${n}”? It stops working at once. The requests it already left stay in the Inbox.`,
    rotateQuestion:(n:string)=>`Rotate the token “${n}”? The current one stops working and a new one is created (same name and department).`,confirmRevoke:"Revoke",confirmRotate:"Rotate",cancel:"Cancel",
    create:"Create a token",name:"Name of the tool",nameHint:"For example codex-laptop. It shows in the Inbox and in the chat when you accept.",department:"Department",createButton:"Create token",
    secretTitle:(n:string)=>`Token “${n}” created`,secretWarn:"Copy it now: it is not shown again. If you lose it, rotate it.",secretKeep:"A token is a secret: whoever holds it can leave requests in that department's Inbox. Do not paste it into chats or commit it to repositories. You can revoke it at any time.",
    url:"Address",secret:"Token",copy:"Copy",copied:"Copied",done:"I copied it",
    connect:"How to connect a tool",examples:"Connection examples",examplesNote:"The syntax comes from each tool's own “mcp add” help; it was not tested end to end with every version.",
    claude:"Claude Code",codexWindows:"Codex (Windows PowerShell)",codexUnix:"Codex (macOS / Linux)",json:"Generic JSON",testWindows:"Test from PowerShell",testUnix:"Test from macOS / Linux",
    needs:"For it to work: this app must be open with the switch on. Codex reads the token from an environment variable of the process that launches it: save it (setx or your profile), open a new terminal and restart Codex. If Codex runs in a sandbox, it may not reach 127.0.0.1.",
    test:"Test the connection",testing:"Testing…",testOk:(ms:number)=>`The port answers (${ms} ms).`,testDown:"Nothing is listening on that port: turn the switch on and check the port.",
    toolsTitle:"What tools this server offers",toolsCols:["Tool","Type","What it can do","What it cannot do"],kindRead:"Read",kindWrite:"Write",
    toolInfo:{
      get_app_context:["Describes the app, this token's scope, and how to prepare a migration.","It does not read the source environment or change configuration."],
      list_departments:["Lists the departments this token may submit to (id and name only). A one-department token sees only its own.","It shows nothing else about departments, and no department outside the token's reach."],
      submit_task:["Leaves a PENDING request in the Inbox of the chosen department. It is the only tool that writes.","It runs nothing: nothing starts until you accept it in the app and approve the coordinator's plan."],
      list_tasks:["Lists the status of the token's department's tasks and the requests this same token left in the Inbox. An all-departments token lists only its own requests.","It does not read chats, agent outputs or files."],
      get_task_status:["Status of a task of the department or of an own request: steps, the summary and error the agents reported, and the paths of the files they changed.","It does not read the contents of your files or your chats; it does not retry or stop anything."],
      get_plan:["The plan of a task and its plan.md as the app wrote it.","It cannot edit it (changing it has no effect) or approve it."],
      get_office_status:["A short summary of the office: coordinator, agents (configured and, only when the app can confirm it, running or waiting for approval), tasks running, paused or waiting for your decision, and what waits for your answer.","Read only. Agents need configuration access; an all-departments token sees only what it asked for itself."],
      get_office_events:["What changed since the tool's last query, with a cursor: its own requests, plans, flows, pending approvals and configuration changes. Identities, types and times only, with no text of your tasks.","It is a query, not a subscription: the app does not notify the tool. It keeps the latest 5,000 events or 30 days."],
    } as Record<string,[string,string]>,
    toolsNever:"No tool can run an agent, approve a plan, stop or retry a task, read your files, read your chats or agent outputs, or edit anything. Nothing runs until you accept the request in the Inbox and approve the plan.",
    configLabel:"Access to agents and departments",configNone:"Tasks only",configRead:"Read agents, instructions and the flow order",configWrite:"Read, create EMPTY agents/departments and propose changes",
    configWarn:"Heads up: with “write”, the tool creates EMPTY departments and agents at once (no instructions, no skills, out of the flow). Instructions, skills, flow order and moving agents are only proposals: nothing changes until you press Apply in Tasks. It can never touch folders, approvals, MCPs, delete things or choose models.",
    cooldown:"Cooldown between creations",burstDepartments:"Departments in a row",burstAgents:"Agents in a row",
    callsPerMin:"Calls per minute (0 = no limit)",maxProposals:"Pending proposals (0 = no limit)",
    limitsHint:"Every limit starts Off: with no cooldown there is no wait and no bursts. If you turn them on, once the burst is spent the tool waits the cooldown before creating more. Even when Off, the app keeps fixed ceilings only against loops: 300 calls a minute and 500 pending proposals per token, and 100 agents per department and 100 departments created this way.",
    saveConfig:"Save access",configBadge:{none:"tasks only",read:"reads configuration",write:"reads and proposes"} as Record<string,string>,custom:"Other",
    configToolInfo:{
      list_agents:["Lists a department's agents: id, name, provider, model, flow position and how long their instructions are.","It shows no folders or files."],
      get_agent:["One agent with the text of its instructions.","It reads no chats or files."],
      get_flow:["The flow's stages, inactive agents and whether a flow is running.","It does not change it."],
      get_coordinator:["Who the coordinator is, whether planning is on and who could be.","It does not change it."],
      get_proposal_status:["Status of a proposal made by this same token.","It cannot see other tokens' proposals."],
      list_models:["A provider's models and the thinking level each one offers, from the official client and marked with your selection in Settings.","Read only. It invents no models: if the client does not answer, it says so."],
      create_department:["Creates an EMPTY department at once (all-departments tokens only). Limited by cooldown and burst.","No extra folders, agents, instructions or skills."],
      create_agent:["Creates an EMPTY agent at once, out of the flow, with the model and level it asks for (optional). Limited by cooldown and burst.","No instructions or skills; the provider must be turned on and the model and level must be compatible: they are never replaced."],
      propose_set_agent_model:["Proposes the model and thinking level of an agent that already exists.","Nothing changes until Apply; it is refused while the agent is working."],
      propose_set_instructions:["Proposes new instructions for an agent.","Nothing changes until you press Apply."],
      propose_add_skill:["Proposes a skill (a SKILL.md only) for an agent or the department.","No files or scripts; nothing changes until Apply."],
      propose_set_flow:["Proposes the flow order and stages.","Nothing changes until Apply; it fails while a flow runs."],
      propose_set_coordinator:["Proposes who coordinates the department and whether it plans.","Nothing changes until Apply; it fails while a flow runs."],
      propose_move_agent:["Proposes moving an agent to another department (all-departments tokens only).","Nothing changes until Apply."],
    } as Record<string,[string,string]>,
    scopeLabel:"Token scope",scopeOne:"One department",scopeAll:"All departments",
    scopeAllWarn:"Heads up: this token can see the names of all your departments and choose which one to send a request to. It still cannot run anything: each request waits in that department's Inbox until you accept it. Create it only for tools you trust.",
    allBadge:"All departments",oneBadge:"One department",scopeOneNote:"It can only send to this department and does not see the others' names.",scopeAllNote:"It can see all departments and choose where to send.",
    activity:"Recent activity",noActivity:"No activity yet.",outcome:{ok:"done",refused:"refused"} as Record<string,string>,
    loading:"Loading…",loadFailed:"The state could not be read.",retry:"Retry",
  },
};

function CopyButton({text,c,label}:{text:string;c:typeof copy.es;label:string}){
  const [done,setDone]=useState(false);
  return <button type="button" className="alt compact" aria-label={`${c.copy}: ${label}`} onClick={()=>{void navigator.clipboard?.writeText(text).then(()=>{setDone(true);window.setTimeout(()=>setDone(false),1800)}).catch(()=>{})}}>{done?c.copied:c.copy}</button>;
}

/** The token text, once. It lives only in this component's state and leaves with it. */
function SecretCard({secret,c,language,onClose}:{secret:InboundSecret;c:typeof copy.es;language:Language;onClose:()=>void}){
  const heading=useRef<HTMLElement>(null);
  useEffect(()=>{heading.current?.focus()},[]);
  return <section className="ib-secret" aria-labelledby="ib-secret-title">
    <strong id="ib-secret-title" ref={heading} tabIndex={-1}>{c.secretTitle(secret.token.name)}</strong>
    <p className="mcp-warning" role="note">⚠ {c.secretWarn}</p>
    <small className="mcp-note">🔒 {c.secretKeep}</small>
    <div className="ib-field"><span>{c.url}</span><code>{secret.url}</code><CopyButton text={secret.url} c={c} label={c.url}/></div>
    <div className="ib-field"><span>{c.secret}</span><code className="ib-token">{secret.secret}</code><CopyButton text={secret.secret} c={c} label={c.secret}/></div>
    <ClientConfigs language={language} url={secret.url} secret={secret.secret} config={secret.token.config}/>
    <span className="inline-actions"><button type="button" onClick={onClose}>{c.done}</button></span>
  </section>;
}

/** What a token may do with agents and departments, and its creation limits. Used when creating a token and to change one later. */
function ConfigFields({c,language,idPrefix,config,limits,onConfig,onLimits}:{c:typeof copy.es;language:Language;idPrefix:string;config:InboundConfig;limits:InboundLimits;onConfig:(v:InboundConfig)=>void;onLimits:(l:InboundLimits)=>void}){
  const choices=COOLDOWN_CHOICES.includes(limits.cooldownSecs)?COOLDOWN_CHOICES:[...COOLDOWN_CHOICES,limits.cooldownSecs];
  const num=(v:string,keep:number)=>{const n=Math.round(Number(v));return Number.isFinite(n)?Math.min(500,Math.max(1,n)):keep};
  const rate=(v:string,keep:number,max:number)=>{const n=Math.round(Number(v));return v!==""&&Number.isFinite(n)?Math.min(max,Math.max(0,n)):keep};
  return <fieldset className="ib-scope"><legend>{c.configLabel}</legend>
    {(["none","read","write"] as const).map(v=><label key={v}><input type="radio" name={`${idPrefix}-config`} value={v} checked={config===v} onChange={()=>onConfig(v)}/> {v==="none"?c.configNone:v==="read"?c.configRead:c.configWrite}</label>)}
    <label htmlFor={`${idPrefix}-cpm`}>{c.callsPerMin}</label>
    <input id={`${idPrefix}-cpm`} type="number" min={0} max={300} value={limits.callsPerMin} onChange={e=>onLimits({...limits,callsPerMin:rate(e.target.value,limits.callsPerMin,300)})}/>
    {config==="write"&&<>
      <p className="mcp-warning" role="note">⚠ {c.configWarn}</p>
      <label htmlFor={`${idPrefix}-mp`}>{c.maxProposals}</label>
      <input id={`${idPrefix}-mp`} type="number" min={0} max={500} value={limits.maxProposals} onChange={e=>onLimits({...limits,maxProposals:rate(e.target.value,limits.maxProposals,500)})}/>
      <label htmlFor={`${idPrefix}-cd`}>{c.cooldown}</label>
      <select id={`${idPrefix}-cd`} value={limits.cooldownSecs} onChange={e=>onLimits({...limits,cooldownSecs:Number(e.target.value)})}>{choices.map(n=><option key={n} value={n}>{cooldownLabel(n,language)}{COOLDOWN_CHOICES.includes(n)?"":` (${c.custom})`}</option>)}</select>
      <label htmlFor={`${idPrefix}-bd`}>{c.burstDepartments}</label>
      <input id={`${idPrefix}-bd`} type="number" min={1} max={500} value={limits.burstDepartments} onChange={e=>onLimits({...limits,burstDepartments:num(e.target.value,limits.burstDepartments)})}/>
      <label htmlFor={`${idPrefix}-ba`}>{c.burstAgents}</label>
      <input id={`${idPrefix}-ba`} type="number" min={1} max={500} value={limits.burstAgents} onChange={e=>onLimits({...limits,burstAgents:num(e.target.value,limits.burstAgents)})}/>
    </>}
    <details className="ib-examples"><summary title={c.limitsHint}>{language==="es"?"Los límites de seguridad siguen activos · Ver detalles":"Safety limits still apply · View details"}</summary><small>{c.limitsHint}</small></details>
  </fieldset>;
}

/** Autonomous mode 1 for one token: off by default; turning it ON asks first, with the warning and the mode (simulated or live) it will use. */
function AutoAccept({token,c,busy,onSet}:{token:InboundToken;c:typeof copy.es;busy:boolean;onSet:(enabled:boolean,mode:InboundMode)=>void}){
  const [asking,setAsking]=useState(false);
  const [mode,setMode]=useState<InboundMode>(token.autoMode);
  const cancel=useRef<HTMLButtonElement>(null);
  useEffect(()=>{if(asking)cancel.current?.focus()},[asking]);
  const id=`ib-auto-${token.id}`;
  return <div className="ib-auto">
    <div className="settings-row"><label htmlFor={id}>{c.autoLabel}<small className="mcp-row-hint">{token.autoAccept?`${c.autoOn} · ${token.autoMode==="live"?c.autoLive:c.autoSimulated}`:c.autoHint}</small></label>
      <input id={id} className="theme-switch" type="checkbox" role="switch" checked={token.autoAccept} disabled={busy} onChange={e=>{if(e.target.checked)setAsking(true);else onSet(false,token.autoMode)}}/></div>
    {asking&&<div className="folder-confirm ib-auto-confirm" role="alertdialog" aria-labelledby={`${id}-q`}>
      <strong id={`${id}-q`}>{c.autoWarnTitle(token.name)}</strong>
      <p className="mcp-warning" role="note">⚠ {c.autoWarn}</p>
      <small>{c.autoRules}</small>
      {simulationAvailable&&<fieldset className="ib-scope"><legend>{c.autoModeLabel}</legend>
        <label><input type="radio" name={`${id}-mode`} checked={mode==="simulated"} onChange={()=>setMode("simulated")}/> {c.autoSimulated}</label>
        <label><input type="radio" name={`${id}-mode`} checked={mode==="live"} onChange={()=>setMode("live")}/> {c.autoLive}</label>
      </fieldset>}
      <span className="inline-actions"><button type="button" className="danger compact" disabled={busy} onClick={()=>{setAsking(false);onSet(true,simulationAvailable?mode:"live")}}>{c.autoYes}</button><button ref={cancel} type="button" className="alt compact" onClick={()=>setAsking(false)}>{c.cancel}</button></span>
    </div>}
  </div>;
}

function TokenRow({token,url,c,language,busy,backlog,onBacklog,onRevoke,onRotate,onConfig,onAuto}:{token:InboundToken;url:string;c:typeof copy.es;language:Language;busy:boolean;backlog:BacklogAccess|undefined;onBacklog:(level:BacklogLevel,mode:InboundMode)=>void;onRevoke:()=>void;onRotate:()=>void;onConfig:(config:InboundConfig,limits:InboundLimits)=>void;onAuto:(enabled:boolean,mode:InboundMode)=>void}){
  const [cfg,setCfg]=useState<InboundConfig>(token.config);
  const [lim,setLim]=useState<InboundLimits>({cooldownSecs:token.cooldownSecs,burstDepartments:token.burstDepartments,burstAgents:token.burstAgents,callsPerMin:token.callsPerMin,maxProposals:token.maxProposals});
  const changed=cfg!==token.config||lim.cooldownSecs!==token.cooldownSecs||lim.burstDepartments!==token.burstDepartments||lim.burstAgents!==token.burstAgents||lim.callsPerMin!==token.callsPerMin||lim.maxProposals!==token.maxProposals;
  const [asking,setAsking]=useState<""|"revoke"|"rotate">("");
  const cancel=useRef<HTMLButtonElement>(null);
  useEffect(()=>{if(asking)cancel.current?.focus()},[asking]);
  const revoked=token.revokedAt!==null;
  const reach=tokenReach(token);
  return <li className={"ib-token"+(revoked?" is-revoked":"")}>
    <div className="ib-token-head"><b>{token.name}</b><span className="mcp-badge" title={reach===null?c.scopeAllNote:c.scopeOneNote}>{reach===null?`🌐 ${c.allBadge}`:`${c.oneBadge}: ${reach}`}</span><span className="mcp-badge">{c.configBadge[token.config]??token.config}</span>{backlog&&backlog.level!=="none"&&<span className="mcp-badge">{backlogBadge(language,backlog)}</span>}{token.autoAccept&&!revoked&&<span className="mcp-badge is-auto" title={c.autoBadgeTitle(token.autoMode)}>{c.autoBadge}</span>}{revoked&&<span className="mcp-badge is-off">{c.revoked}</span>}</div>
    {!revoked&&<AutoAccept token={token} c={c} busy={busy} onSet={onAuto}/>}
    {!revoked&&<TokenBacklog key={`${token.id}-${backlog?.level??"none"}-${backlog?.mode??""}`} token={token} access={backlog} language={language} busy={busy} onSet={onBacklog}/>}
    {!revoked&&<details className="ib-examples"><summary>{c.configLabel}</summary><ConfigFields c={c} language={language} idPrefix={`ib-t-${token.id}`} config={cfg} limits={lim} onConfig={setCfg} onLimits={setLim}/><span className="inline-actions"><button type="button" className="compact" disabled={busy||!changed} onClick={()=>onConfig(cfg,lim)}>{c.saveConfig}</button></span></details>}
    {!revoked&&<details className="ib-examples"><summary>{c.connect}</summary><ClientConfigs language={language} url={url} secret={null} config={token.config}/></details>}
    <small>{revoked?c.created(timeLabel(token.createdAt,language)):`${c.created(timeLabel(token.createdAt,language))} · ${c.lastUsed(timeLabel(token.lastUsedAt,language))}`}</small>
    {!revoked&&(asking?<div className="folder-confirm" role="alertdialog" aria-labelledby={`ib-ask-${token.id}`}><p id={`ib-ask-${token.id}`}>{asking==="revoke"?c.revokeQuestion(token.name):c.rotateQuestion(token.name)}</p>
      <span className="inline-actions"><button type="button" className={asking==="revoke"?"danger compact":"compact"} disabled={busy} onClick={()=>{setAsking("");asking==="revoke"?onRevoke():onRotate()}}>{asking==="revoke"?c.confirmRevoke:c.confirmRotate}</button><button ref={cancel} type="button" className="alt compact" onClick={()=>setAsking("")}>{c.cancel}</button></span></div>
      :<span className="inline-actions"><button type="button" className="alt compact" disabled={busy} onClick={()=>setAsking("rotate")}>{c.rotate}</button><button type="button" className="alt compact" disabled={busy} onClick={()=>setAsking("revoke")}>{c.revoke}</button></span>)}
  </li>;
}

/** Settings > MCPs > "Let other tools connect": the switch, the port, the tokens and the recent activity of the inbound coordinator MCP. */
export function InboundSettings({language,departments}:{language:Language;departments:DepartmentInfo[]}){
  const c=copy[language];
  const [data,setData]=useState<InboundOverview|null>(null);
  const [loadFailed,setLoadFailed]=useState(false);
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState("");
  const [portText,setPortText]=useState("");
  const [name,setName]=useState("");
  const [department,setDepartment]=useState("");
  const [scope,setScope]=useState<InboundScope>("department");
  const [config,setConfig]=useState<InboundConfig>("none");
  const [limits,setLimits]=useState<InboundLimits>({cooldownSecs:0,burstDepartments:10,burstAgents:30,callsPerMin:0,maxProposals:0});
  const [secret,setSecret]=useState<InboundSecret|null>(null);
  const [probe,setProbe]=useState("");
  const alive=useRef(true);
  useEffect(()=>{alive.current=true;return()=>{alive.current=false}},[]);
  const apply=(next:InboundOverview)=>{if(!alive.current)return;setData(next);setPortText(String(next.port));inboundChanged()};
  const load=async()=>{setLoadFailed(false);try{apply(await inboundOverview())}catch{if(alive.current)setLoadFailed(true)}};
  useEffect(()=>{void load()},[]);
  useEffect(()=>{if(!department&&departments.length)setDepartment(departments[0].id)},[departments,department]);
  async function run<T>(task:()=>Promise<T>,then:(r:T)=>void){setBusy(true);setError("");try{then(await task())}catch(e){if(alive.current){setError(inboundErrorText(e,language));if(errorCode(e)==="inbound.portBusy")void inboundOverview().then(apply).catch(()=>{})}}finally{if(alive.current)setBusy(false)}}
  const port=parsePort(portText);
  const keyed=(token:InboundToken)=><TokenRow key={token.id} token={token} url={data?.url??""} c={c} language={language} busy={busy} backlog={data?.backlogAccess?.[token.id]} onBacklog={(level,mode)=>void run(()=>setInboundTokenBacklog(token.id,level,mode,language),apply)} onConfig={(config,limits)=>void run(()=>setInboundTokenConfig(token.id,config,limits),apply)} onAuto={(enabled,mode)=>void run(()=>setInboundTokenAuto(token.id,enabled,mode,language),apply)} onRevoke={()=>void run(()=>revokeInboundToken(token.id),apply)} onRotate={()=>void run(()=>rotateInboundToken(token.id),r=>{setSecret(r);void inboundOverview().then(apply).catch(()=>{})})}/>;
  return <section className="ib-settings" aria-labelledby="ib-title">
    <h3 id="ib-title">{c.title}</h3>
    <p className="mcp-intro">{c.intro}</p>
    {loadFailed?<p role="alert" className="error">{c.loadFailed} <button type="button" className="alt compact" onClick={()=>void load()}>{c.retry}</button></p>:!data?<p>{c.loading}</p>:<>
      <div className="settings-row"><label htmlFor="ib-switch">{c.switchLabel}<small className="mcp-row-hint" id="ib-status">{!data.enabled?c.off:data.running?c.on(data.url):c.starting}</small></label>
        <input id="ib-switch" data-tour="inbound-toggle" className="theme-switch" type="checkbox" role="switch" checked={data.enabled} disabled={busy} aria-describedby="ib-status" onChange={e=>void run(()=>setInboundEnabled(e.target.checked),apply)}/></div>
      {data.error&&<p className="error" role="alert">{inboundErrorText(data.error,language)}</p>}
      <details className="ib-examples"><summary title={c.rules.join("\n")}>{language==="es"?"Solo acceso local · Reglas de conexión":"Local access only · Connection rules"}</summary>
        <ul className="ib-rules">{c.rules.map(r=><li key={r}>{r}</li>)}</ul>
      </details>
      <form className="ib-port" onSubmit={e=>{e.preventDefault();if(port)void run(()=>setInboundPort(port),apply)}}>
        <label htmlFor="ib-port">{c.port}</label>
        <input id="ib-port" inputMode="numeric" value={portText} maxLength={5} aria-describedby="ib-port-hint" onChange={e=>setPortText(e.target.value)}/>
        <button type="submit" className="alt compact" disabled={busy||!port||port===data.port}>{c.savePort}</button>
        <small id="ib-port-hint">{c.portHint}</small>
      </form>
      <details className="ib-tools"><summary>{c.toolsTitle}</summary>
        <div className="ib-tools-scroll" role="region" aria-label={c.toolsTitle} tabIndex={0}>
        <table><thead><tr>{c.toolsCols.map(h=><th key={h} scope="col">{h}</th>)}</tr></thead>
          <tbody>{MCP_TOOLS.map(t=><tr key={t.name}><th scope="row"><code>{t.name}</code></th><td>{t.write?`✏️ ${c.kindWrite}`:`👁 ${c.kindRead}`}</td><td>{c.toolInfo[t.name][0]}</td><td>{c.toolInfo[t.name][1]}</td></tr>)}{CONFIG_TOOLS.map(t=><tr key={t.name}><th scope="row"><code>{t.name}</code></th><td>{t.write?`✏️ ${c.kindWrite}`:`👁 ${c.kindRead}`} · {t.level==="read"?c.configBadge.read:c.configBadge.write}</td><td>{c.configToolInfo[t.name][0]}</td><td>{c.configToolInfo[t.name][1]}</td></tr>)}</tbody></table></div>
        <small className="mcp-note">{c.toolsNever}</small>
      </details>
      <span className="inline-actions"><button type="button" className="alt compact" disabled={busy||!data.enabled} onClick={()=>void run(()=>testInbound(),r=>setProbe(r.listening?c.testOk(r.ms):c.testDown))}>{c.test}</button>{probe&&<small role="status">{probe}</small>}</span>
      {error&&<p className="error" role="alert">{error}</p>}
      {secret&&<SecretCard secret={secret} c={c} language={language} onClose={()=>setSecret(null)}/>}
      <form className="mcp-form ib-create" onSubmit={e=>{e.preventDefault();void run(()=>createInboundToken(scope,department,name,config==="none"?undefined:{config,...limits}),r=>{setSecret(r);setName("");void inboundOverview().then(apply).catch(()=>{})})}}>
        <strong>{c.create}</strong>
        <label htmlFor="ib-name">{c.name}</label>
        <input id="ib-name" value={name} maxLength={40} spellCheck={false} autoComplete="off" aria-describedby="ib-name-hint" onChange={e=>setName(e.target.value)}/>
        <small id="ib-name-hint">{c.nameHint}</small>
        <fieldset className="ib-scope"><legend>{c.scopeLabel}</legend>
          <label><input type="radio" name="ib-scope" value="department" checked={scope==="department"} onChange={()=>setScope("department")}/> {c.scopeOne}</label>
          <label><input type="radio" name="ib-scope" value="all" checked={scope==="all"} onChange={()=>setScope("all")}/> {c.scopeAll}</label>
        </fieldset>
        {scope==="all"&&<p className="mcp-warning" role="note">⚠ {c.scopeAllWarn}</p>}
        {scope==="department"&&<><label htmlFor="ib-department">{c.department}</label>
        <select id="ib-department" value={department} onChange={e=>setDepartment(e.target.value)}>{departments.map(d=><option key={d.id} value={d.id}>{departmentDisplayName(d,language)}</option>)}</select></>}
        <ConfigFields c={c} language={language} idPrefix="ib-new" config={config} limits={limits} onConfig={setConfig} onLimits={setLimits}/>
        <span className="inline-actions"><button type="submit" disabled={busy||!name.trim()||(scope==="department"&&!department)}>{c.createButton}</button></span>
      </form>
      <h4>{c.tokens}</h4>
      {data.tokens.length===0?<p className="mcp-empty">{c.noTokens}</p>:<ul className="ib-tokens">{data.tokens.map(keyed)}</ul>}
      <details className="ib-activity"><summary>{c.activity}</summary>
        {data.log.length===0?<p className="mcp-empty">{c.noActivity}</p>:<table><tbody>{data.log.map((r,i)=><tr key={i}><td>{timeLabel(r.at,language)}</td><td>{r.tokenName}</td><td><code>{r.tool}</code></td><td>{c.outcome[r.outcome]??r.outcome}{r.detail?` · ${r.detail}`:""}</td></tr>)}</tbody></table>}
      </details>
    </>}
  </section>;
}
