import {undoAction} from "../../../web/transport";

/** Undo of what agents did to files (engine: modules/agent-files/undo.rs). */
export type UndoScope={kind:"turn";turnId:string}|{kind:"flow";flowId:string}|{kind:"steps";flowId:string;steps:number[]};
export type UndoAction="restorePrevious"|"restoreDeleted"|"removeCreated"|"moveBack"|"removeFolder";
export type UndoStatus="ready"|"changed"|"expired"|"blocked"|"gone";
export type UndoItem={entryId:string;action:UndoAction;path:string;to?:string;agentName:string;time:number;flowStep:number|null;status:UndoStatus;detail?:"taken"|"missing"|"notEmpty"};
export type UndoPreview={items:UndoItem[];notUndoable:string[];relatedSteps:number[]};
export type UndoResult={done:number;skipped:number;failed:number;items:{entryId:string;path:string;result:"done"|"skipped"|"failed";error?:string}[]};

export const undoPreview=(departmentId:string,scope:UndoScope)=>undoAction<UndoPreview>(departmentId,"preview",{scope});
export const undoApply=(departmentId:string,scope:UndoScope,includeChanged:string[])=>undoAction<UndoResult>(departmentId,"apply",{scope,includeChanged});
export const undoSummary=(departmentId:string,turns:string[],flows:string[],steps:string[])=>undoAction<{turns:Record<string,number>;flows:Record<string,number>;steps:Record<string,number>}>(departmentId,"summary",{turns,flows,steps});

/** The last two folders and the name of a path, with "/" separators: enough to recognise a file in a list. */
export function shortPath(path:string):string{
  const parts=path.replace(/\\/g,"/").split("/").filter(Boolean);
  return parts.length<=3?parts.join("/"):`…/${parts.slice(-3).join("/")}`;
}
/** What the user can undo now: ready steps plus the changed ones that are ticked. */
export const selectedCount=(preview:UndoPreview,ticked:ReadonlySet<string>)=>preview.items.filter(i=>i.status==="ready"||i.status==="gone"||(i.status==="changed"&&ticked.has(i.entryId))).length;

/** How many undoable changes a turn or flow has, for its button. Requests of one moment are sent together (one per department)
 *  and answers are kept until `refreshUndoCounts` (after an undo or a new reply). */
const counts=new Map<string,number>();
type Kind="turn"|"flow"|"step";
const waiting=new Map<string,{turns:Set<string>;flows:Set<string>;steps:Set<string>}>();
const listeners=new Set<()=>void>();
let timer:number|undefined;
const countKey=(department:string,kind:Kind,id:string)=>`${department}|${kind}|${id}`;
export function cachedUndoCount(department:string,kind:Kind,id:string):number|undefined{return counts.get(countKey(department,kind,id))}
export function requestUndoCount(department:string,kind:Kind,id:string){
  if(counts.has(countKey(department,kind,id)))return;
  const entry=waiting.get(department)??{turns:new Set(),flows:new Set(),steps:new Set()};
  (kind==="turn"?entry.turns:kind==="flow"?entry.flows:entry.steps).add(id);
  waiting.set(department,entry);
  if(timer===undefined)timer=window.setTimeout(flush,60);
}
async function flush(){
  timer=undefined;
  const batch=[...waiting.entries()];waiting.clear();
  for(const [department,{turns,flows,steps}] of batch){
    try{
      const found=await undoSummary(department,[...turns],[...flows],[...steps]);
      for(const id of turns)counts.set(countKey(department,"turn",id),found.turns[id]??0);
      for(const id of flows)counts.set(countKey(department,"flow",id),found.flows[id]??0);
      for(const id of steps)counts.set(countKey(department,"step",id),found.steps[id]??0);
    }catch{for(const id of turns)counts.set(countKey(department,"turn",id),0);for(const id of flows)counts.set(countKey(department,"flow",id),0);for(const id of steps)counts.set(countKey(department,"step",id),0)}
  }
  listeners.forEach(l=>l());
}
/** Forgets the known counts (and tells the buttons to ask again). */
export function refreshUndoCounts(){counts.clear();listeners.forEach(l=>l())}
export function onUndoCounts(listener:()=>void){listeners.add(listener);return()=>{listeners.delete(listener)}}
