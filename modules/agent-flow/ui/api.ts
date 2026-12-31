import {invoke,isTauri} from "@tauri-apps/api/core";
import type {AdvicePreview,CoordinatorState,Flow,FlowOrderEntry,FlowStages,Plan,PlanCriterionEdit,PlanTaskEdit,PlanSpec} from "./types";

/** Engine calls for the ordered flows (phase D.1). Errors carry a "flow.*" (or "refs.*") code. */
const headers={"Content-Type":"application/json","X-Sheansuke-UI":"v1"};
async function fail(r:Response):Promise<Error>{return Error((await r.text()).trim()||"flow.disk")}
async function action<T>(name:string,body:object):Promise<T>{
  if(isTauri())return invoke("agent_flow",{action:name,body});
  const r=await fetch("/api/flow/"+name,{method:"POST",headers,body:JSON.stringify(body)});if(!r.ok)throw await fail(r);return r.json();
}
export async function flowState(departmentId:string):Promise<{order:FlowOrderEntry[];flow:Flow|null;coordinator?:CoordinatorState}>{
  if(isTauri())return invoke("agent_flow",{action:"state",body:{departmentId}});
  const r=await fetch("/api/departments/"+encodeURIComponent(departmentId)+"/flow");if(!r.ok)throw await fail(r);return r.json();
}
/** stages: the active agents of each stage, in order; every other agent of the department becomes inactive. */
export const setFlowStages=(departmentId:string,stages:FlowStages)=>action<{order:FlowOrderEntry[]}>("setOrder",{departmentId,stages});
export const startFlow=(body:{departmentId:string;conversationId:string;text:string;references:string[];mode:"simulated"|"live";language:"es"|"en";
  /** The coordinator's pending questions the user declared this request separate from; without them the engine refuses to start while one waits ("plan.needsChoice"). */
  separateFrom?:string[]})=>action<{flow:Flow}>("start",body);
/** position: one failed step (retry / skip); without it, every failed step. */
export const flowCommand=(command:"stop"|"retry"|"skip"|"accept"|"cancelResume",flowId:string,position?:number)=>action<{flow:Flow}>(command,position===undefined?{flowId}:{flowId,position});
export const taskFile=(departmentId:string,taskId:string,path:string,operation:"preview"|"reveal"|"code"|"cursor")=>
  action<{text?:string;truncated?:boolean;binary?:boolean}>("taskFile",{departmentId,taskId,path,operation});
/** Shows a "#" reference of the department in the system file browser (a file is selected, never opened). */
export const openReference=(departmentId:string,ref:string)=>action<{opened:boolean}>("openReference",{departmentId,ref});
/** Latest flow and waiting approvals of every department (the switcher and scene status, desktop notifications). */
export async function flowSummary():Promise<{departments:import("./departments").DepartmentSummary[]}>{
  if(isTauri())return invoke("agent_flow",{action:"summary",body:{}});
  const r=await fetch("/api/flows/summary");if(!r.ok)throw await fail(r);return r.json();
}

/** Planning coordinator. Errors carry "plan.*" / "flow.*" codes. */
/** Sends a message without @mention of the shared chat to the coordinator; the engine answers at once and the turn runs in the background. */
export const planMessage=(body:{departmentId:string;conversationId:string;text:string;references:string[];mode:"simulated"|"live";language:"es"|"en"})=>action<{planning:boolean}>("planMessage",body);
/** agentId null removes the role (and switches planning off). The agent leaves the flow's turns. */
export const setCoordinator=(departmentId:string,agentId:string|null)=>action<{ok:boolean}>("setCoordinator",{departmentId,agentId});
export const setCoordinatorEnabled=(departmentId:string,enabled:boolean)=>action<{ok:boolean}>("setCoordinatorEnabled",{departmentId,enabled});
export const setAutoRun=(departmentId:string,enabled:boolean)=>action<{ok:boolean}>("setAutoRun",{departmentId,enabled});
export type CheckoutRequest={projectId:string;baseBranch:string;automatic:boolean};
export const approvePlan=(planId:string,checkout?:CheckoutRequest)=>action<{plan:Plan;flow:Flow}>("planApprove",{planId,checkout});
/** `criteria`: the whole new list of acceptance criteria (omit it to leave them as they are). */
export const editPlan=(planId:string,edits:PlanTaskEdit[],criteria?:PlanCriterionEdit[],specs?:PlanSpec[])=>action<{plan:Plan}>("planEdit",{planId,edits,criteria,specs});
export const discardPlan=(planId:string)=>action<{plan:Plan}>("planDiscard",{planId});
/** Drops the request that waits for an answer; it never starts anything. Answering is an ordinary `planMessage`. */
export const cancelBlocker=(departmentId:string,blockerId:string)=>action<{blocker:import("./types").PlanBlocker}>("blockerCancel",{departmentId,blockerId});

/** Advice about redundant agents: only the user's clicks call these (see advice.rs). */
export const advicePreview=(departmentId:string,signature:string,language:"es"|"en")=>action<{preview:AdvicePreview}>("advicePreview",{departmentId,signature,language});
export const adviceApply=(departmentId:string,signature:string,name:string,language:"es"|"en")=>action<{changeId:string;agentId:string;agentName:string;skippedSkills:string[]}>("adviceApply",{departmentId,signature,name,language});
export const adviceUndo=(changeId:string)=>action<{agentTrashed:boolean}>("adviceUndo",{changeId});
/** Configuration batches: only the user's clicks call these (see config_batch.rs). */
export const setConfigWrites=(departmentId:string,enabled:boolean)=>action<{ok:boolean}>("setConfigWrites",{departmentId,enabled});
export const configApply=(departmentId:string,batchId:string,selected:string[],confirmed:string[]=[])=>action<{batchId:string;applied:number;skipped:number}>("configApply",{departmentId,batchId,selected,confirmed});
export const configRestore=(batchId:string)=>action<{batchId:string}>("configRestore",{batchId});
export const configUndo=(batchId:string)=>action<{undone:number}>("configUndo",{batchId});
export const configResume=(departmentId:string,batchId:string)=>action<{batchId:string;applied:number}>("configResume",{departmentId,batchId});
export const configUndoPartial=(batchId:string)=>action<{undone:number;skipped:string[];uncertain:string[]}>("configUndoPartial",{batchId});
export const configLeave=(batchId:string)=>action<{ok:boolean}>("configLeave",{batchId});
export const configAccept=(batchId:string)=>action<{ok:boolean}>("configAccept",{batchId});
export const configDismiss=(departmentId:string,batchId:string)=>action<{ok:boolean}>("configDismiss",{departmentId,batchId});
export const configEdit=(departmentId:string,batchId:string,changeId:string,patch:Record<string,string|null>)=>action<{ok:boolean}>("configEdit",{departmentId,batchId,changeId,patch});
/** Debug builds only: leaves a demo batch so the card can be seen. Release builds answer flow.unknownAction. */
export const configDevPropose=(departmentId:string)=>action<{batchId:string}>("configDevPropose",{departmentId});
export const adviceDismiss=(departmentId:string,signature:string)=>action<{ok:boolean}>("adviceDismiss",{departmentId,signature});
