/** Same shapes as modules/orchestration/flow_store.rs and core.rs (camelCase JSON). Phase D.1. */
export type FlowStatus="running"|"failed"|"interrupted"|"done"|"stopped";
/** "waitingApproval" is shown while the step's agent waits for an approval (the engine adds it to the view). */
export type FlowStepStatus="pending"|"running"|"waitingApproval"|"done"|"failed"|"skipped"|"stopped";
export type FlowStep={position:number;agentId:string;agentName:string;provider:string;status:FlowStepStatus;result:string|null;error:string|null;
  /** Configuration the last attempt used (name, provider, model, effort, instructions, skills). */
  snapshot:{model?:string|null;effort?:string|null;instructions?:string;skills?:string[]}|null;steering:string;attempts:number;startedAt:string|null;finishedAt:string|null};
export type Flow={id:string;departmentId:string;conversationId:string;mode:"simulated"|"live";language:"es"|"en";request:string;references:string[];status:FlowStatus;error:string|null;revision:number;createdAt:string;updatedAt:string;steps:FlowStep[]};
/** Present agents of the department: the active ones in order (position 1..n), then the inactive ones (position null). */
export type FlowOrderEntry={agentId:string;name:string;provider:string;position:number|null};
