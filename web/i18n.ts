import type {Language,Phase} from "./types";

const en={
  planUsage:"Plan usage",usageLoading:"Checking usage…",usageCheck:"Refresh plan usage",usageNotAvailable:"Plan usage unavailable",usageUsed:"used",usageRemaining:"remaining",usageReset:"Resets",usageChecked:"Checked",usageShared:"Shared provider account",usageShort:"Short window",usageLong:"Long window",nerdMetrics:"Show nerd metrics",responseTime:"Response time",tokensIn:"Input tokens",tokensOut:"Output tokens",tokensCached:"Cached input",tokensCacheWrite:"Cache creation",usageUnavailable:"Unavailable",openSidebar:"Open app menu",closeSidebar:"Close app menu",appMenu:"App menu",agentName:"Agent name",agentNameHint:"Spaces allowed. In chat it is mentioned with _ instead of spaces (@director_visual).",agentNameError:"Use a unique name of 1–24 letters, numbers, spaces, _ or -.",saveName:"Save name",requestedModel:"Requested model",clientDefaultUnknown:"Client default (unknown)",settings:"Settings",resizePanels:"Resize department and chat",language:"Language",theme:"Theme",lightTheme:"Light",darkTheme:"Dark",darkMode:"Dark mode",followSystemTheme:"Follow system theme",departmentTagline:"Your agents, organized by department",runs:"Runs",newSimulation:"New simulation",liveRun:"Live run",liveUsage:"Live mode uses your plan allowance.",addAgentFirst:"Add an agent to get started.",noRuns:"No runs yet.",live:"Live",simulated:"Simulated",availableAgents:"Available agents:",add:"Add",allInDepartment:"All agents are in the department.",detail:"Details",analysis:"Codex analysis",proposal:"Proposal",approve:"Approve and save plan.md",generalChat:"General chat",chatHint:"Type @ anywhere to choose an agent from the department. Only the mentioned agent replies; the conversation is shared.",chatConversations:"Chats",privateChatWith:"Private chat:",privateChatHint:"Only this agent can see and respond in this chat.",privateChatEmpty:"Messages with this agent will appear here. Other chats stay private.",privateChatPlaceholder:"Message {agent} privately…",mode:"Mode",simulationNoUsage:"Simulated · no usage",realUsage:"Live · uses allowance",emptyChat:"Messages in this shared conversation will appear here.",loadEarlier:"Load earlier messages",loadingEarlier:"Loading earlier messages…",loadEarlierFailed:"Could not load earlier messages. Try again",you:"You",defaultModel:"Default",responding:"{agent} - {provider} is responding…",availableList:"Available agents",messageModelHint:"Model for this message · keep typing to use the default",thinkingLevel:"Thinking level",effortHint:"Thinking level for this message · keep typing to use the default",loadingModels:"Loading models…",messageLabel:"Message to an agent",messagePlaceholder:"@Agent_name Talk directly to an agent instead of the coordinator…",send:"Send",chatDisclaimer:"Chats are saved locally. Live mode uses your official sessions and may consume your allowance.",departmentLabel:"Agent department",department:"Department",departmentSubtitle:"A space for your agents",noRun:"No run selected",working:"Working",idle:"Idle",codexThought:"Analyzing the brief…",claudeThought:"Preparing the proposal…",respondingThought:"Responding to your message…",approvalThought:"Waiting for your approval.",directMessage:"Send direct message",agentOptions:"Options for",modelSetting:"Default model",clientDefault:"Client default",unverified:"unverified",refreshModels:"Refresh models",loadingModelsButton:"Loading models…",catalogError:"Could not load the catalog:",instructionsButton:"Instructions…",instructionsSet:"configured",instructionsNone:"none",instructionsFor:"Instructions for",skillsButton:"Skills…",skillsManage:"view and edit",skillsFor:"Skills of",guardrailsButton:"Guardrails…",guardrailsManage:"always / never rules",guardrailsFor:"Guardrails of",removeAgent:"Send to lobby",removeHint:"Leaves the department without being deleted. Bring it back from Settings.",chatWith:"Chat with",errorMention:"Mention an agent with @name anywhere in the message.",errorManyAgents:"Mention only one agent per message.",errorAgent:"That agent is not in the department. Add it before sending a message.",errorLength:"Your message must be between 1 and 4,000 bytes.",phases:{codex:"Analyzing",claude:"Preparing proposal",approval:"Awaiting approval",saved:"Plan saved",failed:"Failed",interrupted:"Interrupted"} satisfies Record<Phase,string>
};
type Messages={ [K in keyof typeof en]: K extends "phases"?Record<Phase,string>:string };
const es:Messages={
  planUsage:"Uso del plan",usageLoading:"Consultando uso…",usageCheck:"Actualizar uso del plan",usageNotAvailable:"Uso del plan no disponible",usageUsed:"usado",usageRemaining:"restante",usageReset:"Se reinicia",usageChecked:"Consultado",usageShared:"Cuenta compartida del proveedor",usageShort:"Ventana corta",usageLong:"Ventana larga",nerdMetrics:"Mostrar métricas técnicas",responseTime:"Tiempo de respuesta",tokensIn:"Tokens de entrada",tokensOut:"Tokens de salida",tokensCached:"Entrada en caché",tokensCacheWrite:"Creación de caché",usageUnavailable:"No disponible",openSidebar:"Abrir menú de la aplicación",closeSidebar:"Cerrar menú de la aplicación",appMenu:"Menú de la aplicación",agentName:"Nombre del agente",agentNameHint:"Puede llevar espacios. En el chat se menciona con _ en vez de espacios (@director_visual).",agentNameError:"Usa un nombre único de 1 a 24 letras, números, espacios, _ o -.",saveName:"Guardar nombre",requestedModel:"Modelo solicitado",clientDefaultUnknown:"Predeterminado del cliente (desconocido)",settings:"Configuración",resizePanels:"Ajustar tamaño de departamento y chat",language:"Idioma",theme:"Tema",lightTheme:"Claro",darkTheme:"Oscuro",darkMode:"Modo oscuro",followSystemTheme:"Seguir el tema del sistema",departmentTagline:"Tus agentes, organizados por departamentos",runs:"Ejecuciones",newSimulation:"Nueva simulación",liveRun:"Ejecución real",liveUsage:"El modo real consume cupo.",addAgentFirst:"Agrega un agente para comenzar.",noRuns:"Aún no hay ejecuciones.",live:"Real",simulated:"Simulado",availableAgents:"Agentes disponibles:",add:"Agregar",allInDepartment:"Todos están en el departamento.",detail:"Detalle",analysis:"Análisis de Codex",proposal:"Propuesta",approve:"Aprobar y guardar plan.md",generalChat:"Chat general",chatHint:"Escribe @ en cualquier parte para elegir quién responde. Todos comparten el contexto.",chatConversations:"Chats",privateChatWith:"Chat privado:",privateChatHint:"Solo este agente puede ver y responder en este chat.",privateChatEmpty:"Aquí aparecerán tus mensajes con este agente. Los otros chats siguen privados.",privateChatPlaceholder:"Escribe a {agent} en privado…",mode:"Modo",simulationNoUsage:"Simulado · sin consumo",realUsage:"Real · consume cupo",emptyChat:"Aquí aparecerán los mensajes de esta conversación compartida.",loadEarlier:"Cargar mensajes anteriores",loadingEarlier:"Cargando mensajes anteriores…",loadEarlierFailed:"No se pudieron cargar los mensajes anteriores. Reintentar",you:"Tú",defaultModel:"Predeterminado",responding:"{agent} - {provider} está respondiendo…",availableList:"Agentes disponibles",messageModelHint:"Modelo para este mensaje · si escribes, usa el predeterminado",thinkingLevel:"Nivel de razonamiento",effortHint:"Nivel de razonamiento para este mensaje · sigue escribiendo para usar el predeterminado",loadingModels:"Consultando modelos…",messageLabel:"Mensaje para un agente",messagePlaceholder:"@Agent_name Habla directamente con un agente en lugar del coordinador…",send:"Enviar",chatDisclaimer:"Los chats se guardan localmente. El modo real usa tus sesiones oficiales y puede consumir cupo.",departmentLabel:"Departamento de agentes",department:"Departamento",departmentSubtitle:"Un espacio para tus agentes",noRun:"Sin ejecución seleccionada",working:"Trabajando",idle:"Inactivo",codexThought:"Analizando el brief…",claudeThought:"Preparando la propuesta…",respondingThought:"Respondiendo tu mensaje…",approvalThought:"Espero tu aprobación.",directMessage:"Enviar mensaje directo",agentOptions:"Opciones de",modelSetting:"Modelo predeterminado",clientDefault:"Predeterminado del cliente",unverified:"sin verificar",refreshModels:"Actualizar modelos",loadingModelsButton:"Consultando modelos…",catalogError:"No se pudo consultar el catálogo:",instructionsButton:"Instrucciones…",instructionsSet:"configuradas",instructionsNone:"sin definir",instructionsFor:"Instrucciones de",skillsButton:"Skills…",skillsManage:"ver y editar",skillsFor:"Skills de",guardrailsButton:"Guardrails…",guardrailsManage:"reglas siempre / nunca",guardrailsFor:"Guardrails de",removeAgent:"Enviar al lobby",removeHint:"Sale del departamento sin borrarse. Puedes traerlo de vuelta desde Configuración.",chatWith:"Chat con",errorMention:"Menciona a un agente con @nombre en cualquier parte del mensaje.",errorManyAgents:"Menciona a un solo agente por mensaje.",errorAgent:"Ese agente no está en el departamento. Agrégalo antes de escribirle.",errorLength:"El mensaje debe tener entre 1 y 4000 bytes.",phases:{codex:"Analizando",claude:"Preparando propuesta",approval:"Pendiente de aprobación",saved:"Plan guardado",failed:"Con error",interrupted:"Interrumpida"}
};
export const messages:Record<Language,Messages>={en,es};
export type UIStrings=Messages;
const englishErrors:Record<string,string>={
  "Nivel de razonamiento inválido para el agente.":"Invalid thinking level for this agent.",
  "El nivel de razonamiento no está disponible para este modelo.":"The selected thinking level is not available for this model.",
  "Modo inválido":"Invalid mode.",
  "Solicitud de chat inválida":"Invalid chat request.",
  "Agente desconocido.":"Unknown agent.",
  "Solo se permite la interfaz local.":"Only the local interface is allowed.",
  "Petición fuera de la interfaz local.":"Request rejected outside the local interface.",
  "Menciona a un agente con @nombre en cualquier parte del mensaje.":en.errorMention,
  "Menciona a un solo agente por mensaje.":en.errorManyAgents,
  "Ese agente no está en el departamento. Agrégalo antes de escribirle.":en.errorAgent,
  "El mensaje debe tener entre 1 y 4000 bytes.":en.errorLength,
  "No pude leer el historial.":"Could not load the run history.",
  "No pude guardar en la carpeta del prototipo. Revisa permisos y espacio.":"Could not save application data. Check permissions and disk space.",
  "Ejecución no encontrada.":"Run not found.",
  "Selecciona al menos un agente válido en el orden disponible.":"Select at least one valid agent in the available order.",
  "Modelo inválido para la selección.":"Invalid model selection.",
  "No pude leer demo/brief.md.":"Could not read demo/brief.md.",
  "Ya hay una ejecución trabajando.":"A run is already in progress.",
  "Todavía no hay propuesta que aprobar.":"There is no proposal to approve yet.",
  "No sobrescribí el archivo existente. Revisa la carpeta de esta ejecución.":"The existing file was not overwritten. Check this run's folder.",
  "No hay ningún resultado que proponer.":"There is no result to propose.",
  "La respuesta del agente está vacía o excede el límite.":"The agent response is empty or exceeds the size limit.",
  "Codex no confirmó una sesión de ChatGPT. No usé una API como alternativa.":"Codex did not confirm a ChatGPT session. No API fallback was used.",
  "Codex no confirmó que terminó la ejecución.":"Codex did not confirm that the run completed.",
  "No pude verificar la sesión de Claude.":"Could not verify the Claude session.",
  "Claude no confirmó una suscripción compatible. No usé una API como alternativa.":"Claude did not confirm a compatible subscription. No API fallback was used.",
  "Claude no completó la llamada al MCP de prueba.":"Claude did not complete the test MCP call.",
  "No pude iniciar el cliente para consultar modelos.":"Could not start the client to load models.",
  "No pude consultar el cliente.":"Could not query the client.",
  "Respuesta inválida del cliente.":"The client returned an invalid response.",
  "Codex rechazó la consulta de modelos.":"Codex rejected the model request.",
  "No pude consultar Codex.":"Could not query Codex.",
  "Codex no devolvió modelos.":"Codex did not return models.",
  "Claude no devolvió modelos.":"Claude did not return models.",
  "El cliente terminó sin devolver modelos.":"The client exited without returning models.",
  "La consulta de modelos agotó el tiempo.":"The model request timed out.",
  "Mensaje o conversación inválidos.":"Invalid message or conversation.",
  "Modelo inválido.":"Invalid model.",
  "El motor se cerró durante la ejecución. No reinicié los agentes automáticamente.":"The engine closed during the run. The agents were not restarted automatically.",
  "Codex entregó su análisis. Ahora Claude prepara la propuesta.":"Codex delivered its analysis. Claude is preparing the proposal.",
  "Propuesta lista. No se ha escrito el entregable.":"The proposal is ready. The deliverable has not been written.",
  "Leyendo el brief y preparando Codex.":"Reading the brief and preparing Codex.",
  "Leyendo el brief y preparando Claude.":"Reading the brief and preparing Claude.",
};
export function localizeMessage(text:string, language:Language):string {
  if(language==="es")return text;
  if(englishErrors[text])return englishErrors[text];
  const failed=text.match(/^(codex|claude) terminó con un error\. Revisa el modelo solicitado, inicio de sesión, red y cupo en su cliente oficial\.$/i);
  if(failed)return `${failed[1]} returned an error. Check the requested model, sign-in, network, and plan allowance in its official client.`;
  const startup=text.match(/^No pude iniciar (codex|claude)\. Comprueba la instalación y el PATH\.$/i);
  if(startup)return `Could not start ${startup[1]}. Check its installation and PATH.`;
  const invalid=text.match(/^No pude leer una respuesta válida de (codex|claude)\.$/i);
  if(invalid)return `Could not read a valid response from ${invalid[1]}.`;
  const timeout=text.match(/^(codex|claude) no respondió antes del límite de 90 segundos\.$/i);
  if(timeout)return `${timeout[1]} did not respond within 90 seconds.`;
  return text;
}
/** Name shown for a department; the built-in default department keeps a localized name until the user renames it. */
export function departmentDisplayName(department:{id:string;name:string},language:Language):string {
  if(department.id==="default"&&department.name==="Default department")return language==="es"?"Departamento predeterminado":"Default department";
  return department.name;
}
