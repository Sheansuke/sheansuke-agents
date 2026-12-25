/** Status of every department at once (pure logic, no React): what the switcher, the scene and the desktop
 * notifications show so a department can report its progress and its end while the user works in another one.
 * Tests: node --experimental-strip-types --test modules/agent-flow/ui/departments.test.ts */

export type FlowBriefStep={position:number;stage?:number;agentId:string;agentName:string;status:string;error:string|null;summary?:string|null};
/** A department's latest flow, without the request text or full results (GET /api/flows/summary). */
export type FlowBrief={id:string;status:"running"|"failed"|"interrupted"|"done"|"stopped";mode:"simulated"|"live";error:string|null;revision:number;updatedAt:string;
  total:number;done:number;
  /** Number of stages, and every step working now (several in a parallel stage). */
  stages?:number;working?:FlowBriefStep[];current:FlowBriefStep|null;failed:FlowBriefStep|null;delivery:{position:number;agentName:string;excerpt:string;cut:boolean}|null};
export type SummaryApproval={id:string;agentId:string;agentName:string;op:string;path:string;flowId?:string|null};
/** planDraft: the coordinator left a plan that waits for the user's decision. */
export type DepartmentSummary={departmentId:string;flow:FlowBrief|null;approvals:SummaryApproval[];planDraft?:boolean;
  /** The coordinator asked something indispensable: each request waits until the user answers its question. */
  blockers?:{id:string;revision:number;agentName:string;question:string}[];
  /** The coordinator's planning turns: how many finished since the engine started and the last error (null/absent: none yet). */
  planning?:{agentName:string|null;busy:boolean;turns:number;error:string|null}|null};

/** What a department reports, most urgent first: someone waits for an approval, the coordinator waits for an answer, a plan waits for the user's decision, its
 * flow stopped on a failure, it is working, or it finished and the user has not opened it since. A flow the user
 * stopped reports nothing. */
export type DepartmentSignal="approval"|"question"|"plan"|"failed"|"running"|"done";
export function signalOf(summary:DepartmentSummary,seenFlow:string|undefined):DepartmentSignal|null{
  if(summary.approvals.length)return "approval";
  if(summary.blockers?.length)return "question";
  if(summary.planDraft)return "plan";
  const flow=summary.flow;
  if(!flow)return null;
  if(flow.status==="failed"||flow.status==="interrupted")return "failed";
  if(flow.status==="running")return "running";
  if(flow.status==="done"&&seenFlow!==flow.id)return "done";
  return null;
}
/** Signals that ask the user to act or look (working is only informative). */
export const needsAttention=(signal:DepartmentSignal|null)=>signal==="approval"||signal==="question"||signal==="plan"||signal==="failed"||signal==="done";

/** Which finished flow of each department the user already saw (opened the department after it ended). */
export type SeenFlows=Record<string,string>;
/** The active department's finished flow counts as seen: its delivery is already on screen. Returns the same object
 * when nothing changes. */
export function markActiveSeen(seen:SeenFlows,summaries:DepartmentSummary[],active:string):SeenFlows{
  const flow=summaries.find(s=>s.departmentId===active)?.flow;
  if(!flow||flow.status==="running"||seen[active]===flow.id)return seen;
  return {...seen,[active]:flow.id};
}
/** First run with this feature: flows that had already finished are not announced as news. */
export function seedSeen(summaries:DepartmentSummary[]):SeenFlows{
  const seen:SeenFlows={};
  for(const s of summaries)if(s.flow&&s.flow.status!=="running")seen[s.departmentId]=s.flow.id;
  return seen;
}
