import {invoke,isTauri} from "@tauri-apps/api/core";
import type {Flow,FlowOrderEntry,FlowStages} from "./types";

/** Engine calls for the ordered flows (phase D.1). Errors carry a "flow.*" (or "refs.*") code. */
const headers={"Content-Type":"application/json","X-Sheansuke-UI":"v1"};
async function fail(r:Response):Promise<Error>{return Error((await r.text()).trim()||"flow.disk")}
async function action<T>(name:string,body:object):Promise<T>{
  if(isTauri())return invoke("agent_flow",{action:name,body});
  const r=await fetch("/api/flow/"+name,{method:"POST",headers,body:JSON.stringify(body)});if(!r.ok)throw await fail(r);return r.json();
}
export async function flowState(departmentId:string):Promise<{order:FlowOrderEntry[];flow:Flow|null}>{
  if(isTauri())return invoke("agent_flow",{action:"state",body:{departmentId}});
  const r=await fetch("/api/departments/"+encodeURIComponent(departmentId)+"/flow");if(!r.ok)throw await fail(r);return r.json();
}
/** stages: the active agents of each stage, in order; every other agent of the department becomes inactive. */
export const setFlowStages=(departmentId:string,stages:FlowStages)=>action<{order:FlowOrderEntry[]}>("setOrder",{departmentId,stages});
export const startFlow=(body:{departmentId:string;conversationId:string;text:string;references:string[];mode:"simulated"|"live";language:"es"|"en"})=>action<{flow:Flow}>("start",body);
/** position: one failed step (retry / skip); without it, every failed step. */
export const flowCommand=(command:"stop"|"retry"|"skip",flowId:string,position?:number)=>action<{flow:Flow}>(command,position===undefined?{flowId}:{flowId,position});
/** Shows a "#" reference of the department in the system file browser (a file is selected, never opened). */
export const openReference=(departmentId:string,ref:string)=>action<{opened:boolean}>("openReference",{departmentId,ref});
/** Latest flow and waiting approvals of every department (the switcher and scene status, desktop notifications). */
export async function flowSummary():Promise<{departments:import("./departments").DepartmentSummary[]}>{
  if(isTauri())return invoke("agent_flow",{action:"summary",body:{}});
  const r=await fetch("/api/flows/summary");if(!r.ok)throw await fail(r);return r.json();
}
