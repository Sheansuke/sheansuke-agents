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
  "plan.busy":["El coordinador sigue trabajando en otro mensaje. Espera su respuesta.","The coordinator is still working on another message. Wait for its reply."],
  "plan.disabled":["La planificación con el coordinador está apagada en este departamento.","Planning with the coordinator is off in this department."],
  "plan.noCoordinator":["Este departamento no tiene coordinador.","This department has no coordinator."],
  "refs.tooMany":["Las referencias de esta tarea no son válidas.","This task's references are not valid."],
  "refs.invalid":["Una referencia de esta tarea no existe en las carpetas del departamento.","A reference of this task does not exist in the department's folders."],
};
/** The sentence for an engine error, or a generic one. */
export function inboundErrorText(error:unknown,language:Language):string{
  const hit=texts[errorCode(error)];
  if(hit)return hit[language==="es"?0:1];
  return language==="es"?"No se pudo completar la acción.":"The action could not be completed.";
}
