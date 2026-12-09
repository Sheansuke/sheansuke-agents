/** Pure logic of the Tasks view (no React). Tests: node --experimental-strip-types --test modules/tasks/ui/logic.test.ts */
import type {FileChange,FileChangeKind,TaskFilter,TaskItem,TaskStep} from "./types";

export const FILTERS:readonly TaskFilter[]=["all","attention","running","done"];
export const PAGE_SIZE=50;

/** The key the copy is looked up with: the family, and for a pause which one ("pausedApproval"…). */
export type StatusKey="pending"|"running"|"pausedApproval"|"pausedError"|"pausedNoFiles"|"pausedInterrupted"|"done"|"stopped"|"notRun";
export function statusKey(task:Pick<TaskItem,"status"|"pause">):StatusKey{
  if(task.status!=="paused")return task.status;
  return task.pause==="approval"?"pausedApproval":task.pause==="noFiles"?"pausedNoFiles":task.pause==="interrupted"?"pausedInterrupted":"pausedError";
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
