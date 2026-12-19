import {invoke,isTauri} from "@tauri-apps/api/core";
import type {Board,TaskDetail,TaskFilter,TaskImpact,TaskList} from "./types";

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
