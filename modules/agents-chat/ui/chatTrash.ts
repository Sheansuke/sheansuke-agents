import type {Language} from "../../../web/types";

/** Text for the errors of deleting or restoring a chat ("chatDelete.*" codes from the engine, plus "queued" from the UI). */
export function chatTrashErrorText(error:unknown,language:Language,verb:"delete"|"restore"="delete"):string{
  const code=error instanceof Error?error.message:String(error);
  const es=language==="es";
  const known=(c:string)=>code.includes("chatDelete."+c)||code===c;
  if(known("turn"))return es?"Este chat tiene una respuesta en curso. Espera a que termine o deténla antes de eliminarlo.":"This chat has a reply in progress. Wait for it to finish or stop it before deleting it.";
  if(known("planning"))return es?"El coordinador está planificando en este chat. Espera a que termine antes de eliminarlo.":"The coordinator is planning in this chat. Wait for it to finish before deleting it.";
  if(known("flow"))return es?"Un flujo iniciado desde este chat no ha terminado. Termínalo o deténlo antes de eliminar el chat.":"A flow started from this chat is not finished. Finish or stop it before deleting the chat.";
  if(known("approvals"))return es?"El agente de este chat espera tu aprobación de un archivo. Respóndela antes de eliminar el chat.":"This chat's agent is waiting for your file approval. Answer it before deleting the chat.";
  if(known("queued"))return es?"Este chat tiene mensajes en cola. Envíalos o cancélalos antes de eliminarlo.":"This chat has queued messages. Send or cancel them before deleting it.";
  if(known("notFound"))return es?"Ese chat ya no existe o ya estaba eliminado.":"That chat no longer exists or was already deleted.";
  if(known("agentGone"))return es?"El agente de este chat ya no existe, así que el chat no se puede restaurar.":"This chat's agent no longer exists, so the chat cannot be restored.";
  return verb==="delete"?(es?"No se pudo eliminar el chat.":"The chat could not be deleted."):(es?"No se pudo restaurar el chat.":"The chat could not be restored.");
}
