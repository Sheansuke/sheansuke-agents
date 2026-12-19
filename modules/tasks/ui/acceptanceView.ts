/** Pure logic of the Acceptance tab (no React). The engine decides every status and evidence; this only orders, filters and words them.
 *  Tests: node --experimental-strip-types --test modules/tasks/ui/acceptanceView.test.ts */
import type {AcceptanceClaim,AcceptanceCriterion,AcceptanceFact,AcceptanceStatus,AcceptanceSummary,EvidenceStaleReason,TaskAcceptance} from "./types";

export type AcceptanceFilter="all"|AcceptanceStatus|"noEvidence";
export const ACCEPTANCE_FILTERS:readonly AcceptanceFilter[]=["all","pending","met","notMet","noEvidence"];

export function filterCriteria(criteria:readonly AcceptanceCriterion[],filter:AcceptanceFilter):AcceptanceCriterion[]{
  switch(filter){
    case "all":return [...criteria];
    case "noEvidence":return criteria.filter(c=>c.evidenceCount===0);
    default:return criteria.filter(c=>c.status===filter);
  }
}
/** The counts of each filter, for the labels. */
export function filterCounts(data:Pick<TaskAcceptance,"criteria"|"summary">):Record<AcceptanceFilter,number>{
  const s:AcceptanceSummary=data.summary;
  return {all:s.total,pending:s.pending,met:s.met,notMet:s.notMet,noEvidence:s.withoutEvidence};
}

/** Which empty state to show: no criteria on the task, or a task whose plan never ran (nothing to review yet). */
export type AcceptanceEmpty="unsupported"|"none"|null;
export function acceptanceEmpty(data:Pick<TaskAcceptance,"criteria"|"supported">):AcceptanceEmpty{
  if(data.supported===false)return "unsupported";
  return data.criteria.length===0?"none":null;
}
/** The review controls work only once the task started; before that the list is read only. */
export const canReview=(data:Pick<TaskAcceptance,"started"|"supported">)=>data.started!==false&&data.supported!==false;

/** Facts and claims that still count (not stale) versus the stale ones, which are kept visible but marked. */
export function splitStale<T extends {stale:boolean}>(items:readonly T[]):{current:T[];stale:T[]}{
  return {current:items.filter(i=>!i.stale),stale:items.filter(i=>i.stale)};
}
export const staleReasons:readonly EvidenceStaleReason[]=["criterionChanged","retried","fileUndone","fileGone","commandGone"];

/** The text of a request for corrections: the criterion and the user's own words, in the user's language. The user sends it from the chat
 *  composer; nothing is sent from here and no model is called. */
export function correctionDraft(c:Pick<AcceptanceCriterion,"number"|"text">,taskTitle:string,note:string,es:boolean):string{
  const extra=note.trim();
  return es
    ?`Corrección pedida para la tarea «${taskTitle}».\nCriterio de aceptación ${c.number}: «${c.text}»\nNo lo considero cumplido.${extra?`\nMotivo: ${extra}`:""}\nPor favor corrige el trabajo para que cumpla este criterio.`
    :`Correction requested for the task “${taskTitle}”.\nAcceptance criterion ${c.number}: “${c.text}”\nI do not consider it met.${extra?`\nReason: ${extra}`:""}\nPlease fix the work so that it meets this criterion.`;
}
/** The previous composer text is kept: the correction goes after it, separated by a blank line. */
export function appendDraft(current:string,addition:string):string{return current.trim()?`${current.replace(/\s+$/,"")}\n\n${addition}`:addition}

/** Compact header numbers: how many criteria the user has reviewed (current verdicts only), what is pending and what has no evidence. */
export function progressOf(s:AcceptanceSummary):{reviewed:number;total:number;pending:number;withoutEvidence:number;percent:number}{
  const reviewed=s.met+s.notMet;
  return {reviewed,total:s.total,pending:s.pending,withoutEvidence:s.withoutEvidence,percent:s.total===0?0:Math.round(reviewed*100/s.total)};
}

/** The facts of a criterion as ONE list: each recorded fact once (even if several statements named it), with who named it. Statements stay a separate list. */
export type NamedFact=AcceptanceFact&{namedBy:{agent:string|null;step:number}[]};
export function uniqueFacts(claims:readonly AcceptanceClaim[]):NamedFact[]{
  const byKey=new Map<string,NamedFact>();
  for(const claim of claims)for(const fact of claim.evidence){
    const key=`${fact.type}:${fact.subject}:${fact.id}`;
    const dup=[...byKey.values()].find(f=>f.type===fact.type&&f.subject===fact.subject&&f.stale===fact.stale&&f.staleReason===fact.staleReason);
    const named={agent:claim.agent,step:claim.step};
    if(dup){if(!dup.namedBy.some(n=>n.agent===named.agent&&n.step===named.step))dup.namedBy.push(named);continue}
    byKey.set(key,{...fact,namedBy:[named]});
  }
  const all=[...byKey.values()];
  return [...all.filter(f=>!f.stale),...all.filter(f=>f.stale)];
}
