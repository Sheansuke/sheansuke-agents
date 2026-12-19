import type {MigrationItem,MigrationPlan,MigrationReadiness,MigrationSection} from "./types";

/** Pure rules of the card. `predictReadiness` mirrors migration_plan::readiness (the engine stays the authority when Apply exists). */
export const SECTION_ORDER:MigrationSection[]=["department","coordinator","agents","instructions","skills","flow"];

export function defaultSelection(plan:MigrationPlan):string[]{return plan.items.filter(i=>i.selectable&&i.defaultSelected&&i.problems.length===0).map(i=>i.id)}

/** Rows a ticked row needs (transitively), in the plan. */
function closure(plan:MigrationPlan,id:string,next:(i:MigrationItem)=>string[]):string[]{
  const byId=new Map(plan.items.map(i=>[i.id,i]));const seen=new Set<string>();const stack=[id];
  while(stack.length){const cur=byId.get(stack.pop()!);if(!cur)continue;for(const n of next(cur))if(!seen.has(n)){seen.add(n);stack.push(n)}}
  return [...seen];
}
/** Ticking a row also ticks what it depends on; unticking one also unticks what depends on it. Rows with problems cannot be ticked. */
export function toggle(plan:MigrationPlan,selected:string[],id:string):string[]{
  const item=plan.items.find(i=>i.id===id);if(!item||!item.selectable)return selected;
  const set=new Set(selected);
  if(set.has(id)){
    set.delete(id);
    for(const other of plan.items)if(set.has(other.id)&&closure(plan,other.id,i=>i.dependsOn).includes(id))set.delete(other.id);
  }else{
    if(item.problems.length)return selected;
    const needed=closure(plan,id,i=>i.dependsOn).map(n=>plan.items.find(i=>i.id===n)).filter((i):i is MigrationItem=>!!i&&i.selectable);
    if(needed.some(n=>n.problems.length))return selected;
    set.add(id);for(const n of needed)set.add(n.id);
  }
  return plan.items.filter(i=>set.has(i.id)).map(i=>i.id);
}
export function readiness(plan:MigrationPlan,selected:string[]):MigrationReadiness{
  const counts=(i:MigrationItem)=>!i.selectable||selected.includes(i.id);
  const present=(role:string)=>plan.items.some(i=>i.provides===role&&counts(i));
  const missing:string[]=[];
  if(!present("coordinator"))missing.push("coordinator");
  if(!present("agent"))missing.push("agents");
  if(!present("flow"))missing.push("flow");
  const blocked=plan.items.some(i=>counts(i)&&i.problems.length>0);
  if(plan.gaps.some(g=>g.severity==="blocking"))missing.push("blockingGap");
  if(plan.manual.some(m=>m.blocking===true))missing.push("blockingManual");
  const verdict=blocked?"blocked":missing.length?"incomplete":plan.gaps.length?"operational_with_gaps":plan.manual.length?"operational_with_manual_items":"operational";
  return {verdict,missing};
}
export function groupBySection(plan:MigrationPlan):Array<{section:MigrationSection;items:MigrationItem[]}>{
  return SECTION_ORDER.map(section=>({section,items:plan.items.filter(i=>i.section===section)})).filter(g=>g.items.length>0);
}
/** Rows the user should see open: anything with a problem or a detector flag. */
export const needsAttention=(i:MigrationItem)=>i.problems.length>0||i.flags.length>0||i.action==="conflict";
export function selectedCount(plan:MigrationPlan,selected:string[]):number{return plan.items.filter(i=>i.selectable&&selected.includes(i.id)).length}
/** Why Apply cannot be pressed (empty list = nothing in the way). The engine checks the same things again; this only explains the button. */
export function applyBlockers(plan:MigrationPlan,selected:string[],confirmed:string[]=[],acceptIncomplete=false):string[]{
  const out:string[]=[];
  if(selectedCount(plan,selected)===0)out.push("nothingSelected");
  if(plan.items.some(i=>selected.includes(i.id)&&i.problems.length))out.push("problems");
  const r=readiness(plan,selected);
  if(r.verdict==="blocked")out.push("blocked");
  if(needsConfirmation(plan,selected).some(i=>!confirmed.includes(i.id)))out.push("needsConfirmation");
  if(r.verdict==="incomplete"&&!acceptIncomplete)out.push("incomplete");
  return out;
}
/** Ticked rows the detector flagged: each needs the user's own second confirmation. */
export const needsConfirmation=(plan:MigrationPlan,selected:string[])=>plan.items.filter(i=>i.selectable&&selected.includes(i.id)&&i.flags.length>0);
/** Only a fully ready verdict may be shown as operational. */
export const showsAsOperational=(r:MigrationReadiness)=>r.verdict==="operational"||r.verdict==="operational_with_manual_items"||r.verdict==="operational_with_gaps";
