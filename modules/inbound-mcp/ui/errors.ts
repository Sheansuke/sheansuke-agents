import type {Language} from "../../../web/types";
import {errorCode} from "./logic";

const texts:Record<string,[string,string]>={
  "inbound.portBusy":["Ese puerto está ocupado por otro programa. Elige otro puerto.","That port is used by another program. Pick another port."],
  "inbound.invalidPort":["El puerto debe estar entre 1024 y 65535.","The port must be between 1024 and 65535."],
  "inbound.invalidName":["El nombre admite letras, números, espacios y . _ - (hasta 40).","The name takes letters, digits, spaces and . _ - (up to 40)."],
  "inbound.nameTaken":["Ya hay una llave activa con ese nombre.","An active token already has that name."],
  "inbound.tooManyTokens":["Hay demasiadas llaves activas (20). Revoca alguna.","There are too many active tokens (20). Revoke some."],
  "inbound.departmentNotFound":["Ese departamento ya no existe.","That department no longer exists."],
  "inbound.tokenNotFound":["Esa llave ya no existe.","That token no longer exists."],
  "inbound.tokenRevoked":["Esa llave ya está revocada.","That token is already revoked."],
  "inbound.coordinatorOff":["El coordinador está apagado en este departamento. Enciéndelo para aceptar esta tarea.","The coordinator is off in this department. Turn it on to accept this task."],
  "inbound.alreadyDecided":["Esta tarea ya se decidió (o venció).","This task was already decided (or expired)."],
  "inbound.notFound":["Esta tarea ya no está en la bandeja.","This task is no longer in the Inbox."],
  "inbound.noChat":["El departamento no tiene chat general.","The department has no general chat."],
  "inbound.invalidLimits":["El enfriamiento debe estar entre 0 y 24 h, los lotes entre 1 y 500, las llamadas por minuto entre 0 y 300 y las propuestas entre 0 y 500.","The cooldown must be 0 to 24 h, the bursts 1 to 500, calls per minute 0 to 300 and proposals 0 to 500."],
  "inbound.stale":["Lo que cambiaba esta propuesta ya cambió desde que se hizo. Pide una nueva.","What this proposal was based on has changed since it was made. Ask for a new one."],
  "inbound.agentNotFound":["El agente de esta propuesta ya no existe.","The agent of this proposal no longer exists."],
  "inbound.modelNotSelected":["Ese modelo ya no está entre los que seleccionaste para este proveedor en Ajustes.","That model is no longer among the ones you selected for this provider in Settings."],
  "inbound.modelUnknown":["El cliente oficial ya no lista ese modelo.","The official client no longer lists that model."],
  "inbound.effortIncompatible":["El modelo no ofrece ese nivel de razonamiento.","The model does not offer that thinking level."],
  "inbound.effortBuiltIn":["Ese modelo trae su nivel integrado: no admite uno aparte.","That model has its level built in: it takes no separate one."],
  "inbound.agentBusy":["El agente está trabajando ahora. Aplica el cambio cuando esté libre.","The agent is working now. Apply the change when it is idle."],
  "inbound.reviewChanged":["Las instrucciones o skills de este agente cambiaron después de mostrarte la tarjeta. Revisa lo que heredará el coordinador y vuelve a aplicar.","This agent's instructions or skills changed after the card was shown. Review what the coordinator will inherit and apply again."],
  "inbound.noticesNotAcknowledged":["Hay avisos de lo que no se pudo mostrar. Pulsa «He revisado los avisos» y aplica de nuevo.","There are notices about what could not be shown. Press \"I reviewed the notices\" and apply again."],
  "flow.locked":["Hay un flujo sin terminar: el orden y los agentes no se pueden cambiar ahora.","A flow is unfinished: the order and the agents cannot change now."],
  "plan.busy":["El coordinador sigue trabajando en otro mensaje. Espera su respuesta.","The coordinator is still working on another message. Wait for its reply."],
  "plan.blocked":["Este mensaje trata de una solicitud que espera tu respuesta. Respóndela en el chat o cancélala antes de aceptarlo.","This message is about a request that waits for your answer. Answer it in the chat or cancel it before accepting this."],
  "plan.disabled":["La planificación con el coordinador está apagada en este departamento.","Planning with the coordinator is off in this department."],
  "plan.noCoordinator":["Este departamento no tiene coordinador.","This department has no coordinator."],
  "plan.agentNotInDepartment":["Ese agente ya no está en este departamento.","That agent is no longer in this department."],
  "plan.providerNotSupported":["Solo los agentes de Claude, Codex o Antigravity pueden ser coordinador.","Only Claude, Codex or Antigravity agents can be the coordinator."],
  "inbound.staleTarget":["La tarea cambió antes de que aceptaras este seguimiento (terminó, el plan se reemplazó o el paso ya acabó), así que no se aplicó nada. Se marcó como rechazado.","The task changed before you accepted this follow-up (it finished, the plan was replaced or the step already ended), so nothing was applied. It was marked as rejected."],
  "inbound.steeringTooLong":["Las indicaciones de ese paso ya están en el límite de tamaño. Bórralas en la app antes de entregar esto.","That step's indications are already at the size limit. Clear them in the app before delivering this."],
  "refs.tooMany":["Las referencias de esta tarea no son válidas.","This task's references are not valid."],
  "refs.invalid":["Una referencia de esta tarea no existe en las carpetas del departamento.","A reference of this task does not exist in the department's folders."],
};
/** The sentence for an engine error, or a generic one. */
export function inboundErrorText(error:unknown,language:Language):string{
  const hit=texts[errorCode(error)];
  if(hit)return hit[language==="es"?0:1];
  return language==="es"?"No se pudo completar la acción.":"The action could not be completed.";
}
