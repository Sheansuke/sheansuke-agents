import type {CoordinatorState,CoordinatorStep,Flow,FlowStep,Plan} from "./types";

/** A delayed plan.notDraft can arrive after auto-start completed this exact plan. That conflict is stale, not a failed answer. */
export function isStaleAutoPlanConflict(error:string|null|undefined,c:CoordinatorState|null|undefined):boolean{
  return error==="plan.notDraft"&&!!c?.planAuto&&c.plan?.status==="done";
}

/** What the status dock above the chat composer says: every status card of the general chat (approvals, the flow,
 * failures and pauses, the planning turn, the settled plan) is summarised in one line; the floating panel holds the
 * detail. A draft plan waiting for approval is not here: it keeps its own card (see PlanCard). Pure so it is testable. */
export type DockItem=
  | {kind:"approvals";count:number}
  | {kind:"failed";done:number;total:number;agents:string[];noFiles:boolean;interrupted:boolean}
  | {kind:"running";done:number;total:number;agents:string[];stage:number|null;stages:number}
  | {kind:"planning";step:CoordinatorStep|null;elapsed:number|null}
  | {kind:"consolidating";coordinator:string}
  | {kind:"planError"}
  | {kind:"finished";done:number;total:number;status:"done"|"stopped"}
  | {kind:"plan";status:Exclude<Plan["status"],"draft">;stages:number};
export type DockTone="urgent"|"busy"|"calm";
export type DockSummary={primary:DockItem;/** Other items the panel holds besides the primary one. */extra:number;tone:DockTone;items:DockItem[]};

/** What turns.ts's flowProgress says about the flow (passed in so this file stays free of runtime imports and testable). */
export type DockProgress={done:number;total:number;working:FlowStep[];stage:number|null;stages:number};
export type DockInput={
  flow:Flow|null|undefined;
  /** flowProgress(flow), when there is a flow. */
  progress:DockProgress|null;
  /** The plan the chat shows (visiblePlan), draft or not. */
  plan:Plan|null;
  coordinator:CoordinatorState|null|undefined;
  planError?:string;
  approvals?:number;
  /** A finished flow the user closed. */
  closedFlow?:string|null;
};

/** The stages of a plan (its layout). */
export const planStageCount=(plan:Plan):number=>plan.layout.filter(stage=>stage.length>0).length;

/** Items in priority order: what needs the user first, then what is going on, then what is settled. */
export function dockItems({flow,progress,plan,coordinator,planError,approvals=0,closedFlow=null}:DockInput):DockItem[]{
  const items:DockItem[]=[];
  if(approvals>0)items.push({kind:"approvals",count:approvals});
  if(flow&&progress&&(flow.status==="failed"||flow.status==="interrupted")){
    const p=progress!;
    const failed=flow.steps.filter(s=>s.status==="failed");
    items.push({kind:"failed",done:p.done,total:p.total,agents:failed.map(s=>s.agentName),
      noFiles:failed.length>0&&failed.every(s=>s.error==="flow.noFiles"),interrupted:flow.status==="interrupted"});
  }else if(flow&&progress&&flow.status==="running"&&flow.consolidation&&["pending","running"].includes(flow.consolidation.status)){
    items.push({kind:"consolidating",coordinator:flow.consolidation.coordinatorName});
  }else if(flow&&progress&&flow.status==="running"){
    const p=progress!;
    items.push({kind:"running",done:p.done,total:p.total,agents:p.working.filter(s=>s.status!=="failed").map(s=>s.agentName),stage:p.stage,stages:p.stages});
  }
  if(coordinator?.busy)items.push({kind:"planning",step:coordinator.step??null,elapsed:coordinator.elapsed??null});
  // A failure to approve or edit a draft stays on the draft card; the dock reports the coordinator's own failures.
  const coordinatorError=isStaleAutoPlanConflict(coordinator?.error,coordinator)?"":coordinator?.error;
  const operationError=isStaleAutoPlanConflict(planError,coordinator)?"":planError;
  if(!coordinator?.busy&&(coordinatorError||(operationError&&coordinator?.plan?.status!=="draft")))items.push({kind:"planError"});
  if(flow&&progress&&(flow.status==="done"||flow.status==="stopped")&&flow.id!==closedFlow){
    const p=progress!;
    items.push({kind:"finished",done:p.done,total:p.total,status:flow.status});
  }
  if(plan&&plan.status!=="draft")items.push({kind:"plan",status:plan.status,stages:planStageCount(plan)});
  return items;
}

const TONE:Record<DockItem["kind"],DockTone>={approvals:"urgent",failed:"urgent",planError:"urgent",running:"busy",planning:"busy",consolidating:"busy",finished:"calm",plan:"calm"};

export function dockSummary(input:DockInput):DockSummary|null{
  const items=dockItems(input);
  if(items.length===0)return null;
  // The tone is the most pressing of all the items, not only the one the line names.
  const tone=items.some(i=>TONE[i.kind]==="urgent")?"urgent":items.some(i=>TONE[i.kind]==="busy")?"busy":"calm";
  return {primary:items[0],extra:items.length-1,tone,items};
}
