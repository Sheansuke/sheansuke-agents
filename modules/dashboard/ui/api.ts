import {invoke,isTauri} from "@tauri-apps/api/core";
import type {ActivityData,OutcomeFilter,OutcomeTasks,Outcomes} from "./types";

/** The saved run details as rows (read only). Both transports reach the same engine code. */
export async function dashboardActivity():Promise<ActivityData>{
  if(isTauri())return invoke<ActivityData>("dashboard_activity").catch(e=>{throw Error(String(e))});
  const r=await fetch("/api/dashboard/activity");if(!r.ok)throw Error((await r.text()).trim()||"dashboard.failed");return r.json();
}

/** Period in days (null: the whole record) and department (null: all). The engine bounds both; the answer is read only. */
export async function dashboardOutcomes(days:number|null,department:string|null):Promise<Outcomes>{
  if(isTauri())return invoke<Outcomes>("dashboard_outcomes",{days,department}).catch(e=>{throw Error(String(e))});
  const r=await fetch(`/api/dashboard/outcomes?${outcomeParams(days,department)}`);if(!r.ok)throw Error((await r.text()).trim()||"dashboard.failed");return r.json();
}
/** The tasks behind one indicator, newest page first by the filter's own order. */
export async function dashboardOutcomeTasks(days:number|null,department:string|null,filter:OutcomeFilter,offset:number,limit:number):Promise<OutcomeTasks>{
  if(isTauri())return invoke<OutcomeTasks>("dashboard_outcome_tasks",{days,department,filter,offset,limit}).catch(e=>{throw Error(String(e))});
  const r=await fetch(`/api/dashboard/outcomes/tasks?${outcomeParams(days,department)}&filter=${filter}&offset=${offset}&limit=${limit}`);if(!r.ok)throw Error((await r.text()).trim()||"dashboard.failed");return r.json();
}
const outcomeParams=(days:number|null,department:string|null)=>new URLSearchParams({...(days===null?{}:{days:String(days)}),...(department===null?{}:{department})}).toString();
export async function setOutcomeGroup(flow:string,label:string|null):Promise<void>{
  if(isTauri())return invoke<void>("dashboard_outcome_group",{flow,label}).catch(e=>{throw Error(String(e))});
  const r=await fetch("/api/dashboard/outcomes/group",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify({flow,label})});
  if(!r.ok)throw Error((await r.text()).trim()||"dashboard.failed");
}
