/** One saved run (see `activity.rs`): a direct-chat reply or a flow step that kept its run details. */
export type ActivityRow={
  source:"chat"|"flow";
  /** ISO instant (UTC). */
  at:string;
  departmentId:string|null;departmentName:string|null;
  /** "ran": the flow or department chat the run happened in. "current": a private chat, which moves with its agent, so it
   *  counts under the agent's current department. Missing in data from older builds (treated as "ran"). */
  departmentFrom?:"ran"|"current";
  agentId:string;agentName:string;
  /** The agent no longer exists (deleted for good); its name is the one saved with the run. */
  agentDeleted?:boolean;
  provider:string;runtime:string|null;
  /** The model the provider reported, else the one requested; null when neither is known. */
  model:string|null;
  ok:boolean;elapsedMs:number;
  /** Tokens the provider reported; null when it reported none. Each count is null when not reported. */
  usage:{input:number|null;output:number|null;cacheRead:number|null;cacheWrite:number|null;derived:boolean}|null};
/** What is known to be missing from the rows, so the screen never implies a complete history. */
export type ActivityCoverage={chatRepliesWithoutDetails:number;flowStepsWithoutDetails:number;truncated:boolean};
export type ActivityData={rows:ActivityRow[];coverage:ActivityCoverage};

/** What `outcomes.rs` answers: the tasks STARTED in a period, with every denominator. Seconds are whole seconds; null means unknown, never zero. */
export type Stats={n:number;min:number;median:number;p90:number;max:number};
export type InterventionKind="planApproval"|"commandApproval"|"deliveryAction"|"commandRejection"|"reviewRejection"|"steering"|"retry"|"skip"|"continue"|"stop";
export type KindCounts=Record<InterventionKind,number>;
export type Outcomes={
  since:string|null;department:string|null;limit:number;truncated:boolean;
  tasks:{started:number;withCriteria:number;withoutCriteria:number;accepted:number;awaiting:number;awaitingFinished:number;reopened:number;closed:number};
  acceptance:{elapsedSeconds:Stats|null;reviewLagSeconds:Stats|null;agentMs:Stats|null;
    excluded:{withoutCriteria:number;awaiting:number;inconsistentDates:number};acceptedBeforeFlowEnd:number;agentTimeMissing:number};
  firstReview:{accepted:number;first:number;afterRejection:number;afterRevalidation:number;experimental:boolean};
  interventions:{since:string|null;closedTasks:number;counted:number;partialHistory:number;lostEvents:number;unverified:number;stillOpen:number;total:number;
    perTask:{mean:number;median:number;max:number;withNone:number}|null;byKind:KindCounts;
    excluded:{commandAutomatic:number;commandExpired:number;deliveryQuery:number;automaticNote:number};commandWait:{tasks:number;ms:number}};
  providers:{provider:string;tasks:number;accepted:number;steps:number}[];multiProvider:number;
  departments:{id:string;name:string|null;tasks:number}[]};
export type OutcomeFilter="accepted"|"awaiting"|"withoutCriteria"|"interventions"|"partial";
export type OutcomeTask={id:string;flowId:string;departmentId:string;departmentName:string|null;title:string;status:string;
  createdAt:string;finishedAt:string|null;acceptedAt:string|null;criteria:number;reopened:boolean;
  elapsedSeconds:number|null;reviewLagSeconds:number|null;agentMs:number|null;steps:{ran:number;timed:number};
  providers:{provider:string;steps:number}[];interventions:{total:number;byKind:KindCounts;complete:boolean;coverage:"complete"|"beforeJournal"|"lostEvents"|"unknown"};
  firstReview:"first"|"afterRejection"|"afterRevalidation"|null};
export type OutcomeTasks={items:OutcomeTask[];total:number;offset:number;limit:number;hasMore:boolean;truncated:boolean;filter:string};
