import React from "react";
import type {Language} from "../../../web/types";
import type {DraftStatus,QueueStage} from "./backlogApi";
import {stageTone,type Tone} from "./backlogView";
import styles from "./Backlog.module.css";

/** Small drawing helpers and the words shared by the Backlog and the Queue (state names, engine error codes). */
const paths={
  draft:"M4 20h4l10-10-4-4L4 16zM13 7l4 4",queued:"M12 3a9 9 0 1 0 .01 0M12 7v5l3 2",running:"M6 3v18l14-9z",warn:"M12 3 2 21h20zM12 9v5M12 17v.1",done:"M4 12l5 5L20 6",failed:"M5 5l14 14M5 19 19 5",
  pause:"M8 5v14M16 5v14",plan:"M5 4h14v16H5zM8 9h8M8 14h5",up:"M12 19V5M5 12l7-7 7 7",down:"M12 5v14M5 12l7 7 7-7",back:"M20 12H4m7-7-7 7 7 7",plus:"M12 5v14M5 12h14",
  trash:"M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13",image:"M3 5h18v14H3zM3 16l5-5 4 4 3-3 6 6M9 8.5a1.5 1.5 0 1 0 .01 0",edit:"M4 20h4l10-10-4-4L4 16zM13 7l4 4",send:"M4 12h14M12 5l7 7-7 7",
  refresh:"M20 11a8 8 0 1 0-2.3 5.7M20 5v6h-6",close:"M6 6l12 12M18 6L6 18",eye:"M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM12 9a3 3 0 1 0 .01 0",list:"M4 6h1M9 6h11M4 12h1M9 12h11M4 18h1M9 18h11",
} as const;
export type GlyphName=keyof typeof paths;
export function Glyph({name}:{name:GlyphName}){
  return <svg className={styles.glyph} aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"><path d={paths[name]}/></svg>;
}
const stageGlyph:Record<QueueStage|DraftStatus,GlyphName>={draft:"draft",queued:"queued",completed:"done",waiting:"queued",planning:"plan",planDraft:"plan",running:"running",approval:"warn",needsYou:"warn",acceptance:"eye",interrupted:"pause",done:"done",failed:"failed",cancelled:"failed",removed:"close"};

export const words={
  es:{
    status:{draft:"Borrador",queued:"En cola",completed:"Terminada",waiting:"En espera",planning:"El coordinador está planificando",planDraft:"Plan esperando tu aprobación",running:"En curso",approval:"Esperando tu permiso",needsYou:"Falló: necesita tu decisión",acceptance:"Terminada: espera tu revisión",interrupted:"Interrumpida: se reanuda sola",done:"Terminada",failed:"Falló",cancelled:"Cancelada",removed:"Retirada"} as Record<string,string>,
    pause:{user:"Pausaste la cola.",flowFailed:"Una tarea falló. Decide qué hacer con ella (reintentar o detenerla) y reanuda la cola.",flowStopped:"Detuviste una tarea de la cola.",planDiscarded:"Descartaste el plan de la tarea en curso.",planReplaced:"Otro plan reemplazó al de la cola.",noPlan:"El coordinador respondió sin proponer un plan. Léelo en el chat, ajusta el borrador y vuelve a encolarlo.",interrupted:"La app se cerró mientras el coordinador planificaba. La tarea volvió al backlog.",criteriaNotMet:"Marcaste un criterio como no cumplido.",flowGone:"El flujo de la tarea ya no existe.",noChat:"El departamento no tiene chat general.",busy:"El coordinador estaba ocupado.",refs_missing:"Una referencia del borrador ya no existe en las carpetas del departamento.",plan_noCoordinator:"El departamento ya no tiene coordinador.",plan_disabled:"La planificación está apagada en este departamento."} as Record<string,string>,
    errors:{"backlog.emptyTitle":"Escribe un título.","backlog.titleTooLong":"El título es demasiado largo (120 como máximo).","backlog.textTooLong":"La descripción es demasiado larga (3000 como máximo).","backlog.requestTooLong":"Título, descripción y criterios juntos son demasiado largos para una sola petición (unos 4000 bytes). Acórtalos.","backlog.tooManyCriteria":"Hay demasiados criterios (8 como máximo).","backlog.criterionTooLong":"Un criterio es demasiado largo (240 como máximo).","backlog.invalidReferences":"Una referencia de archivo no es válida.","backlog.invalidCharacters":"El texto tiene caracteres de control que no se admiten.","backlog.stale":"Este borrador cambió desde que lo abriste (otra ventana o una herramienta externa). Se cargó la versión nueva: revisa y vuelve a guardar.","backlog.queued":"El borrador está en la cola. Retíralo de la cola antes de borrarlo.","backlog.notFound":"Ese borrador ya no existe.","backlog.full":"El backlog está lleno (200 borradores). Borra alguno.","backlog.imageLimit":"Un borrador admite hasta 10 imágenes de referencia.","backlog.completed":"Esa tarea ya se ejecutó y no se puede editar.","artifact.tooLarge":"La imagen pesa demasiado (8 MB como máximo).","artifact.unsupportedFormat":"Solo se admiten imágenes PNG, JPEG, GIF o WebP.","artifact.invalidImage":"No se pudo leer la imagen: el archivo está dañado.","artifact.imageTooBig":"La imagen tiene demasiados píxeles.","artifact.empty":"El archivo está vacío.","artifact.altered":"El archivo de la imagen cambió en el disco y no se muestra.","artifact.unavailable":"El archivo de la imagen no está disponible.","queue.coordinatorOff":"El coordinador está apagado en este departamento: enciéndelo para usar la cola.","queue.full":"La cola ya tiene 50 tareas esperando.","queue.notPending":"Esa tarea ya no está esperando: empezó o terminó.","queue.notFound":"Esa entrada de la cola ya no existe.","queue.alreadyDone":"Esa tarea ya se ejecutó.","queue.requestTooLong":"El texto es demasiado largo para una petición.","refs.invalid":"Una referencia de archivo no existe en las carpetas del departamento.","refs.tooMany":"Las referencias de archivo no son válidas.","refs.departmentNotFound":"Ese departamento ya no existe.",unknown:"No se pudo completar la acción. Inténtalo de nuevo."} as Record<string,string>,
  },
  en:{
    status:{draft:"Draft",queued:"Queued",completed:"Finished",waiting:"Waiting",planning:"The coordinator is planning",planDraft:"Plan waiting for your approval",running:"Running",approval:"Waiting for your permission",needsYou:"Failed: needs your decision",acceptance:"Finished: waiting for your review",interrupted:"Interrupted: resumes by itself",done:"Finished",failed:"Failed",cancelled:"Cancelled",removed:"Withdrawn"} as Record<string,string>,
    pause:{user:"You paused the queue.",flowFailed:"A task failed. Decide what to do with it (retry or stop it), then resume the queue.",flowStopped:"You stopped a task of the queue.",planDiscarded:"You discarded the plan of the running task.",planReplaced:"Another plan replaced the queue's plan.",noPlan:"The coordinator answered without proposing a plan. Read it in the chat, adjust the draft and queue it again.",interrupted:"The app closed while the coordinator was planning. The task went back to the backlog.",criteriaNotMet:"You marked a criterion as not met.",flowGone:"The task's flow no longer exists.",noChat:"The department has no general chat.",busy:"The coordinator was busy.",refs_missing:"A file reference of the draft no longer exists in the department's folders.",plan_noCoordinator:"The department no longer has a coordinator.",plan_disabled:"Planning is off in this department."} as Record<string,string>,
    errors:{"backlog.emptyTitle":"Write a title.","backlog.titleTooLong":"The title is too long (120 at most).","backlog.textTooLong":"The description is too long (3000 at most).","backlog.requestTooLong":"Title, description and criteria together are too long for one request (about 4000 bytes). Shorten them.","backlog.tooManyCriteria":"Too many criteria (8 at most).","backlog.criterionTooLong":"A criterion is too long (240 at most).","backlog.invalidReferences":"A file reference is not valid.","backlog.invalidCharacters":"The text has control characters that are not accepted.","backlog.stale":"This draft changed since you opened it (another window or an outside tool). The new version was loaded: review it and save again.","backlog.queued":"The draft is in the queue. Take it out of the queue before deleting it.","backlog.notFound":"That draft no longer exists.","backlog.full":"The backlog is full (200 drafts). Delete some.","backlog.imageLimit":"A draft takes up to 10 reference images.","backlog.completed":"That task already ran and cannot be edited.","artifact.tooLarge":"The image is too large (8 MB at most).","artifact.unsupportedFormat":"Only PNG, JPEG, GIF or WebP images are accepted.","artifact.invalidImage":"The image could not be read: the file is damaged.","artifact.imageTooBig":"The image has too many pixels.","artifact.empty":"The file is empty.","artifact.altered":"The image file changed on disk and is not shown.","artifact.unavailable":"The image file is not available.","queue.coordinatorOff":"The coordinator is off in this department: turn it on to use the queue.","queue.full":"The queue already has 50 tasks waiting.","queue.notPending":"That task is no longer waiting: it started or finished.","queue.notFound":"That queue entry no longer exists.","queue.alreadyDone":"That task already ran.","queue.requestTooLong":"The text is too long for one request.","refs.invalid":"A file reference does not exist in the department's folders.","refs.tooMany":"The file references are not valid.","refs.departmentNotFound":"That department no longer exists.",unknown:"The action could not be completed. Try again."} as Record<string,string>,
  },
};
export const errorText=(language:Language,code:string)=>words[language].errors[code]??words[language].errors.unknown;

/** A state with its icon AND its word: color only reinforces it. */
export function StatusChip({state,language,short}:{state:QueueStage|DraftStatus;language:Language;short?:boolean}){
  const tone:Tone=stageTone(state);
  const label=words[language].status[state]??state;
  return <span className={styles.chip} data-tone={tone}><Glyph name={stageGlyph[state]}/>{short?label.split(":")[0]:label}</span>;
}
export const toneOf=stageTone;
export function relative(language:Language,text:string):string{
  const ms=Date.parse(text.replace(" ","T")+(text.includes("T")||text.endsWith("Z")?"":"Z"));
  if(!Number.isFinite(ms))return "";
  const min=Math.max(0,Math.round((Date.now()-ms)/60000));
  if(min<1)return language==="es"?"ahora":"now";
  if(min<60)return language==="es"?`hace ${min} min`:`${min} min ago`;
  const h=Math.round(min/60);
  if(h<48)return language==="es"?`hace ${h} h`:`${h} h ago`;
  const d=Math.round(h/24);
  return language==="es"?`hace ${d} d`:`${d} d ago`;
}
