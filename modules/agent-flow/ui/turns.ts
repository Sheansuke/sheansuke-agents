/** Pure helpers for the scene's turn badges (phase D.2): no React, no engine calls, so they can be unit tested. */
import type {Flow,FlowOrderEntry,FlowStepStatus} from "./types";

/** Active agent ids in turn order (position 1..n). */
export function activeIds(order:FlowOrderEntry[]):string[]{
  return order.filter(e=>e.position!==null).sort((a,b)=>(a.position??0)-(b.position??0)).map(e=>e.agentId);
}

/** Activating appends the agent as the last turn (activation order); it is never added twice. */
export function activate(ids:string[],agentId:string):string[]{return ids.includes(agentId)?[...ids]:[...ids,agentId]}

/** Deactivating removes the agent; the agents after it move up one turn (renumbering). */
export function deactivate(ids:string[],agentId:string):string[]{return ids.filter(id=>id!==agentId)}

export function toggle(ids:string[],agentId:string):string[]{return ids.includes(agentId)?deactivate(ids,agentId):activate(ids,agentId)}

/** Moves the agent at `from` to index `to` (drag and drop, keyboard or ↑↓). Out-of-range moves change nothing. */
export function moveTo(ids:string[],from:number,to:number):string[]{
  if(from<0||from>=ids.length||to<0||to>=ids.length||from===to)return [...ids];
  const next=[...ids];const [item]=next.splice(from,1);next.splice(to,0,item);return next;
}

/** "Activate all": the agents not active yet join after the active ones, left to right as the scene shows them. */
export function activateAllInSceneOrder(ids:string[],sceneOrder:string[]):string[]{
  return [...ids,...sceneOrder.filter(id=>!ids.includes(id))];
}

/** Turn of every active agent (1-based), for the badges. */
export function turnNumbers(ids:string[]):Record<string,number>{return Object.fromEntries(ids.map((id,i)=>[id,i+1]))}

export const isUnfinished=(flow:Flow|null|undefined)=>!!flow&&(flow.status==="running"||flow.status==="failed"||flow.status==="interrupted");

/** Activation and order may change only when no flow of the department is unfinished. */
export function orderLocked(flow:Flow|null|undefined):boolean{return isUnfinished(flow)}

export type SceneTurn={
  /** Turn shown on the badge; null = the agent takes no part (grey, no number). */
  position:number|null;
  /** Step state while a flow is unfinished (or just ended); undefined when no flow applies. */
  status?:FlowStepStatus;
};

/** What the scene shows for each agent of the department. While a flow is unfinished the badges follow that flow's
 * own steps (the order it started with), not the saved order; otherwise they show the saved order. */
export function sceneTurns(order:FlowOrderEntry[],flow:Flow|null|undefined,agentIds:string[]):Record<string,SceneTurn>{
  const result:Record<string,SceneTurn>={};
  if(isUnfinished(flow)){
    for(const id of agentIds)result[id]={position:null};
    for(const step of flow!.steps)if(agentIds.includes(step.agentId))result[step.agentId]={position:step.position,status:step.status};
    return result;
  }
  const turns=turnNumbers(activeIds(order));
  for(const id of agentIds)result[id]={position:turns[id]??null};
  return result;
}

/** Counts for the scene's flow banner. */
export function flowProgress(flow:Flow){
  const done=flow.steps.filter(s=>s.status==="done"||s.status==="skipped").length;
  const current=flow.steps.find(s=>s.status==="running"||s.status==="waitingApproval"||s.status==="failed")??null;
  return {done,total:flow.steps.length,current};
}

/** The final delivery: the last step's result when the flow finished. Null otherwise. */
export function finalDelivery(flow:Flow|null|undefined){
  if(!flow||flow.status!=="done")return null;
  const last=[...flow.steps].reverse().find(s=>s.status==="done");
  if(!last||!last.result)return null;
  return {flowId:flow.id,agentId:last.agentId,agentName:last.agentName,position:last.position,result:last.result};
}

/** Short plain-text summary of a Markdown result for a bubble (no headings, code fences or link syntax). */
export function summarize(text:string,max=160):string{
  const plain=text
    .replace(/```[\s\S]*?```/g," ")
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g,"$1")
    .replace(/^\s{0,3}(#{1,6}|>|[-*+]|\d+\.)\s+/gm,"")
    .replace(/[*_`~]+/g,"")
    .replace(/\s+/g," ")
    .trim();
  if(plain.length<=max)return plain;
  const cut=plain.slice(0,max-1);
  const space=cut.lastIndexOf(" ");
  return (space>max*0.6?cut.slice(0,space):cut).replace(/[\s,.;:]+$/,"")+"…";
}

/** Delivery bubbles the user closed are remembered (per flow id) so a reload does not show them again. */
export function rememberDismissed(list:string[],flowId:string,keep=30):string[]{return [...list.filter(id=>id!==flowId),flowId].slice(-keep)}
