/** Pure logic of the Tasks view (no React). Tests: node --experimental-strip-types --test modules/tasks/ui/logic.test.ts */
import type {BoardColumnId,BoardItem,FileChange,FileChangeKind,InboxCard,Lane,TaskFilter,TaskItem,TaskStep,TasksView} from "./types";

export const FILTERS:readonly TaskFilter[]=["all","attention","running","done"];
export const PAGE_SIZE=50;

/** Evidence available in the task record. File entries are operations, not a count of distinct files. */
export function reviewEvidence(steps:readonly Pick<TaskStep,"status">[],files:readonly Pick<FileChange,"undone">[]){
  return {
    done:steps.filter(s=>s.status==="done").length,
    failed:steps.filter(s=>s.status==="failed").length,
    skipped:steps.filter(s=>s.status==="skipped"||s.status==="stopped").length,
    remaining:steps.filter(s=>s.status==="pending"||s.status==="running"||s.status==="waitingApproval").length,
    fileActions:files.filter(f=>!f.undone).length,
    undone:files.filter(f=>f.undone).length,
  };
}

/** The key the copy is looked up with: the family, and for a pause which one ("pausedApproval"…). */
export type StatusKey="pending"|"running"|"pausedApproval"|"pausedAnswer"|"pausedError"|"pausedNoFiles"|"pausedInterrupted"|"done"|"stopped"|"notRun";
export function statusKey(task:Pick<TaskItem,"status"|"pause">):StatusKey{
  if(task.status!=="paused")return task.status;
  return task.pause==="approval"?"pausedApproval":task.pause==="needsAnswer"?"pausedAnswer":task.pause==="noFiles"?"pausedNoFiles":task.pause==="interrupted"?"pausedInterrupted":"pausedError";
}

/** Engine times are UTC "YYYY-MM-DD HH:MM:SS" (SQLite CURRENT_TIMESTAMP). null when missing or not a time. */
export function parseEngineTime(text:string|null|undefined):number|null{
  if(!text)return null;
  const match=/^(\d{4})-(\d{2})-(\d{2})[ T](\d{2}):(\d{2}):(\d{2})/.exec(text);
  if(!match)return null;
  const ms=Date.UTC(+match[1],+match[2]-1,+match[3],+match[4],+match[5],+match[6]);
  return Number.isFinite(ms)?ms:null;
}
/** How long a step took (finished - started); null when it has not both times or the clock went backwards. */
export function durationMs(start:string|null|undefined,end:string|null|undefined):number|null{
  const a=parseEngineTime(start),b=parseEngineTime(end);
  return a===null||b===null||b<a?null:b-a;
}
export function formatDuration(ms:number):string{
  const seconds=Math.round(ms/1000);
  if(seconds<60)return `${seconds} s`;
  const minutes=Math.floor(seconds/60);
  if(minutes<60)return `${minutes} min${seconds%60?` ${seconds%60} s`:""}`;
  const hours=Math.floor(minutes/60);
  return `${hours} h${minutes%60?` ${String(minutes%60).padStart(2,"0")} min`:""}`;
}
/** "just now", "5 min ago", "2 h ago", then the date. */
export function relativeTime(ms:number|null,now:number,language:"es"|"en"):string{
  if(ms===null)return "";
  const es=language==="es";
  const minutes=Math.max(0,Math.round((now-ms)/60000));
  if(minutes<1)return es?"hace instantes":"just now";
  if(minutes<60)return es?`hace ${minutes} min`:`${minutes} min ago`;
  const hours=Math.round(minutes/60);
  if(hours<24)return es?`hace ${hours} h`:`${hours} h ago`;
  const days=Math.round(hours/24);
  if(days===1)return es?"ayer":"yesterday";
  return new Date(ms).toLocaleDateString(es?"es":"en",{day:"numeric",month:"short"});
}

/** Adds an older page to what is shown, without repeating a task a refresh already brought (new tasks only arrive at the top, so
 *  the offset can only drift towards duplicates, never towards a hole). */
export function appendPage(current:TaskItem[],next:TaskItem[]):TaskItem[]{
  const seen=new Set(current.map(t=>t.id));
  return [...current,...next.filter(t=>!seen.has(t.id))];
}
/** A refreshed first page replaces the same tasks and goes first; older pages already loaded stay below it. */
export function mergeFirstPage(current:TaskItem[],first:TaskItem[]):TaskItem[]{
  const fresh=new Set(first.map(t=>t.id));
  return [...first,...current.filter(t=>!fresh.has(t.id))];
}

/** Steps grouped by stage, in order: the steps of a stage work at the same time. */
export function groupStages(steps:TaskStep[]):{stage:number;steps:TaskStep[]}[]{
  const stages=new Map<number,TaskStep[]>();
  for(const step of [...steps].sort((a,b)=>a.stage-b.stage||a.position-b.position)){const list=stages.get(step.stage)??[];list.push(step);stages.set(step.stage,list)}
  return [...stages.entries()].map(([stage,list])=>({stage,steps:list}));
}

export type FileCounts={created:number;edited:number;deleted:number;moved:number;folder:number;total:number;undone:number};
/** Counts of the file changes of one step (or of all the task without `step`). */
export function fileCounts(files:FileChange[],step?:number):FileCounts{
  const counts:FileCounts={created:0,edited:0,deleted:0,moved:0,folder:0,total:0,undone:0};
  for(const file of files){
    if(step!==undefined&&file.step!==step)continue;
    counts[file.kind as FileChangeKind]+=1;counts.total+=1;if(file.undone)counts.undone+=1;
  }
  return counts;
}

/** The first line of an agent's reply, without Markdown marks: what a collapsed step shows when it has no summary. */
export function firstLine(text:string|null|undefined,max=140):string{
  const line=(text??"").split("\n").map(l=>l.replace(/^[#>*\-\s]+/,"").replace(/[*_`]/g,"").trim()).find(Boolean)??"";
  return line.length<=max?line:`${line.slice(0,max-1).trimEnd()}…`;
}
/** Whether the open task still changes by itself (so it is refreshed while it is open). */
export const isLive=(task:Pick<TaskItem,"status">)=>task.status==="running"||task.status==="paused"||task.status==="pending";

/** How a step's checklist stands, counting only what the agent reported. */
export function subtaskSummary(subtasks:{state:string}[]){
  const count=(state:string)=>subtasks.filter(s=>s.state===state).length;
  return {total:subtasks.length,done:count("done"),failed:count("failed"),notReported:count("notReported"),pending:count("pending")};
}

// ---------------------------------------------------------------------------------------------------------------
// Board (Kanban view). Pure helpers; the columns come from the engine, nothing here decides a status.

export const VIEW_KEY="tasks-view";
/** The saved choice between the list and the board (app-wide, not per department). */
export function loadView(storage:Pick<Storage,"getItem">|null|undefined):TasksView{
  try{const view=storage?.getItem(VIEW_KEY);return view==="list"||view==="proposals"||view==="backlog"||view==="queue"?view:"board"}catch{return "board"}
}
export function saveView(storage:Pick<Storage,"setItem">|null|undefined,view:TasksView){try{storage?.setItem(VIEW_KEY,view)}catch{/* private mode: the choice lasts this session */}}

/** "inbox" is not a task status: it holds what outside tools left waiting. It is only shown when something waits. */
export type BoardTab=BoardColumnId|"inbox";
export const BOARD_ORDER:readonly BoardTab[]=["inbox","approve","running","attention","done","closed"];
export const BOARD_PER_COLUMN=20;
export const BOARD_DONE_STEP=20;
export function visibleTabs(inbox:readonly InboxCard[]):BoardTab[]{return BOARD_ORDER.filter(t=>t!=="inbox"||inbox.length>0)}
/** In a narrow window one column is shown at a time: the first that needs the user, else what is moving, else Done. */
export function defaultTab(counts:Partial<Record<BoardTab,number>>):BoardTab{
  for(const tab of ["attention","approve","inbox","running"] as const)if((counts[tab]??0)>0)return tab;
  return "done";
}

/** The one action a card offers (the rest, Stop included, is in the task's detail). Every one is an action that already exists. */
export type PrimaryAction={kind:"openPlan"}|{kind:"openQuestion"}|{kind:"openApproval"}|{kind:"retry";flowId:string;position?:number}|null;
export function primaryAction(task:Pick<BoardItem,"status"|"pause"|"reason"|"actions"|"flowId"|"paused">):PrimaryAction{
  if(task.status==="pending"&&task.actions.includes("openPlan"))return {kind:"openPlan"};
  if(task.status!=="paused")return null;
  if(task.pause==="approval")return task.actions.includes("openApproval")?{kind:"openApproval"}:null;
  if(task.pause==="needsAnswer")return task.actions.includes("openQuestion")?{kind:"openQuestion"}:null;
  if(!task.flowId||!task.actions.includes("retry"))return null;
  // One step waiting: retry that one. Several (a parallel stage): retry them all, as the list's "Retry all" does.
  const waiting=task.paused.filter(p=>p.actions.includes("retry"));
  return waiting.length===1?{kind:"retry",flowId:task.flowId,position:waiting[0].position}:{kind:"retry",flowId:task.flowId};
}

/** The steps of a card grouped by stage (the agents of one stage work at the same time). */
export function laneStages(lanes:readonly Lane[]|undefined):Lane[][]{
  const stages=new Map<number,Lane[]>();
  for(const lane of [...(lanes??[])].sort((a,b)=>a.stage-b.stage||a.position-b.position)){const list=stages.get(lane.stage)??[];list.push(lane);stages.set(lane.stage,list)}
  return [...stages.values()];
}

/** Which cards changed column since the last read (to highlight them once); new cards are not "moved". */
export function movedCards(before:ReadonlyMap<string,string>,now:ReadonlyMap<string,string>):string[]{
  return [...now.entries()].filter(([id,column])=>before.has(id)&&before.get(id)!==column).map(([id])=>id);
}
/** The key a card is known by: a task id is unique inside its department only. */
export const cardKey=(item:{departmentId:string;id:string})=>`${item.departmentId}/${item.id}`;

/** A plan the coordinator drafted that still waits for the user: its detail offers the plan's own actions (approve, edit, ask, discard). */
export const isPlanDraft=(task:Pick<TaskItem,"status"|"reason"|"planId">)=>task.status==="pending"&&task.reason==="planDraft"&&!!task.planId;
