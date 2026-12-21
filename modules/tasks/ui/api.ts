import {invoke,isTauri} from "@tauri-apps/api/core";
import type {AcceptanceStatus,ArtifactContent,AiPreview,Board,TaskAcceptance,TaskDetail,TaskFilter,TaskImpact,TaskList} from "./types";

/** Engine reads of the task history. Both transports reach the same engine code (flow action "tasks" / "task"); errors carry a
 *  "task.*" code. Nothing here writes: the actions of a task are the existing flow commands. */
async function fail(r:Response):Promise<Error>{return Error((await r.text()).trim()||"task.failed")}
const department=(id:string)=>"/api/departments/"+encodeURIComponent(id);
export async function listTasks(departmentId:string,filter:TaskFilter,offset:number,limit:number):Promise<TaskList>{
  if(isTauri())return invoke<TaskList>("agent_flow",{action:"tasks",body:{departmentId,filter,offset,limit}}).catch(e=>{throw Error(String(e))});
  const r=await fetch(`${department(departmentId)}/tasks?filter=${filter}&offset=${offset}&limit=${limit}`);if(!r.ok)throw await fail(r);return r.json();
}
export async function taskDetail(departmentId:string,taskId:string):Promise<TaskDetail>{
  if(isTauri())return invoke<TaskDetail>("agent_flow",{action:"task",body:{departmentId,taskId}}).catch(e=>{throw Error(String(e))});
  const r=await fetch(`${department(departmentId)}/tasks/${encodeURIComponent(taskId)}`);if(!r.ok)throw await fail(r);return r.json();
}
/** Direct file dependencies of the files the task recorded (read only, bounded by the engine; may take a few seconds). */
export async function taskImpact(departmentId:string,taskId:string):Promise<TaskImpact>{
  if(isTauri())return invoke<TaskImpact>("agent_flow",{action:"taskImpact",body:{departmentId,taskId}}).catch(e=>{throw Error(String(e))});
  const r=await fetch(`${department(departmentId)}/tasks/${encodeURIComponent(taskId)}/impact`);if(!r.ok)throw await fail(r);return r.json();
}
/** Every department's tasks grouped by column (read only). `doneLimit` is how many Done and Closed cards to bring. */
export async function taskBoard(perColumn:number,doneLimit:number):Promise<Board>{
  if(isTauri())return invoke<Board>("agent_flow",{action:"board",body:{perColumn,doneLimit}}).catch(e=>{throw Error(String(e))});
  const r=await fetch(`/api/tasks/board?perColumn=${perColumn}&doneLimit=${doneLimit}`);if(!r.ok)throw await fail(r);return r.json();
}
/** Acceptance criteria of a task with their evidence and the user's reviews (read only). */
export async function taskAcceptance(departmentId:string,taskId:string):Promise<TaskAcceptance>{
  if(isTauri())return invoke<TaskAcceptance>("agent_flow",{action:"taskAcceptance",body:{departmentId,taskId}}).catch(e=>{throw Error(String(e))});
  const r=await fetch(`${department(departmentId)}/tasks/${encodeURIComponent(taskId)}/acceptance`);if(!r.ok)throw await fail(r);return r.json();
}
/** The user's own review of one criterion (the engine checks it belongs to this task); answers with the refreshed view. "pending" removes the review. */
export async function reviewCriterion(departmentId:string,taskId:string,criterionId:string,verdict:AcceptanceStatus,note:string,fingerprint:string):Promise<TaskAcceptance>{
  const body={departmentId,taskId,criterionId,verdict:verdict==="notMet"?"not_met":verdict,note,fingerprint};
  if(isTauri())return invoke<TaskAcceptance>("agent_flow",{action:"taskAcceptanceReview",body}).catch(e=>{throw Error(String(e))});
  const r=await fetch("/api/flow/taskAcceptanceReview",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(body)});if(!r.ok)throw await fail(r);return r.json();
}

/** Visual artifacts (modules/tasks/artifacts.rs). Every call answers with the refreshed acceptance view, except `artifactContent`.
 *  Nothing here runs a command, a browser or a model: the user attaches an image or imports one the file log already recorded. */
async function artifactAction<T>(action:string,body:Record<string,unknown>):Promise<T>{
  if(isTauri())return invoke<T>("agent_flow",{action,body}).catch(e=>{throw Error(String(e))});
  const r=await fetch("/api/flow/"+action,{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(body)});if(!r.ok)throw await fail(r);return r.json();
}
/** Attaches an image (base64 of the file, no data-URL prefix) to the task; with `criterionId` it is linked to that criterion in the same step. */
export const addArtifact=(departmentId:string,taskId:string,name:string,data:string,criterionId?:string)=>artifactAction<TaskAcceptance>("taskArtifactAdd",{departmentId,taskId,name,data,criterionId});
/** Imports one of the image files the file log recorded for this task's flow (never a path of the caller's choosing). */
export const importArtifact=(departmentId:string,taskId:string,entryId:string,criterionId?:string)=>artifactAction<TaskAcceptance>("taskArtifactImport",{departmentId,taskId,entryId,criterionId});
export const linkArtifact=(departmentId:string,taskId:string,artifactId:string,criterionId:string,linked:boolean)=>artifactAction<TaskAcceptance>("taskArtifactLink",{departmentId,taskId,artifactId,criterionId,linked});
export const removeArtifact=(departmentId:string,taskId:string,artifactId:string)=>artifactAction<TaskAcceptance>("taskArtifactRemove",{departmentId,taskId,artifactId});
export const artifactContent=(departmentId:string,taskId:string,artifactId:string,variant:"thumb"|"full")=>artifactAction<ArtifactContent>("taskArtifactContent",{departmentId,taskId,artifactId,variant});

/** Optional impact analysis with a provider. The preview only READS (it builds the text an analysis would send); only `impactAiRun` can reach a
 *  provider, and the engine refuses it without the user's consent to that exact context (its hash). Opening Impact never calls any of these. */
async function aiAction<T>(action:"taskImpactAiPreview"|"taskImpactAiRun"|"taskImpactAiCancel",body:Record<string,unknown>):Promise<T>{
  if(isTauri())return invoke<T>("agent_flow",{action,body}).catch(e=>{throw Error(String(e))});
  const r=await fetch("/api/flow/"+action,{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(body)});if(!r.ok)throw await fail(r);return r.json();
}
export const impactAiPreview=(departmentId:string,taskId:string)=>aiAction<AiPreview>("taskImpactAiPreview",{departmentId,taskId});
export const impactAiRun=(departmentId:string,taskId:string,choice:{contextHash:string;provider:string;model?:string;effort?:string})=>
  aiAction<AiPreview>("taskImpactAiRun",{departmentId,taskId,consent:true,...choice});
export const impactAiCancel=(departmentId:string,taskId:string)=>aiAction<{cancelled:boolean}>("taskImpactAiCancel",{departmentId,taskId});
