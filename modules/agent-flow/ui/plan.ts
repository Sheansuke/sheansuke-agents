/** Planning coordinator: pure logic (no React) for what the scene, the chat and the plan card decide.
 * Tests: node --experimental-strip-types --test modules/agent-flow/ui/plan.test.ts */
import type {CoordinatorState,Plan,PlanTask,PlanTaskEdit} from "./types";

/** Providers whose tool isolation is verified, so they can be the coordinator (same rule as the engine). */
export const COORDINATOR_PROVIDERS:readonly string[]=["claude","codex","antigravity"];

type AgentLike={id:string;name:string;provider:string;departmentId:string|null;enabled:boolean;flowPosition?:number|null;isCoordinator?:boolean};

/** Where a message without @mention of the shared chat goes: to the coordinator when planning is on and there is one. */
export function messageRoute(c:CoordinatorState|null|undefined):"flow"|"coordinator"{return c&&c.enabled&&c.agentId?"coordinator":"flow"}

/** Changes whenever the chat has something new to load or the cards something new to show. */
export function coordinatorKey(c:CoordinatorState|null|undefined):string{
  if(!c)return "";
  const p=c.plan;
  return [c.agentId??"-",c.enabled?1:0,c.busy?1:0,c.turns,p?`${p.id}:${p.status}:${p.revision}:${p.updatedAt}`:"-",c.error??"",c.autoRun?1:0,c.autoNote??"",c.planAuto?1:0,(c.blockers??[]).map(b=>`${b.id}:${b.revision}:${b.answered?1:0}`).join(",")||"-"].join("|");
}

/** The switch of the chat tabs and the scene sign. `reason` says why it cannot be used (null when it can). */
export function toggleState(c:CoordinatorState|null|undefined,flowUnfinished:boolean):{on:boolean;allowed:boolean;reason:"noCoordinator"|"locked"|null}{
  const on=!!c&&c.enabled&&!!c.agentId;
  // Switching off stays possible without a coordinator only when the engine still says it is on (it cannot happen, but never trap the user).
  if(flowUnfinished)return {on,allowed:false,reason:"locked"};
  if(!c||!c.agentId)return {on:false,allowed:false,reason:"noCoordinator"};
  return {on,allowed:true,reason:null};
}

/** Who can take the role, in three groups like the agent panel: present in the department, in the lobby, in other departments.
 * `losesTurn`: it has a turn in the flow that it gives up. `nameTaken`: a move would repeat a name of the department. */
export type Candidate<A extends AgentLike=AgentLike>={agent:A;losesTurn:boolean;nameTaken:boolean};
export type Candidates<A extends AgentLike=AgentLike>={here:Candidate<A>[];lobby:Candidate<A>[];elsewhere:Candidate<A>[]};
const handle=(name:string)=>name.trim().split(/\s+/).join("_").toLowerCase();
export function coordinatorCandidates<A extends AgentLike>(agents:A[],departmentId:string):Candidates<A>{
  // A coordinator of another department can be brought here too (it moves; its old department is left without one).
  const eligible=agents.filter(a=>a.enabled&&COORDINATOR_PROVIDERS.includes(a.provider)&&!(a.isCoordinator&&a.departmentId===departmentId));
  const taken=new Set(agents.filter(a=>a.departmentId===departmentId).map(a=>handle(a.name)));
  const make=(a:A,moving:boolean):Candidate<A>=>({agent:a,losesTurn:a.departmentId===departmentId&&a.flowPosition!=null,nameTaken:moving&&taken.has(handle(a.name))});
  return {
    here:eligible.filter(a=>a.departmentId===departmentId).map(a=>make(a,false)),
    lobby:eligible.filter(a=>a.departmentId===null).map(a=>make(a,true)),
    elsewhere:eligible.filter(a=>a.departmentId!==null&&a.departmentId!==departmentId).map(a=>make(a,true)),
  };
}
export const candidateCount=(c:Candidates<AgentLike>)=>c.here.length+c.lobby.length+c.elsewhere.length;

/** Planning is on but nobody is active in the flow: the user can activate the department's inactive agents (left to right in
 * the scene, like "Activate all"), each as its own stage after the current ones. `none`: there is nobody to activate either. */
export type Activation={kind:"none"}|{kind:"offer";agents:{agentId:string;name:string}[]};
export function activationOffer(c:CoordinatorState|null|undefined,sceneOrder:string[]):Activation|null{
  if(!c||!c.enabled||!c.agentId||!c.noActiveAgents)return null;
  const inactive=c.inactiveAgents??[];
  if(inactive.length===0)return {kind:"none"};
  const rank=(id:string)=>{const i=sceneOrder.indexOf(id);return i<0?1e9:i};
  return {kind:"offer",agents:[...inactive].sort((a,b)=>rank(a.agentId)-rank(b.agentId))};
}
/** The stages after activating those agents: the current ones, then one stage per agent in that order. */
export const stagesWith=(stages:string[][],agentIds:string[]):string[][]=>[...stages.filter(s=>s.length>0),...agentIds.map(id=>[id])];

/** The plan as rows by stage, with each agent's task (undefined when the plan has none for it). */
export type PlanRow={stage:number;parallel:boolean;agents:{agentId:string;name:string;task:PlanTask|undefined}[]};
export function planRows(plan:Plan):PlanRow[]{
  const groups=new Map<number,PlanRow["agents"]>();
  plan.layout.forEach((stage,i)=>stage.forEach(a=>{
    const task=plan.tasks.find(t=>t.agentId===a.agentId);
    const n=task?.stage??i+1;
    groups.set(n,[...(groups.get(n)??[]),{agentId:a.agentId,name:a.name,task}]);
  }));
  return [...groups].sort(([a],[b])=>a-b).map(([,agents],i)=>({stage:i+1,parallel:agents.length>1,agents}));
}

/** What the user typed in the editor of a draft. */
/** Same limits as the engine (plan_store.rs): at most 8 subtasks of 200 characters each. */
export const MAX_SUBTASKS=8,MAX_SUBTASK_CHARS=200;
const taskStage=(plan:Plan,t:PlanTask)=>t.stage??plan.layout.findIndex(group=>group.some(a=>a.agentId===t.agentId))+1;
export type TaskDraft={stage?:number;task:string;expectedOutput:string;skip:boolean;skipReason:string;subtasks:string[];specIds:string};
/** The checklist as the engine keeps it: trimmed, without blank items. */
export const cleanSubtasks=(list:string[]|undefined)=>(list??[]).map(s=>s.trim()).filter(Boolean);
/** Moves one item up (-1) or down (+1); out of range changes nothing. */
export function moveSubtask(list:string[],index:number,by:-1|1):string[]{
  const to=index+by;
  if(index<0||index>=list.length||to<0||to>=list.length)return list;
  const next=[...list];[next[index],next[to]]=[next[to],next[index]];return next;
}
export const draftsOf=(plan:Plan):Record<string,TaskDraft>=>Object.fromEntries(plan.tasks.map(t=>[t.agentId,{stage:taskStage(plan,t),task:t.task,expectedOutput:t.expectedOutput,skip:t.skip,skipReason:t.skipReason??"",subtasks:[...(t.subtasks??[])],specIds:(t.specIds??[]).join(", ")}]));
/** Only the tasks that changed, as the engine's edit list. */
export function planEdits(plan:Plan,drafts:Record<string,TaskDraft>):PlanTaskEdit[]{
  const edits:PlanTaskEdit[]=[];
  for(const t of plan.tasks){
    const d=drafts[t.agentId];if(!d)continue;
    const edit:PlanTaskEdit={agentId:t.agentId};let changed=false;
    const specIds=d.skip?[]:d.specIds.split(",").map(s=>s.trim()).filter(Boolean);
    if(JSON.stringify(specIds)!==JSON.stringify(t.specIds??[])){edit.specIds=specIds;changed=true}
    if(d.stage&&d.stage!==taskStage(plan,t)){edit.stage=d.stage;changed=true}
    if(d.task.trim()!==t.task.trim()){edit.task=d.task;changed=true}
    if(d.expectedOutput.trim()!==t.expectedOutput.trim()){edit.expectedOutput=d.expectedOutput;changed=true}
    if(d.skip!==t.skip||(d.skip&&d.skipReason.trim()!==(t.skipReason??"").trim())){edit.skip=d.skip;if(d.skip)edit.skipReason=d.skipReason;changed=true}
    const before=cleanSubtasks(t.subtasks),after=cleanSubtasks(d.skip?[]:d.subtasks);
    if(before.length!==after.length||before.some((s,i)=>s!==after[i])){edit.subtasks=after;changed=true}
    if(changed)edits.push(edit);
  }
  return edits;
}
/** Why the editor cannot save yet (null when it can): somebody has to work, a skip needs its reason and a task its text. */
export function draftProblem(drafts:Record<string,TaskDraft>):"nobodyWorks"|"missingTask"|"missingReason"|null{
  const all=Object.values(drafts);
  if(all.length>0&&all.every(d=>d.skip))return "nobodyWorks";
  if(all.some(d=>!d.skip&&!d.task.trim()))return "missingTask";
  if(all.some(d=>d.skip&&!d.skipReason.trim()))return "missingReason";
  return null;
}

/** Whether the plan can be approved now: it is a draft, and nothing is already running in the department. */
export function canApprove(plan:Plan|null|undefined,flowUnfinished:boolean):boolean{return !!plan&&plan.status==="draft"&&!flowUnfinished}

/** Which plan the card shows: a draft always; a running or finished one until the user closes it. */
export function visiblePlan(c:CoordinatorState|null|undefined,closed:string|null):Plan|null{
  const p=c?.plan;
  if(!p)return null;
  if(p.status==="draft"||p.status==="approved"||p.status==="running")return p;
  return p.id===closed?null:p;
}

/** True when a department has a draft waiting (the status of all departments uses the engine's `planDraft`). */
export const hasDraft=(c:CoordinatorState|null|undefined)=>c?.plan?.status==="draft";
