import {invoke,isTauri} from "@tauri-apps/api/core";
import type {TaskDetail,TaskFilter,TaskList} from "./types";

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
