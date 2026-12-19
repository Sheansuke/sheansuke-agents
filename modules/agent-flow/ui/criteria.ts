/** Acceptance criteria of a plan draft: pure logic of the editor (no React). Same limits as the engine (modules/tasks/acceptance.rs).
 *  Tests: node --experimental-strip-types --test modules/agent-flow/ui/criteria.test.ts */
import type {Plan,PlanCriterion,PlanCriterionEdit} from "./types";

export const MAX_CRITERIA=8,MAX_CRITERION_CHARS=240;

/** One line of the editor: an existing criterion (it keeps its id) or a new one. */
export type CriterionDraft={id?:string;text:string};
export const criteriaDraftOf=(plan:Pick<Plan,"criteria">):CriterionDraft[]=>(plan.criteria??[]).map(c=>({id:c.id,text:c.text}));

/** The list the engine receives: blank lines dropped, text trimmed, ids kept. */
export function cleanCriteria(drafts:readonly CriterionDraft[]):PlanCriterionEdit[]{
  return drafts.map(d=>({id:d.id,text:d.text.trim()})).filter(d=>d.text).map(d=>d.id?{id:d.id,text:d.text}:{text:d.text});
}
/** What to send with the plan edit, or undefined when the list is the one the plan already has (so a task-only edit never touches criteria). */
export function criteriaEdits(plan:Pick<Plan,"criteria">,drafts:readonly CriterionDraft[]):PlanCriterionEdit[]|undefined{
  const before=plan.criteria??[],after=cleanCriteria(drafts);
  const same=before.length===after.length&&before.every((c,i)=>c.id===after[i].id&&c.text.trim()===after[i].text);
  return same?undefined:after;
}
/** Why the list cannot be saved (null when it can). Blank lines are simply dropped, so only the size can be wrong. */
export function criteriaProblem(drafts:readonly CriterionDraft[]):"tooMany"|null{return cleanCriteria(drafts).length>MAX_CRITERIA?"tooMany":null}
/** Moves one line up or down (a copy; out of range leaves it as it is). */
export function moveCriterion<T>(list:readonly T[],index:number,by:-1|1):T[]{
  const to=index+by;
  if(index<0||index>=list.length||to<0||to>=list.length)return [...list];
  const next=[...list];[next[index],next[to]]=[next[to],next[index]];return next;
}
export const criteriaOf=(plan:Pick<Plan,"criteria">):PlanCriterion[]=>plan.criteria??[];
