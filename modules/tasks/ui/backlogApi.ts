import {invoke,isTauri} from "@tauri-apps/api/core";

/** The backlog of drafts and the task queue (engine: modules/tasks/backlog.rs and queue.rs). Both transports reach the same flow actions.
 *  Nothing here starts work by itself: a draft is only data, and only `enqueue` asks the queue to run it when the department is free.
 *  Errors carry the engine's stable `backlog.*`, `queue.*`, `artifact.*`, `refs.*` or `plan.*` code as the message. */
export type DraftStatus="draft"|"queued"|"completed";
export type DraftImage={id:string;name:string;format:string;mime:string;sha256:string;bytes:number;width:number;height:number;addedAt:string};
export type QueueState="pending"|"active"|"done"|"failed"|"cancelled"|"removed";
/** What an entry is doing now (derived by the engine, never stored). */
export type QueueStage="waiting"|"planning"|"needsAnswer"|"planDraft"|"running"|"approval"|"needsYou"|"acceptance"|"interrupted"|"done"|"failed"|"cancelled"|"removed";
export type QueueEntry={id:string;backlogId:string;state:QueueState;stage:QueueStage;position:number;title:string;criteriaCount:number;mode:"simulated"|"live";language:"es"|"en";origin:string;tokenName:string|null;
  contentRevision:number;currentRevision:number|null;changed:boolean;reason:string|null;taskId:string|null;planId:string|null;flowId:string|null;createdAt:string;updatedAt:string;finishedAt:string|null;duplicate?:boolean};
export type Draft={id:string;departmentId:string;title:string;description:string;criteria:string[];refs:string[];status:DraftStatus;revision:number;origin:"app"|"mcp";tokenName:string|null;createdAt:string;updatedAt:string;images:DraftImage[];queue:QueueEntry|null;duplicate?:boolean};
export type DraftList={items:Draft[];total:number;hasMore:boolean;counts:{draft:number;queued:number;completed:number}};
export type QueuePolicy="finish"|"review";
export type QueueView={departmentId:string;paused:boolean;pauseReason:string|null;policy:QueuePolicy;running:QueueEntry|null;pending:QueueEntry[];recent:QueueEntry[];events:{entryId:string|null;event:string;detail:string;at:string}[];counts:{pending:number;running:number};planning:boolean};
export type Counts={backlog:{draft:number;queued:number;completed:number};queue:{pending:number;running:number};paused:boolean};
export type DraftInput={departmentId:string;id?:string;title:string;description:string;criteria:string[];refs:string[];expected?:number;clientRef?:string};

async function call<T>(action:string,body:Record<string,unknown>):Promise<T>{
  if(isTauri())return invoke<T>("agent_flow",{action,body}).catch(e=>{throw Error(String(e))});
  const r=await fetch("/api/flow/"+action,{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(body)});
  if(!r.ok)throw Error((await r.text()).trim()||"queue.failed");
  return r.json();
}
export const backlogCounts=(departmentId:string)=>call<Counts>("backlogCounts",{departmentId});
export const backlogList=(departmentId:string)=>call<DraftList>("backlogList",{departmentId,limit:100});
export const backlogGet=(departmentId:string,id:string)=>call<Draft>("backlogGet",{departmentId,id});
export const backlogSave=(input:DraftInput)=>call<Draft>("backlogSave",input);
export const backlogDelete=(departmentId:string,id:string)=>call<{deleted:boolean}>("backlogDelete",{departmentId,id});
export const backlogImageAdd=(departmentId:string,id:string,name:string,data:string)=>call<Draft>("backlogImageAdd",{departmentId,id,name,data});
export const backlogImageRemove=(departmentId:string,id:string,imageId:string)=>call<Draft>("backlogImageRemove",{departmentId,id,imageId});
export const backlogImageContent=(departmentId:string,id:string,imageId:string,variant:"thumb"|"full")=>call<{id:string;mime:string;bytes:number;dataUrl:string}>("backlogImageContent",{departmentId,id,imageId,variant});
export const queueState=(departmentId:string)=>call<QueueView>("queueState",{departmentId});
export const queueEnqueue=(departmentId:string,backlogId:string,mode:"simulated"|"live",language:"es"|"en",key:string)=>call<QueueEntry>("queueEnqueue",{departmentId,backlogId,mode,language,key});
export const queueMove=(departmentId:string,entryId:string,to:number)=>call<QueueView>("queueMove",{departmentId,entryId,to});
export const queueRemove=(departmentId:string,entryId:string)=>call<QueueView>("queueRemove",{departmentId,entryId});
export const queueRefresh=(departmentId:string,entryId:string)=>call<QueueView>("queueRefresh",{departmentId,entryId});
export const queuePause=(departmentId:string)=>call<QueueView>("queuePause",{departmentId});
export const queueResume=(departmentId:string)=>call<QueueView>("queueResume",{departmentId});
export const queuePolicy=(departmentId:string,policy:QueuePolicy)=>call<QueueView>("queuePolicy",{departmentId,policy});

/** The base64 of a file (no data-URL prefix), read in the browser; the engine checks the real format, size and pixels. */
export function fileToBase64(file:Blob):Promise<string>{
  return new Promise((resolve,reject)=>{const r=new FileReader();r.onerror=()=>reject(Error("artifact.invalidImage"));r.onload=()=>resolve(String(r.result).split(",")[1]??"");r.readAsDataURL(file)});
}
