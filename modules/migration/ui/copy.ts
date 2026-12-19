import type {Language} from "../../../web/types";
import type {MigrationVerdict} from "./types";

export const copy={
  es:{
    title:"Migraciones",hint:"Otra herramienta preparó una migración de equipo. Es solo una vista previa: no se ha creado ni cambiado nada.",
    empty:"No hay migraciones esperando.",loadFailed:"No se pudieron leer las migraciones.",from:"Enviada por",source:"Origen",updated:"Se creará el departamento",existing:"Departamento existente",
    createsDept:(n:string)=>`El departamento “${n}” todavía no existe: se crearía al aplicar. Hasta entonces no se ha escrito nada.`,
    existingDept:(n:string)=>`Departamento “${n}”: los cambios se calcularon contra su estado actual.`,
    verdict:{blocked:"Bloqueada",incomplete:"Incompleta",operational_with_gaps:"Operativa con huecos",operational_with_manual_items:"Operativa con pendientes manuales",operational:"Operativa"} as Record<MigrationVerdict,string>,
    verdictHelp:{blocked:"Hay filas marcadas con un problema real; no se podría aplicar.",incomplete:"Con lo marcado el equipo no podría trabajar todavía.",operational_with_gaps:"Funcionaría, pero la fuente dejó huecos de información.",operational_with_manual_items:"Funcionaría, pero quedan pasos que debes hacer a mano.",operational:"Con lo marcado el equipo queda completo."} as Record<MigrationVerdict,string>,
    missing:{coordinator:"Falta el coordinador",agents:"Falta al menos un agente",flow:"Falta el orden del flujo",blockingGap:"Hay huecos de información que bloquean",blockingManual:"Hay pasos manuales que bloquean"} as Record<string,string>,
    selected:(n:number,t:number)=>`${n} de ${t} cambios marcados`,
    sections:{department:"Departamento",coordinator:"Coordinador",agents:"Agentes",instructions:"Instrucciones",skills:"Skills",flow:"Flujo"} as Record<string,string>,
    actions:{create:"Nuevo",reuse:"Se reutiliza",update:"Modifica algo existente",set:"Cambia",noop:"Ya está así",conflict:"Conflicto"} as Record<string,string>,
    inferred:"Inferido: la fuente no lo respalda con una cita",evidence:"Evidencia",before:"Ahora",after:"Quedaría",showText:"Ver texto completo",
    flagsTitle:"Avisos del detector en este texto",flag:{link:"contiene enlaces",command:"contiene comandos",credentialFile:"nombra archivos de credenciales",injection:"parece dar instrucciones al modelo",encoded:"contiene datos codificados"} as Record<string,string>,
    problem:{departmentExists:"Ya existe un departamento con ese nombre",nameTaken:"El nombre ya está en uso",providerUnavailable:"El proveedor no está disponible",modelUnavailable:"El modelo no está disponible",effortUnavailable:"El nivel de razonamiento no está disponible",coordinatorProvider:"Ese proveedor no puede ser coordinador",secretInText:"El texto parece contener un secreto",tooManyChanges:"Demasiados cambios para una migración",tooMuchText:"Demasiado texto para una migración"} as Record<string,string>,
    problemsTitle:"Problema",gaps:"Información que falta",assumptions:"Suposiciones",manual:"Pendiente manual",design:"Avisos de diseño",blocking:"Bloquea",info:"Aviso",
    warning:{tooManyWorkers:"Muchos agentes de trabajo: revisa si todos hacen falta.",similarAgents:"Hay agentes con nombres o funciones muy parecidos.",parallelDependency:"Dos agentes en paralelo parecen depender uno del otro.",noOutputs:"Ningún agente declara qué entrega.",shortInstructions:"Instrucciones muy cortas.",singleProvider:"Todos los agentes usan el mismo proveedor.",notInFlow:"Hay agentes que no entran en el flujo.",inferredInstructions:"Instrucciones sin respaldo en la fuente.",leavesFlow:"Un agente existente saldría del flujo.",coordinatorExists:"El departamento ya tiene coordinador: se conserva.",noCoordinator:"No hay coordinador.",providerNotChanged:"No se cambia el proveedor de un agente existente.",kept:"Se conserva lo existente.",flowRunning:"Hay un flujo en curso: no se podría cambiar el orden ahora."} as Record<string,string>,
    dismiss:"Descartar",dismissing:"Descartando…",apply:(n:number)=>`Aplicar ${n} cambio${n===1?"":"s"}`,
    applyLater:"Aplicar aún no está disponible: esta versión solo muestra la vista previa.",
    blockers:{nothingSelected:"No hay ningún cambio marcado.",problems:"Hay filas marcadas con problemas.",blocked:"La migración está bloqueada."} as Record<string,string>,
    footerNote:"Nada se escribe hasta que se pueda aplicar.",
  },
  en:{
    title:"Migrations",hint:"Another tool prepared a team migration. This is only a preview: nothing has been created or changed.",
    empty:"No migrations are waiting.",loadFailed:"The migrations could not be read.",from:"Sent by",source:"Source",updated:"The department will be created",existing:"Existing department",
    createsDept:(n:string)=>`The department “${n}” does not exist yet: it would be created when applied. Nothing has been written until then.`,
    existingDept:(n:string)=>`Department “${n}”: changes were computed against its current state.`,
    verdict:{blocked:"Blocked",incomplete:"Incomplete",operational_with_gaps:"Operational with gaps",operational_with_manual_items:"Operational with manual items",operational:"Operational"} as Record<MigrationVerdict,string>,
    verdictHelp:{blocked:"Some rows have a real problem; it could not be applied.",incomplete:"With what is ticked the team could not work yet.",operational_with_gaps:"It would work, but the source left information gaps.",operational_with_manual_items:"It would work, but some steps are left for you to do by hand.",operational:"With what is ticked the team is complete."} as Record<MigrationVerdict,string>,
    missing:{coordinator:"The coordinator is missing",agents:"At least one agent is missing",flow:"The flow order is missing",blockingGap:"Information gaps are blocking",blockingManual:"Manual steps are blocking"} as Record<string,string>,
    selected:(n:number,t:number)=>`${n} of ${t} changes ticked`,
    sections:{department:"Department",coordinator:"Coordinator",agents:"Agents",instructions:"Instructions",skills:"Skills",flow:"Flow"} as Record<string,string>,
    actions:{create:"New",reuse:"Reused",update:"Changes something existing",set:"Changes",noop:"Already so",conflict:"Conflict"} as Record<string,string>,
    inferred:"Inferred: the source gives no quote for it",evidence:"Evidence",before:"Now",after:"Would become",showText:"Show full text",
    flagsTitle:"Detector warnings on this text",flag:{link:"contains links",command:"contains commands",credentialFile:"names credential files",injection:"looks like instructions to the model",encoded:"contains encoded data"} as Record<string,string>,
    problem:{departmentExists:"A department with that name already exists",nameTaken:"The name is already in use",providerUnavailable:"The provider is not available",modelUnavailable:"The model is not available",effortUnavailable:"The thinking level is not available",coordinatorProvider:"That provider cannot be the coordinator",secretInText:"The text looks like it contains a secret",tooManyChanges:"Too many changes for one migration",tooMuchText:"Too much text for one migration"} as Record<string,string>,
    problemsTitle:"Problem",gaps:"Missing information",assumptions:"Assumptions",manual:"Manual to-do",design:"Design warnings",blocking:"Blocking",info:"Note",
    warning:{tooManyWorkers:"Many worker agents: check that all are needed.",similarAgents:"Some agents have very similar names or roles.",parallelDependency:"Two agents in parallel seem to depend on each other.",noOutputs:"No agent declares what it delivers.",shortInstructions:"Very short instructions.",singleProvider:"Every agent uses the same provider.",notInFlow:"Some agents are not part of the flow.",inferredInstructions:"Instructions the source does not support.",leavesFlow:"An existing agent would leave the flow.",coordinatorExists:"The department already has a coordinator: it is kept.",noCoordinator:"There is no coordinator.",providerNotChanged:"An existing agent's provider is not changed.",kept:"What exists is kept.",flowRunning:"A flow is running: its order could not change now."} as Record<string,string>,
    dismiss:"Dismiss",dismissing:"Dismissing…",apply:(n:number)=>`Apply ${n} change${n===1?"":"s"}`,
    applyLater:"Apply is not available yet: this version only shows the preview.",
    blockers:{nothingSelected:"Nothing is ticked.",problems:"Ticked rows have problems.",blocked:"The migration is blocked."} as Record<string,string>,
    footerNote:"Nothing is written until applying exists.",
  },
};
export type MigrationCopy=typeof copy.es;
export const migrationCopy=(l:Language)=>copy[l];
