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
