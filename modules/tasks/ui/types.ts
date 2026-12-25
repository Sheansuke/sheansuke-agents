/** Same shapes as modules/orchestration/task_store.rs and the file changes of modules/agent-files/undo.rs (camelCase JSON).
 *  A task is a READ-ONLY view over a plan or a flow: nothing here is stored by the UI. */
export type TaskStatus="pending"|"running"|"paused"|"done"|"stopped"|"notRun";
export type TaskPause="approval"|"needsAnswer"|"error"|"noFiles"|"interrupted";
/** The existing actions that continue a task. "retry" runs a step again with the original task and the earlier results; it is never "resume". */
export type TaskAction="openPlan"|"openQuestion"|"stop"|"openApproval"|"retry"|"skip"|"accept"|"viewResult"|"undo";
import type {RunRecord} from "../../run-details";
export type StepAction="retry"|"skip"|"accept";
export type TaskFilter="all"|"attention"|"running"|"done";
/** A step that waits for the user's decision. */
export type PausedStep={position:number;stage:number;agentName:string;kind:"error"|"noFiles"|"interrupted";error:string|null;actions:StepAction[]};
export type WaitingApproval={agentName:string;op:string;path:string;command?:string};
export type TaskItem={
  /** plan.id when the coordinator made a plan, flow.id without one, or the id of the question a request waits for. */
  id:string;source:"plan"|"flow"|"blocker";departmentId:string;title:string;mode:"simulated"|"live";
  /** A one-line plan: it looks like a normal task. */
  direct:boolean;
  status:TaskStatus;pause:TaskPause|null;
  /** Stable code of the reason: planDraft, running, approval, needsAnswer, error, noFiles, interrupted, done, stopped, discarded, superseded, starting. */
  reason:string;actions:TaskAction[];attention:boolean;
  /** Raw error text (or engine code) of the first paused step. */
  detail:string|null;
  /** What the coordinator asked, for a request that waits for the answer (nothing ran yet). */
  question?:string;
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
export type TaskStep={subtasks:Subtask[];position:number;stage:number;agentId:string;agentName:string;provider:string;runtime?:string|null;status:TaskStepStatus;summary:string|null;error:string|null;
  /** Only the last attempt's text survives a retry. */
  attempts:number;startedAt:string|null;finishedAt:string|null;model:string|null;effort:string|null;
  task:{task:string;expectedOutput?:string;uses?:string[]}|null;steering:string;result:string|null;
  /** Run details of the latest attempt, recorded by the engine (null: none, e.g. simulated or not run yet). */
  run?:RunRecord|null};
export type FileChangeKind="created"|"edited"|"deleted"|"moved"|"folder";
export type FileChange={entryId:string;step:number|null;kind:FileChangeKind;path:string;to?:string;undone:boolean};
/** Same shapes as modules/tasks/impact.rs (camelCase JSON): the direct imports of the files a task recorded. Read only, on request. */
export type ImpactState="analyzed"|"unsupported"|"missing"|"outside"|"sensitive"|"link"|"tooBig"|"binary"|"unreadable";
export type ImpactResolution="resolved"|"notFound"|"blocked";
/** OBSERVED: a changed file contains this import (text found at `line`). */
export type ImpactDependency={specifier:string;resolution:ImpactResolution;target?:string;line:number;text:string;alsoChanged:boolean};
/** What the task's file log says it did to the file, and whether the file still matches the last write the log fingerprinted:
 *  "changedAfter" means someone changed it afterwards (evidence of that moment may be outdated); "unknown" means nothing can be said. */
export type ImpactChange="created"|"edited"|"deleted"|"moved";
export type ImpactFreshness="current"|"changedAfter"|"unknown";
export type ImpactFile={path:string;state:ImpactState;dependencies:ImpactDependency[];dependenciesTruncated:boolean;change?:ImpactChange;freshness?:ImpactFreshness};
/** POSSIBLE IMPACT: a file the task did not change imports `imports` (a changed file). The import is observed; its effect is not. */
export type ImpactDependent={path:string;specifier:string;line:number;text:string;imports:string};
export type ImpactScanReason="time"|"visited"|"reads"|"results"|"depth"|"unreadable"|"textLimit";
export type ImpactScan={complete:boolean;reason:ImpactScanReason|null;scanned:number;skipped:number;roots:number};
export type TaskImpact={files:ImpactFile[];omittedFiles:number;dependents:ImpactDependent[];scan:ImpactScan;supported:string[]};
/** Same shapes as modules/tasks/acceptance.rs (camelCase JSON). Acceptance is the USER's review of the plan's criteria: it is separate from the
 *  task's execution status, and only a current human review makes a criterion met or not met. */
export type AcceptanceStatus="pending"|"met"|"notMet";
export type EvidenceStaleReason="criterionChanged"|"retried"|"fileUndone"|"fileGone"|"commandGone";
/** A fact the ENGINE recorded (a file change or a command run) that an agent's statement named explicitly. */
export type AcceptanceFact={id:string;kind:"automatic";type:"file"|"command"|null;subject:string|null;
  facts:{change?:string;step?:number|null;status?:string;exitCode?:number|null;agent?:string}|null;stale:boolean;staleReason:EvidenceStaleReason|null};
/** What an AGENT said about the criterion (not a result), with the recorded facts it named. */
export type AcceptanceClaim={id:string;kind:"agentClaim";step:number;agent:string|null;claim:"met"|"notMet";note:string|null;createdAt:string;stale:boolean;staleReason:EvidenceStaleReason|null;evidence:AcceptanceFact[]};
/** A review stays current only while the criterion keeps its wording and its CURRENT evidence is the one the user saw (engine rule, acceptance.rs). */
export type ReviewStaleReason="criterionChanged"|"evidenceChanged";
export type AcceptanceReview={verdict:"met"|"notMet";note:string|null;reviewedAt:string;stale:boolean;staleReason:ReviewStaleReason|null};
/** An earlier verdict and why it stopped counting. */
export type ReviewHistoryEntry={verdict:"met"|"notMet";note:string|null;reviewedAt:string;endedAt:string;endedReason:"replaced"|"reset"|ReviewStaleReason};
/** An image the user attached or imported (modules/tasks/artifacts.rs). `verified` is what the engine computed or checked from the stored bytes; the name is declared.
 *  Nothing about the code state is claimed: `validity` is "unknown" unless something provable (a retry, an undone source, a changed criterion, a removal) makes it "stale". */
export type ArtifactStaleReason="removed"|"criterionChanged"|"retried"|"fileUndone"|"fileGone";
export type ArtifactOrigin="manualUpload"|"taskFile";
export type TaskArtifact={id:string;verified:{sha256:string;bytes:number;width:number;height:number;format:"png"|"jpeg"|"webp"|"gif";mime:string;addedAt:string;origin:ArtifactOrigin;step:number|null};
  declared:{name:string};sourcePath:string|null;linkedAt:string|null;removed:boolean;validity:"unknown"|"stale";staleReason:ArtifactStaleReason|null};
/** An image file the file log recorded for this task's flow, offered for import. */
export type ArtifactCandidate={entryId:string;name:string;path:string;step:number|null;change:string};
export type TaskArtifacts={total:number;unlinked:TaskArtifact[];candidates:ArtifactCandidate[];limits:{maxBytes:number;maxSide:number;formats:string[]}};
export type ArtifactContent={id:string;mime:string;bytes:number;dataUrl:string};
export type AcceptanceCriterion={id:string;number:number;text:string;version:number;status:AcceptanceStatus;review:AcceptanceReview|null;history:ReviewHistoryEntry[];artifacts:TaskArtifact[];/** Send it back with a review: the engine refuses the review when the evidence changed since. */evidenceFingerprint:string;agentClaim:"met"|"notMet"|null;evidenceCount:number;claims:AcceptanceClaim[]};
export type AcceptanceSummary={total:number;met:number;notMet:number;pending:number;withoutEvidence:number};
/** `supported:false`: the task has no plan (a direct flow), so it has no criteria. `started:false`: nothing ran yet, so nothing can be reviewed. */
export type TaskAcceptance={criteria:AcceptanceCriterion[];summary:AcceptanceSummary;supported?:boolean;started?:boolean;artifacts?:TaskArtifacts};
export type TaskPlan={id:string;goal:string;summary:string;revision:number;status:string;file:string|null;direct:boolean;
  tasks:{agentId:string;agentName:string;task:string;expectedOutput:string;skip:boolean;skipReason?:string|null;subtasks?:string[]}[];assumptions:string[];risks:string[];suggestions:string[];
  /** Acceptance criteria approved with the plan (none for plans made before the feature). */
  criteria?:{id:string;text:string;version:number}[]};
/** Checkout selected when the flow started. Historical tasks may have no snapshot. */
export type TaskGitContext={projectId:string|null;worktreeId:string|null;status:"selected"|"unavailable"|"unselected";location:{
  repoName:string;repoRoot:string;worktreeName:string|null;worktreePath:string;branch:string|null;baseCommit:string|null;detached:boolean;
}|null};
export type TaskDetail={task:TaskItem;request:string;references:string[];conversationId:string|null;startMessageId:string|null;plan:TaskPlan|null;steps:TaskStep[];files:FileChange[];language:"es"|"en"|null;gitContext?:TaskGitContext|null};

/** The board (Kanban view): the same tasks of EVERY department, grouped by their derived status (engine: task_store::board_in).
 *  A column is never stored and a card is never moved by hand: it moves when the task's own status changes. */
export type TasksView="list"|"board"|"proposals"|"backlog"|"queue";
export type BoardColumnId="approve"|"running"|"attention"|"done"|"closed";
/** One step as a card shows it (no instruction, result or error text). */
export type Lane={position:number;stage:number;agentName:string;provider:string;runtime?:string|null;model:string|null;status:TaskStepStatus};
export type BoardItem=TaskItem&{lanes?:Lane[];
  /** The outside tool (inbound MCP) that sent the request this task answers. */
  via?:string;departmentName?:string};
export type BoardColumn={id:BoardColumnId;total:number;items:BoardItem[];hasMore:boolean};
/** A request an outside tool left in a department's Inbox: not a task yet (accepting it sends it to the coordinator). */
export type InboxCard={id:string;departmentId:string;departmentName:string;title:string;excerpt:string;tokenName:string;createdAt:string};
export type Board={columns:BoardColumn[];departments:number;inbox:InboxCard[]};

/** Same shapes as modules/tasks/impact_ai.rs (camelCase JSON). The preview is what an analysis WOULD send; reading it uses no provider. */
export type AiProvider={id:string;models:string[]|null;efforts:string[]};
export type AiContext={text:string;instructions:string;sections:{id:"criteria"|"files"|"commands";found:number;included:number}[];chars:number;truncated:boolean;redactions:number;withheldFiles:number;hash:string};
export type AiFinding={title:string;detail:string;certainty:"observed"|"possible"|"unknown";references:{type:"file"|"criterion"|"command";id:string}[];downgraded:boolean};
export type AiAnalysis={summary:string;findings:AiFinding[];limits:string[];rejectedReferences:number;droppedFindings:number};
export type AiLatest={provider:string;model:string|null;effort:string|null;simulated:boolean;createdAt:string;contextHash:string;validity:"current"|"outdated"|"unknown";analysis:AiAnalysis|null};
export type AiPreview={context:AiContext;providers:AiProvider[];latest:AiLatest|null;simulated:boolean;running:boolean;canRun:boolean};
