/** Same shapes as modules/orchestration/task_store.rs and the file changes of modules/agent-files/undo.rs (camelCase JSON).
 *  A task is a READ-ONLY view over a plan or a flow: nothing here is stored by the UI. */
export type TaskStatus="pending"|"running"|"paused"|"done"|"stopped"|"notRun";
export type TaskPause="approval"|"error"|"noFiles"|"interrupted";
/** The existing actions that continue a task. "retry" runs a step again with the original task and the earlier results; it is never "resume". */
export type TaskAction="openPlan"|"stop"|"openApproval"|"retry"|"skip"|"accept"|"viewResult"|"undo";
import type {RunRecord} from "../../run-details";
export type StepAction="retry"|"skip"|"accept";
export type TaskFilter="all"|"attention"|"running"|"done";
/** A step that waits for the user's decision. */
export type PausedStep={position:number;stage:number;agentName:string;kind:"error"|"noFiles"|"interrupted";error:string|null;actions:StepAction[]};
export type WaitingApproval={agentName:string;op:string;path:string};
export type TaskItem={
  /** plan.id when the coordinator made a plan, else flow.id. */
  id:string;source:"plan"|"flow";departmentId:string;title:string;mode:"simulated"|"live";
  /** A one-line plan: it looks like a normal task. */
  direct:boolean;
  status:TaskStatus;pause:TaskPause|null;
  /** Stable code of the reason: planDraft, running, approval, error, noFiles, interrupted, done, stopped, discarded, superseded, starting. */
  reason:string;actions:TaskAction[];attention:boolean;
  /** Raw error text (or engine code) of the first paused step. */
  detail:string|null;
  planId:string|null;planStatus:string|null;flowId:string|null;flowStatus:string|null;
  stepsTotal:number;stepsDone:number;
  /** What the plan gave the steps, and how many the agents REPORTED done or failed (the current attempt of each step; never inferred). */
  subtasksTotal:number;subtasksDone:number;subtasksFailed:number;
  stages:number;currentStage:number|null;
  working:string[];paused:PausedStep[];waiting:WaitingApproval[];
  /** Other departments running a flow now over a folder this one also uses. */
  alsoRunningIn:string[];
  createdAt:string;updatedAt:string;finishedAt:string|null};
export type TaskList={items:TaskItem[];total:number;offset:number;limit:number;hasMore:boolean};
export type TaskStepStatus="pending"|"running"|"waitingApproval"|"done"|"failed"|"skipped"|"stopped";
/** pending: the step still works and has not reported it; notReported: the step ended without reporting it (never counted as done). */
export type SubtaskState="pending"|"done"|"failed"|"notReported";
export type Subtask={id:number;text:string;state:SubtaskState;note:string|null;reportedAt:string|null};
export type TaskStep={subtasks:Subtask[];position:number;stage:number;agentId:string;agentName:string;provider:string;status:TaskStepStatus;summary:string|null;error:string|null;
  /** Only the last attempt's text survives a retry. */
  attempts:number;startedAt:string|null;finishedAt:string|null;model:string|null;effort:string|null;
  task:{task:string;expectedOutput?:string;uses?:string[]}|null;steering:string;result:string|null;
  /** Run details of the latest attempt, recorded by the engine (null: none, e.g. simulated or not run yet). */
  run?:RunRecord|null};
export type FileChangeKind="created"|"edited"|"deleted"|"moved"|"folder";
export type FileChange={entryId:string;step:number|null;kind:FileChangeKind;path:string;to?:string;undone:boolean};
export type TaskPlan={id:string;goal:string;summary:string;revision:number;status:string;file:string|null;direct:boolean;
  tasks:{agentId:string;agentName:string;task:string;expectedOutput:string;skip:boolean;skipReason?:string|null;subtasks?:string[]}[];assumptions:string[];risks:string[];suggestions:string[]};
export type TaskDetail={task:TaskItem;request:string;references:string[];conversationId:string|null;startMessageId:string|null;plan:TaskPlan|null;steps:TaskStep[];files:FileChange[];language:"es"|"en"|null};
