/** Same shapes as modules/orchestration/flow_store.rs and core.rs (camelCase JSON). Phase D.1. */
export type FlowStatus="running"|"failed"|"interrupted"|"done"|"stopped";
/** "waitingApproval" is shown while the step's agent waits for an approval (the engine adds it to the view). */
export type FlowStepStatus="pending"|"running"|"waitingApproval"|"done"|"failed"|"skipped"|"stopped";
export type FlowConsolidation={coordinatorId:string;coordinatorName:string;status:"pending"|"running"|"done"|"failed"|"stopped"|"skipped";result:string|null;error:string|null;attempts:number};
export type FlowStep={position:number;
  /** Stage 1..k: steps of the same stage run at the same time (parallel stages). */
  stage:number;
  /** Very short summary the agent reported for the overall state. */
  summary?:string|null;agentId:string;agentName:string;provider:string;runtime?:string|null;status:FlowStepStatus;result:string|null;error:string|null;
  /** Configuration the last attempt used (name, provider, model, effort, instructions, skills). */
  snapshot:{model?:string|null;effort?:string|null;instructions?:string;skills?:string[]}|null;steering:string;attempts:number;startedAt:string|null;finishedAt:string|null;
  /** The task the approved plan gave this agent (a flow started from a plan). */
  task?:{task:string;expectedOutput?:string;uses?:string[]}|null};
export type Flow={planId?:string|null;plan?:{goal:string;summary:string;revision:number}|null;consolidation?:FlowConsolidation|null;id:string;departmentId:string;conversationId:string;mode:"simulated"|"live";language:"es"|"en";request:string;references:string[];status:FlowStatus;error:string|null;revision:number;createdAt:string;updatedAt:string;steps:FlowStep[];
  /** Set while the engine is about to continue an interrupted flow by itself: `at` is the moment (ms since the epoch), `positions` the steps it resumes, `held` the interrupted steps that wait for the user. */
  autoResume?:{at:number;positions:number[];held:number[]}|null};
/** Present agents of the department: the active ones in order (position 1..n, stage 1..k), then the inactive ones
 * (position and stage null). Agents with the same stage work at the same time. */
export type FlowOrderEntry={agentId:string;name:string;provider:string;runtime?:string|null;position:number|null;stage?:number|null};
/** The flow's stages: the agent ids of each stage, in order. A chain is one agent per stage. */
export type FlowStages=string[][];

/** Planning coordinator (modules/orchestration/plan_store.rs and coordinator.rs; camelCase JSON). */
export type PlanStatus="draft"|"approved"|"running"|"done"|"discarded"|"superseded";
export type PlanSpec={id:string;text:string};
export type PlanTask={specIds?:string[];isolate?:boolean;stage?:number;agentId:string;agentName:string;task:string;expectedOutput:string;uses:string[];skip:boolean;skipReason?:string|null;
  /** The task creates or changes files (the flow pauses and asks the user if the step ends without writing any). */
  producesFiles?:boolean;
  /** The agent's checklist, in order (numbered from 1 when the flow starts). Only a draft can change it; plans saved before have none. */
  subtasks?:string[]};
/** The stages the plan was made for: agents of one stage work at the same time. */
export type PlanLayout={agentId:string;name:string}[][];
/** An acceptance criterion the user approves with the plan (engine: modules/tasks/acceptance.rs). `version` grows when its wording changes. */
export type PlanCriterion={id:string;text:string;version:number};
/** One line of the user's edit of the whole list: an existing criterion keeps its id, a new one has none. */
export type PlanCriterionEdit={id?:string;text:string};
export type Plan={id:string;departmentId:string;conversationId:string;status:PlanStatus;revision:number;
  /** The user's request as agreed with the coordinator: what every agent receives as the original request. */
  request:string;goal:string;summary:string;layout:PlanLayout;tasks:PlanTask[];assumptions:string[];risks:string[];suggestions:string[];
  /** Acceptance criteria proposed by the coordinator and edited by the user in the draft. Plans saved before this feature have none. */
  criteria?:PlanCriterion[];
  specs?:PlanSpec[];
  /** A trivial request: a one-line plan to approve with one click. */
  direct:boolean;mode:"simulated"|"live";language:"es"|"en";references:string[];flowId:string|null;file:string|null;createdAt:string;updatedAt:string};
/** Advice about redundant agents (modules/orchestration/advice.rs). Always a judgment, never automatic. */
export type AdviceGroup={rule:"R3";label:"judgment";signature:string;provider:string;model:string|null;effort:string|null;members:{id:string;name:string;stage:number}[];source:string};
export type AdviceChange={id:string;createdAt:number;agentName:string;deactivated:{id:string;name:string}[]};
export type AdviceState={groups:AdviceGroup[];changes:AdviceChange[];locked:boolean};
export type AdvicePreview={signature:string;name:string;provider:string;model:string|null;effort:string|null;instructions:string;
  roleSkills:{from:string;name:string;description:string;chars:number}[];inheritedSkills:{from:string;name:string}[];deactivate:string[];stagesBefore:string[][];stagesAfter:string[][];locked:boolean};
/** Batches of configuration changes (modules/orchestration/config_batch.rs). `text` is the FULL text that would be written; `before` is what it replaces. */
export type ConfigProviderChoice={id:string;models:string[]|null;efforts:string[]};
/** Extra data of an agent.create change: what it would have and what the dropdowns offer (only providers the user enabled). */
/** `copiesFrom` is null for an agent of an empty department (created from scratch); `copiesFromNew` when the source is another new agent of the same proposal. */
export type ConfigAgentMeta={name:string;copiesFrom:string|null;copiesFromNew?:boolean;provider:string;model:string|null;effort:string|null;reason?:string|null;suggested:{provider:string|null;model:string|null;effort:string|null};available:ConfigProviderChoice[]};
/** `flags`: detector warnings on added text (URLs, commands...); a flagged change needs a second confirmation before Apply. */
export type ConfigChange={id:string;index:number;kind:string;label:string;dependsOn:number[];text:string|null;before:string|null;meta?:unknown;problems:string[];editable:string[];flags?:string[]};
export type ConfigPending={id:string;createdAt:number;stale:boolean;changes:ConfigChange[]};
/** `undoable`: nothing it touched changed after Apply. `restorable`: Undo is refused, but "Restore previous version" can propose the old Skill text back. */
export type ConfigApplied={id:string;appliedAt:number|null;labels:string[];undoable?:boolean;restorable?:boolean};
/** An Apply the app closed (or a rollback failed) half way: what was applied, what is left, and what may or may not have happened. */
export type ConfigInterrupted={id:string;createdAt:number;interruptedAt:number|null;applied:string[];todo:string[];uncertain:string[]};
export type ConfigBatchesState={enabled:boolean;pending:ConfigPending|null;applied:ConfigApplied[];locked:boolean;interrupted?:ConfigInterrupted|null};
/** What the coordinator is doing in its running turn (from its last tool call). `detail`: the Skill or agent it reads. */
export type CoordinatorStep={kind:"thinking"|"team"|"agent"|"files"|"skill"|"instructions"|"plan"|"question"|"config";detail:string|null};
/** A question of the coordinator about something indispensable (blocker_store.rs). While it is pending no agent can start on ITS request (others go on):
 * it is not an approval, a warning or a failure. */
export type PlanBlocker={id:string;status:"pending"|"resolved"|"cancelled";
  /** Goes up when the coordinator asks something different. */
  revision:number;conversationId:string;reason:string;question:string;needed:string;
  /** The request that waits. */
  request:string;mode:"simulated"|"live";agentName:string;
  /** The user's answer is recorded but no plan followed it yet (the turn ended before). */
  answered:boolean;createdAt:string;updatedAt:string};
/** What the engine says about planning in a department. */
export type CoordinatorState={
  /** The coordinator agent (an agent of the department with the role), or null: the scene shows the empty slot. */
  agentId:string|null;
  /** Planning is on (needs a coordinator): a message without @ goes to the coordinator instead of starting the flow. */
  enabled:boolean;
  /** A planning turn is running. */
  busy:boolean;
  /** While busy: the step it is on (null before its first tool call) and the seconds it has been running. */
  step?:CoordinatorStep|null;elapsed?:number|null;
  /** Why the last planning turn failed (an engine code or text), until the next one starts. */
  error:string|null;
  /** Planning turns finished since the engine started (a change tells the chat to reload). */
  turns:number;
  /** The draft waiting for the user, else the plan whose flow runs, else the latest finished one. */
  plan:Plan|null;
  /** The questions that wait for the user, oldest first (also while planning is off). */
  blockers?:PlanBlocker[];
  /** The flow has no active agent (the coordinator has nobody to plan with) and the department's inactive agents (never the coordinator) that could be activated. */
  noActiveAgents?:boolean;inactiveAgents?:{agentId:string;name:string}[];
  /** Autonomous mode 2 (off by default): the coordinator's draft starts without the user's click. Needs planning on. */
  autoRun?:boolean;
  /** Notices about redundant agents (null when planning is off). */
  advice?:AdviceState|null;
  /** The second switch (config_writes) and the batches of configuration changes (null when planning is off). */
  configBatches?:ConfigBatchesState|null;
  /** Flows that may start by themselves per hour in this department. */
  autoCap?:number;
  /** Why the draft on screen was NOT started automatically (an engine code such as plan.autoCap), if it was not. */
  autoNote?:string|null;
  /** The plan on screen was started by itself, not by the user's click. */
  planAuto?:boolean};
/** An edit of a task of a draft. */
export type PlanTaskEdit={specIds?:string[];stage?:number;agentId:string;task?:string;expectedOutput?:string;skip?:boolean;skipReason?:string;
  /** The whole new checklist (replaces the old one; an empty list removes them all). */
  subtasks?:string[]};
