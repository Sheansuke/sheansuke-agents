/** One saved run (see `activity.rs`): a direct-chat reply or a flow step that kept its run details. */
export type ActivityRow={
  source:"chat"|"flow";
  /** ISO instant (UTC). */
  at:string;
  departmentId:string|null;departmentName:string|null;
  agentId:string;agentName:string;
  provider:string;runtime:string|null;
  /** The model the provider reported, else the one requested; null when neither is known. */
  model:string|null;
  ok:boolean;elapsedMs:number;
  /** Tokens the provider reported; null when it reported none. Each count is null when not reported. */
  usage:{input:number|null;output:number|null;cacheRead:number|null;cacheWrite:number|null;derived:boolean}|null};
/** What is known to be missing from the rows, so the screen never implies a complete history. */
export type ActivityCoverage={chatRepliesWithoutDetails:number;flowStepsWithoutDetails:number;truncated:boolean};
export type ActivityData={rows:ActivityRow[];coverage:ActivityCoverage};
