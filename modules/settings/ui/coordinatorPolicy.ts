import {invoke,isTauri} from "@tauri-apps/api/core";

/** The coordinator's policy (docs/design/coordinator-policy.md). The engine owns the values and the sentences they produce. */
export type AskMode="balanced"|"plan_first";
export type TrivialMode="default"|"strict"|"generous";
export type TeamMode="start_simple"|"whole_team";
export interface CoordinatorPolicy{askMode:AskMode;maxQuestions:number;trivial:TrivialMode;team:TeamMode;parallelHints:boolean;customRules:string;legacy:boolean}
export type PolicySource="department"|"global"|"default";
export interface PolicyState{effective:CoordinatorPolicy;source:PolicySource;global:CoordinatorPolicy|null;department:CoordinatorPolicy|null;
  hasPrevious:{department:boolean;global:boolean};limits:{customChars:number;maxQuestions:number}}
export interface PolicySaved{saved:boolean;needsConfirm?:boolean;flags?:string[];policy?:CoordinatorPolicy}
/** "department": this department only; "global": the default of every department without its own. */
export type PolicyScope="department"|"global";

export const DEFAULT_POLICY:CoordinatorPolicy={askMode:"balanced",maxQuestions:1,trivial:"default",team:"start_simple",parallelHints:false,customRules:"",legacy:false};

/** Same normalisation as the engine's counter: Windows line ends become \n and surrounding blank space is dropped. */
export const normalizePolicyText=(text:string)=>text.replace(/\r\n?/g,"\n").trim();
export const countPolicyText=(text:string)=>Array.from(normalizePolicyText(text)).length;

/** The policy a scope starts from when it is opened: its own, else (for a department) the one that applies now, else the default. */
export function draftFor(scope:PolicyScope,state:PolicyState):CoordinatorPolicy{
  if(scope==="global")return state.global??DEFAULT_POLICY;
  return state.department??state.effective;
}
export function samePolicy(a:CoordinatorPolicy,b:CoordinatorPolicy){
  return a.askMode===b.askMode&&a.maxQuestions===b.maxQuestions&&a.trivial===b.trivial&&a.team===b.team&&a.parallelHints===b.parallelHints
    &&normalizePolicyText(a.customRules)===normalizePolicyText(b.customRules);
}
/** Whether the free text is over the limit. A text moved from the old instructions may stay as long as it is not edited. */
export function overLimit(draft:CoordinatorPolicy,stored:CoordinatorPolicy|null,limit:number){
  const count=countPolicyText(draft.customRules);
  if(count<=limit)return false;
  return !(stored?.legacy&&normalizePolicyText(stored.customRules)===normalizePolicyText(draft.customRules));
}

const headers={"Content-Type":"application/json","X-Sheansuke-UI":"v1"};
async function action<T>(name:string,body:object):Promise<T>{
  if(isTauri())return invoke("agent_flow",{action:name,body});
  const r=await fetch("/api/flow/"+name,{method:"POST",headers,body:JSON.stringify(body)});
  if(!r.ok)throw Error((await r.text()).trim()||"plan.disk");
  return r.json();
}
export const policyGet=(departmentId:string)=>action<PolicyState>("policyGet",{departmentId});
/** `confirmed`: the user accepted the warnings (links, commands...) that the first answer listed. */
export const policySave=(scope:string,policy:CoordinatorPolicy,confirmed=false)=>action<PolicySaved>("policySave",{scope,policy,confirmed});
export const policyRestore=(scope:string,what:"default"|"previous")=>action<{ok:boolean}>("policyRestore",{scope,what});
export const policyPreview=(departmentId:string,policy:CoordinatorPolicy,language:"es"|"en")=>action<{prompt:string;chars:number;approxTokens:number}>("policyPreview",{departmentId,policy,language});
