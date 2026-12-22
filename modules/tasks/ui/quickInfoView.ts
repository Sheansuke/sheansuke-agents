/** Pure rules of the office's Quick info (no React). Everything shown is read from records the engine already keeps:
 *  the derived tasks (`task_store`) and the queue view. Nothing here is stored or invented. */
import type {QueueEntry,QueueView} from "./backlogApi";
import type {TaskItem} from "./types";

export type ActiveTask=
  /** A task with its flow: stage and progress come from the engine's steps. */
  |{kind:"task";task:TaskItem;title:string}
  /** The queue's running entry before a task exists (the coordinator is still planning): only its stage is known. */
  |{kind:"entry";entry:QueueEntry};

/** The task to show: the one the queue is running, else a running one, else one paused for the person; else the queue entry that has no task yet. */
export function pickActive(items:readonly TaskItem[],queue:QueueView|null):ActiveTask|null{
  const running=queue?.running??null;
  if(running){
    const linked=items.find(item=>[running.taskId,running.planId,running.flowId].some(id=>!!id&&(item.id===id||item.planId===id||item.flowId===id)));
    // The queue keeps the title the person wrote; the task's own title carries the queue's "[queue …]" label.
    if(linked)return {kind:"task",task:linked,title:running.title};
  }
  const live=items.find(item=>item.status==="running")??items.find(item=>item.status==="paused");
  if(live)return {kind:"task",task:live,title:live.title};
  return running?{kind:"entry",entry:running}:null;
}

/** Real steps only: how many steps the engine finished out of those the flow has. null when the flow has no steps yet (never 0%). */
export function stepProgress(task:Pick<TaskItem,"stepsDone"|"stepsTotal">):{done:number;total:number}|null{
  return task.stepsTotal>0?{done:Math.min(task.stepsDone,task.stepsTotal),total:task.stepsTotal}:null;
}

/** "Stage 2 of 3" only for a flow that really has several stages and is in one of them. */
export function stagePosition(task:Pick<TaskItem,"currentStage"|"stages">):{current:number;total:number}|null{
  return task.stages>1&&task.currentStage!==null&&task.currentStage>=1&&task.currentStage<=task.stages?{current:task.currentStage,total:task.stages}:null;
}

/** The agent(s) responsible right now: the ones working, else the one waiting for a permission, else the one whose step paused. */
export function responsibleAgents(task:Pick<TaskItem,"working"|"waiting"|"paused">):string[]{
  const names=task.working.length?task.working:task.waiting.length?task.waiting.map(w=>w.agentName):task.paused.map(p=>p.agentName);
  return [...new Set(names.filter(Boolean))];
}

export type QueueSummary={pending:number;next:QueueEntry|null;paused:boolean};
export function queueSummary(queue:QueueView):QueueSummary{
  return {pending:queue.counts.pending,next:queue.pending[0]??null,paused:queue.paused};
}

/** Show the panel only when the office has room left over: it never takes height from the scene's own minimum.
 *  Once shown it stays until the spare room is smaller than itself, so a resize cannot make it flicker. */
export const QUICK_HYSTERESIS=16;
export function quickInfoFits(spare:number,height:number,shown:boolean):boolean{
  return spare>=height+(shown?0:QUICK_HYSTERESIS);
}
