import {invoke,isTauri} from "@tauri-apps/api/core";
import type {GuardrailsView,RuleInput} from "./rules";

/** Who keeps a list of rules: a department (every agent in it gets them) or one agent. Guardrails are edited only
 * here, in the app: the engine has no outside (MCP) tool for them. Errors carry a "guardrail.*" code. */
export type GuardrailOwner={kind:"agent"|"department";id:string};
const headers={"Content-Type":"application/json","X-Sheansuke-UI":"v1"};
const url=(owner:GuardrailOwner)=>(owner.kind==="agent"?"/api/agents/":"/api/departments/")+encodeURIComponent(owner.id)+"/guardrails";
async function read(r:Response):Promise<GuardrailsView>{
  if(!r.ok)throw Error((await r.text()).trim()||"guardrail.disk");
  return r.json();
}
export async function getGuardrails(owner:GuardrailOwner):Promise<GuardrailsView>{
  if(isTauri())return invoke("guardrails",{department:owner.kind==="department",id:owner.id});
  return read(await fetch(url(owner)));
}
/** Saves the whole list of the owner (order included) and returns it as stored, with the counter. */
export async function saveGuardrails(owner:GuardrailOwner,rules:RuleInput[]):Promise<GuardrailsView>{
  if(isTauri())return invoke("set_guardrails",{department:owner.kind==="department",id:owner.id,rules});
  return read(await fetch(url(owner),{method:"PUT",headers,body:JSON.stringify({rules})}));
}
