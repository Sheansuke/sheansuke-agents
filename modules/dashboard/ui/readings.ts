import type {KindCounts,Outcomes} from "./types";

export type OutcomePeriod=7|30|90|null;
export const OUTCOME_PERIODS:readonly OutcomePeriod[]=[7,30,90,null];

/** "45 s", "12 min 5 s", "3 h 20 min", "2 d 4 h": whole units, the two largest. A missing value stays a dash, never "0". */
export function spanText(seconds:number|null|undefined):string{
  if(seconds===null||seconds===undefined||!Number.isFinite(seconds))return "—";
  const s=Math.max(0,Math.round(seconds));
  if(s<1)return "<1 s";
  if(s<60)return `${s} s`;
  const m=Math.floor(s/60);
  if(s<3600)return s%60?`${m} min ${s%60} s`:`${m} min`;
  const h=Math.floor(m/60),rm=m%60;
  if(s<86400)return rm?`${h} h ${rm} min`:`${h} h`;
  const d=Math.floor(h/24),rh=h%24;
  return rh?`${d} d ${rh} h`:`${d} d`;
}

/** The decisions the user took, grouped the way the screen shows them. */
export type InterventionGroups={approvals:number;rejections:number;corrections:number};
export function interventionGroups(k:KindCounts):InterventionGroups{
  return {approvals:k.planApproval+k.commandApproval+k.deliveryAction+(k.fileApproval??0),rejections:k.commandRejection+k.reviewRejection+(k.fileRejection??0),corrections:k.steering+k.retry+k.skip+k.continue+k.stop+(k.externalFollowup??0)};
}

/** What the screen can honestly say about a period, from the engine's own denominators. */
export type Reading={
  /** No task started in the period. */
  empty:boolean;
  /** At least one accepted task: the time to acceptance has a value. */
  hasTimes:boolean;
  /** Tasks that could have been accepted (they have criteria) but were not yet, or no longer. */
  waiting:number;
  /** Tasks whose acceptance cannot be checked at all. */
  unverifiable:number;
  /** Closed tasks whose intervention history is complete enough to count. */
  hasInterventions:boolean;
  /** Anything that makes the numbers a partial picture; each is shown to the user. */
  caveats:("truncated"|"partialHistory"|"lostEvents"|"unverified"|"agentTime"|"inconsistent"|"unverifiable")[];
};
export function read(o:Outcomes):Reading{
  const caveats:Reading["caveats"]=[];
  if(o.truncated)caveats.push("truncated");
  if(o.tasks.withoutCriteria>0)caveats.push("unverifiable");
  if(o.interventions.partialHistory-o.interventions.lostEvents-o.interventions.unverified>0)caveats.push("partialHistory");
  if(o.interventions.lostEvents>0)caveats.push("lostEvents");
  if(o.interventions.unverified>0)caveats.push("unverified");
  if(o.acceptance.agentTimeMissing>0)caveats.push("agentTime");
  if(o.acceptance.excluded.inconsistentDates>0)caveats.push("inconsistent");
  return {empty:o.tasks.started===0,hasTimes:o.acceptance.elapsedSeconds!==null,waiting:o.tasks.awaiting,unverifiable:o.tasks.withoutCriteria,hasInterventions:o.interventions.perTask!==null,caveats};
}
/** "1.5", "2", "0.3": one decimal at most, no trailing zero. */
export const average=(n:number,locale:string)=>new Intl.NumberFormat(locale,{maximumFractionDigits:1}).format(n);
