/** Pure helpers for the scene's turn badges (phase D.2): no React, no engine calls, so they can be unit tested. */
import type {Flow,FlowOrderEntry,FlowStages,FlowStep,FlowStepStatus} from "./types";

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

// ---------------------------------------------------------------------------------------------------------------
// Stages (parallel flows): the agents of one stage work at the same time; the next stage starts when all ended.

/** The saved stages of a department (entries without a stage, from older data, are each their own stage). */
export function stagesOf(order:FlowOrderEntry[]):FlowStages{
  const active=order.filter(e=>e.position!==null).sort((a,b)=>(a.position??0)-(b.position??0));
  const out:FlowStages=[];let last:number|null|undefined;
  for(const e of active){const stage=e.stage??null;if(stage===null||stage!==last||!out.length)out.push([e.agentId]);else out[out.length-1].push(e.agentId);last=stage}
  return out;
}
const clean=(stages:FlowStages):FlowStages=>stages.map(s=>[...s]).filter(s=>s.length>0);
/** Every active agent, in stage order. */
export const flatten=(stages:FlowStages):string[]=>stages.flat();
/** "Chain": one agent per stage, in the current order. */
export const chain=(stages:FlowStages):FlowStages=>flatten(stages).map(id=>[id]);
/** "All at once": every active agent in a single stage. */
export const allAtOnce=(stages:FlowStages):FlowStages=>{const ids=flatten(stages);return ids.length?[ids]:[]};
/** Activating adds the agent as a new last stage; it is never added twice. */
export const activateStage=(stages:FlowStages,agentId:string):FlowStages=>flatten(stages).includes(agentId)?clean(stages):[...clean(stages),[agentId]];
/** Deactivating removes the agent; a stage left empty disappears (the others are renumbered). */
export const deactivateStage=(stages:FlowStages,agentId:string):FlowStages=>clean(stages.map(s=>s.filter(id=>id!==agentId)));
export const toggleStage=(stages:FlowStages,agentId:string):FlowStages=>flatten(stages).includes(agentId)?deactivateStage(stages,agentId):activateStage(stages,agentId);
/** Index of the stage of an agent, or -1. */
export const stageIndexOf=(stages:FlowStages,agentId:string):number=>stages.findIndex(s=>s.includes(agentId));
/** Puts the agent into an existing stage (drag onto a stage), at the end of it. */
export function joinStage(stages:FlowStages,agentId:string,target:number):FlowStages{
  if(target<0||target>=stages.length)return clean(stages);
  const next=stages.map((s,i)=>i===target?s.includes(agentId)?[...s]:[...s,agentId]:s.filter(id=>id!==agentId));
  return clean(next);
}
/** Puts the agent alone in a new stage before stage `gap` (gap = stages.length: after the last one). */
export function newStageAt(stages:FlowStages,agentId:string,gap:number):FlowStages{
  if(gap<0||gap>stages.length)return clean(stages);
  const next:FlowStages=[];
  stages.forEach((s,i)=>{if(i===gap)next.push([agentId]);next.push(s.filter(id=>id!==agentId))});
  if(gap===stages.length)next.push([agentId]);
  return clean(next);
}
/** Keyboard and ↑↓ buttons: moves the agent one slot earlier (-1) or later (+1), where the slots alternate between
 * "alone in a new stage" and "together with an existing stage". An agent sharing its stage first leaves it to a new
 * stage of its own on that side; an agent alone joins the neighbour stage. */
export function moveAgent(stages:FlowStages,agentId:string,delta:-1|1):FlowStages{
  const i=stageIndexOf(stages,agentId);
  if(i<0)return clean(stages);
  const alone=stages[i].length===1;
  if(alone){
    const neighbour=i+delta;
    if(neighbour<0||neighbour>=stages.length)return clean(stages);
    return joinStage(stages,agentId,neighbour);
  }
  return newStageAt(stages,agentId,delta<0?i:i+1);
}
export const sameStages=(a:FlowStages,b:FlowStages)=>JSON.stringify(clean(a))===JSON.stringify(clean(b));
/** Stage number (1-based) of every active agent, for the badges: agents of one stage share their number. */
export function stageNumbers(stages:FlowStages):Record<string,number>{const out:Record<string,number>={};clean(stages).forEach((s,i)=>s.forEach(id=>{out[id]=i+1}));return out}
/** A step's stage (older flows without it: its position). */
export const stageOfStep=(step:Pick<FlowStep,"stage"|"position">)=>step.stage??step.position;
/** Stages of a flow with their steps, in order. */
export function flowStages(flow:Flow):FlowStep[][]{
  const groups=new Map<number,FlowStep[]>();
  for(const s of flow.steps){const k=stageOfStep(s);groups.set(k,[...(groups.get(k)??[]),s])}
  return [...groups.entries()].sort((a,b)=>a[0]-b[0]).map(([,steps])=>steps);
}
/** Stage text for the flow hint: "ana → beto + caro → dani". */
export function stagesText(stages:FlowStages,nameOf:(id:string)=>string):string{return clean(stages).map(s=>s.map(nameOf).join(" + ")).join(" → ")}

/** Turn of every active agent (1-based), for the badges. */
export function turnNumbers(ids:string[]):Record<string,number>{return Object.fromEntries(ids.map((id,i)=>[id,i+1]))}

export const isUnfinished=(flow:Flow|null|undefined)=>!!flow&&(flow.status==="running"||flow.status==="failed"||flow.status==="interrupted");

/** Activation and order may change only when no flow of the department is unfinished. */
export function orderLocked(flow:Flow|null|undefined):boolean{return isUnfinished(flow)}

export type SceneTurn={
  /** Stage shown on the badge (agents of one stage share it); null = the agent takes no part (grey, no number). */
  position:number|null;
  /** Works at the same time as other agents (its stage has more than one agent). */
  parallel?:boolean;
  /** Step state while a flow is unfinished (or just ended); undefined when no flow applies. */
  status?:FlowStepStatus;
};

/** What the scene shows for each agent of the department. While a flow is unfinished the badges follow that flow's
 * own steps (the order it started with), not the saved order; otherwise they show the saved order. */
export function sceneTurns(order:FlowOrderEntry[],flow:Flow|null|undefined,agentIds:string[]):Record<string,SceneTurn>{
  const result:Record<string,SceneTurn>={};
  if(isUnfinished(flow)){
    for(const id of agentIds)result[id]={position:null};
    const parallel=new Set(flowStages(flow!).filter(g=>g.length>1).flat().map(s=>s.agentId));
    for(const step of flow!.steps)if(agentIds.includes(step.agentId))result[step.agentId]={position:stageOfStep(step),status:step.status,parallel:parallel.has(step.agentId)};
    return result;
  }
  const stages=stagesOf(order);
  const turns=stageNumbers(stages);
  const shared=new Set(stages.filter(s=>s.length>1).flat());
  for(const id of agentIds)result[id]={position:turns[id]??null,parallel:shared.has(id)};
  return result;
}

/** Counts for the scene's flow banner: every step working now (several in a parallel stage) and the stage. */
export function flowProgress(flow:Flow){
  const done=flow.steps.filter(s=>s.status==="done"||s.status==="skipped").length;
  const working=flow.steps.filter(s=>s.status==="running"||s.status==="waitingApproval"||s.status==="failed");
  const current=working[0]??null;
  const stages=flowStages(flow).length;
  const stage=current?stageOfStep(current):null;
  return {done,total:flow.steps.length,current,working,stage,stages};
}

export type Delivery={flowId:string;agentId:string;agentName:string;position:number;result:string};
/** The final deliveries when the flow finished: the results of the last stage that has results (one per agent when
 * the last stage is parallel). Empty otherwise. */
export function finalDeliveries(flow:Flow|null|undefined):Delivery[]{
  if(!flow||flow.status!=="done")return [];
  const done=flow.steps.filter(s=>s.status==="done"&&s.result);
  if(!done.length)return [];
  const last=Math.max(...done.map(stageOfStep));
  return done.filter(s=>stageOfStep(s)===last).map(s=>({flowId:flow.id,agentId:s.agentId,agentName:s.agentName,position:s.position,result:s.result!}));
}
/** The final delivery: the last step's result when the flow finished (the first one of a parallel last stage). Null otherwise. */
export function finalDelivery(flow:Flow|null|undefined):Delivery|null{return finalDeliveries(flow)[0]??null}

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

// ---------------------------------------------------------------------------------------------------------------
// Quick presets (chat tabs and scene switch): they only fill the stages; the stage model stays the source of truth.

/** "chain" = one agent per stage, "allAtOnce" = one stage, "custom" = any mix; null with fewer than 2 active agents. */
export type FlowMode="chain"|"allAtOnce"|"custom";
export function flowMode(stages:FlowStages):FlowMode|null{
  const s=clean(stages);
  if(flatten(s).length<2)return null;
  if(s.length===1)return "allAtOnce";
  return s.every(x=>x.length===1)?"chain":"custom";
}
/** A remembered custom layout can be put back only while it is still custom and has exactly the same active agents. */
export function canRestoreCustom(saved:FlowStages|null|undefined,stages:FlowStages):boolean{
  if(!saved||flowMode(saved)!=="custom"||sameStages(saved,stages))return false;
  const a=[...flatten(clean(saved))].sort(),b=[...flatten(clean(stages))].sort();
  return a.length===b.length&&a.every((id,i)=>id===b[i]);
}
/** Chain following the scene (left to right); agents not in the scene keep their order at the end. Used when the
 * current order is invisible (everyone in one stage). */
export function chainInSceneOrder(stages:FlowStages,sceneOrder:string[]):FlowStages{
  const ids=flatten(clean(stages));const at=(id:string)=>{const i=sceneOrder.indexOf(id);return i<0?sceneOrder.length+ids.indexOf(id):i};
  return [...ids].sort((a,b)=>at(a)-at(b)).map(id=>[id]);
}
