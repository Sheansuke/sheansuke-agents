import type {Draft,DraftStatus,QueueEntry,QueueStage,QueueView} from "./backlogApi.ts";

/** Limits the engine enforces (modules/tasks/backlog.rs). The form shows them while the person types; the engine still decides. */
export const LIMITS={title:120,description:3000,criteria:8,criterion:240,refs:10,images:10,requestBytes:4000,
  /** How many reference images the agents' channel attaches as real images (chat_refs::MAX_IMAGES); the rest reach them as file paths. */
  modelImages:4} as const;
/** How many of a draft's images reach the coordinator and the agents as images, and how many only as files (the first ones, in the draft's order, are images). */
export function imageDelivery(count:number):{asImages:number;asFiles:number}{
  const asImages=Math.min(Math.max(count,0),LIMITS.modelImages);
  return {asImages,asFiles:Math.max(count,0)-asImages};
}

/** One item per non-empty line, trimmed, repeats kept once. */
export const markdownText=(text:string)=>text.replace(/^• /gm,"* ");
export const criterionLines=(text:string)=>splitLines(text.replace(/^\s*[-*•] +/gm,""));

export function splitLines(text:string):string[]{
  const out:string[]=[];
  for(const line of text.split(/\r?\n/)){const t=line.trim();if(t&&!out.includes(t))out.push(t)}
  return out;
}
export const joinLines=(items:readonly string[])=>items.join("\n");

export type FormValues={title:string;description:string;criteria:string;refs:string};
export type FormIssue="titleEmpty"|"titleLong"|"descriptionLong"|"tooManyCriteria"|"criterionLong"|"tooManyRefs"|"requestLong";
/** The size of the text the coordinator receives for this draft (same composition as the engine: tag, title, description, criteria). */
export function requestBytes(title:string,description:string,criteria:readonly string[]):number{
  let text=`[queue 00000000] ${title.trim()}`;
  if(description.trim())text+=`\n\n${description.trim()}`;
  if(criteria.length){text+="\n\nAcceptance criteria:";criteria.forEach((c,n)=>{text+=`\n${n+1}. ${c}`})}
  return new TextEncoder().encode(text).length;
}
export function formIssues(form:FormValues):FormIssue[]{
  const issues:FormIssue[]=[];
  const title=form.title.trim().replace(/\s+/g," ");
  const criteria=criterionLines(form.criteria);
  if(!title)issues.push("titleEmpty");
  if([...title].length>LIMITS.title)issues.push("titleLong");
  if([...form.description.trim()].length>LIMITS.description)issues.push("descriptionLong");
  if(criteria.length>LIMITS.criteria)issues.push("tooManyCriteria");
  if(criteria.some(c=>[...c].length>LIMITS.criterion))issues.push("criterionLong");
  if(splitLines(form.refs).length>LIMITS.refs)issues.push("tooManyRefs");
  if(!issues.length&&requestBytes(title,markdownText(form.description),criteria)>LIMITS.requestBytes)issues.push("requestLong");
  return issues;
}
export const formOf=(draft:Pick<Draft,"title"|"description"|"criteria"|"refs">):FormValues=>({title:draft.title,description:draft.description,criteria:joinLines(draft.criteria),refs:joinLines(draft.refs)});
export const emptyForm:FormValues={title:"",description:"",criteria:"",refs:""};
export function formChanged(a:FormValues,b:FormValues):boolean{
  return a.title.trim()!==b.title.trim()||a.description.trim()!==b.description.trim()||joinLines(splitLines(a.criteria))!==joinLines(splitLines(b.criteria))||joinLines(splitLines(a.refs))!==joinLines(splitLines(b.refs));
}

export type Tone="neutral"|"info"|"warn"|"danger"|"ok";
/** The tone of a draft's or an entry's state. Every tone also has an icon and a word on screen: color is never the only signal. */
export function stageTone(stage:QueueStage|DraftStatus):Tone{
  switch(stage){
    case "draft":case "waiting":case "removed":return "neutral";
    case "queued":case "planning":case "running":case "interrupted":return "info";
    case "needsAnswer":case "planDraft":case "approval":case "needsYou":case "acceptance":return "warn";
    case "failed":case "cancelled":return "danger";
    case "done":case "completed":return "ok";
  }
}
/** Whether an entry (a running or waiting one) holds a version of its draft older than the draft now. */
export const isChanged=(entry:Pick<QueueEntry,"changed">|null|undefined)=>!!entry?.changed;

/** Where an entry lands when moved one place, or null at the ends. `index` counts the waiting entries from 0. */
export function moveTarget(index:number,direction:"up"|"down",length:number):number|null{
  const to=direction==="up"?index-1:index+1;
  return to<0||to>=length?null:to;
}
/** The state that needs the person (a plan to approve, a failed task, criteria to review), for the Queue badge and its first line. */
export function needsPerson(view:Pick<QueueView,"running"|"paused">):boolean{
  return view.paused||(!!view.running&&["needsAnswer","planDraft","approval","needsYou","acceptance"].includes(view.running.stage));
}
/** Stable per-click key so a double click or a retried request queues the same draft once. */
export function enqueueKey(draftId:string,revision:number):string{return `app-${draftId}-r${revision}`.slice(0,80)}
export const errorCode=(e:unknown):string=>{const text=e instanceof Error?e.message:String(e);const m=/\b(?:backlog|queue|artifact|refs|plan|flow)\.[A-Za-z]+/.exec(text);return m?m[0]:"unknown"};
export function splitByStatus(items:readonly Draft[]):{open:Draft[];done:Draft[]}{
  return {open:items.filter(d=>d.status!=="completed"),done:items.filter(d=>d.status==="completed")};
}
/** The tone of a draft's row: a queued draft whose entry is already running reads as running. */
export const toneOfDraft=(d:Pick<Draft,"status"|"queue">):Tone=>stageTone(d.status==="queued"&&d.queue?.state==="active"?"running":d.status);
