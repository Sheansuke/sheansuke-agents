/** Run details of one agent turn, as the engine stores them (modules/agents-chat/run_record.rs). Never filled in by the UI. */
export type RunUsage={input:number|null;output:number|null;cacheRead:number|null;cacheWrite:number|null;
  /** The app computed these from the provider's running total (Codex continued sessions). */
  derived:boolean;
  /** How the provider counts input tokens: Claude leaves cache reads out, Codex counts them in. */
  inputCounts:"excludesCache"|"includesCache"|null};
export type SkillDelivery="full"|"catalogOnly"|"onDemand"|"omitted";
export type RunSkill={name:string;origin:string;delivery:SkillDelivery};
export type RunRecord={provider:string;runtime?:string|null;requestedModel:string|null;requestedEffort:string|null;reportedModel:string|null;
  elapsedMs:number;ok:boolean;usage:RunUsage|null;instructionsChars:number;
  /** Characters; null = no limit. */
  skillsBudget:number|null;skills:RunSkill[];
  /** Enabled guardrails of the department and of the agent added to the turn, and the characters they add (0 in older records). */
  guardrailsDepartment:number;guardrailsAgent:number;guardrailsChars:number};
/** Where a value comes from. "none": the provider did not give it (shown as "—", never as 0). */
export type Source="measured"|"reported"|"derived"|"requested"|"none";
