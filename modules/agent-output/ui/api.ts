import {invoke,isTauri} from "@tauri-apps/api/core";

/** One entry of the engine's general activity log (in memory since the app started; no message contents). */
export type OutputEntry={seq:number;time:number;source:string;kind:string;level:"info"|"success"|"warning"|"error";departmentId?:string;agentId?:string;agentName?:string;detail?:string};
/** last: ask for after=last next time; truncated: entries were dropped before this page; more: another page is ready. */
export type OutputPage={entries:OutputEntry[];last:number;truncated:boolean;more:boolean};

export async function outputSince(after:number):Promise<OutputPage>{
  if(isTauri())return invoke("agent_output",{after,departmentId:null});
  const r=await fetch("/api/output?after="+after);if(!r.ok)throw Error("output.unavailable");return r.json();
}
