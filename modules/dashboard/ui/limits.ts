import type {UsageWindow} from "../../../web/types";

/** How a provider's limits are doing, from the worst to the calmest. "unknown" is never drawn as a percentage. */
export type Level="critical"|"low"|"ok";
/** Same thresholds as the battery indicators of the office. */
export const CRITICAL_BELOW=20;
export const LOW_BELOW=50;

/** Percent left in a window, or null when the provider's number is not usable (never 0 or 100 by default). */
export function remainingPercent(window:Pick<UsageWindow,"used_percent">):number|null{
  const used=window.used_percent;
  if(typeof used!=="number"||!Number.isFinite(used))return null;
  return Math.max(0,Math.min(100,100-used));
}
export function levelOf(remaining:number):Level{return remaining<CRITICAL_BELOW?"critical":remaining<LOW_BELOW?"low":"ok"}

/** Length of a window as a short label ("5h", "7d", "90m"); null when the provider did not say. */
export function durationLabel(minutes:number|null):string|null{
  if(!minutes||minutes<=0)return null;
  return minutes%1440===0?`${minutes/1440}d`:minutes%60===0?`${minutes/60}h`:`${minutes}m`;
}

/** Reset instant in ms from what the provider sent (epoch seconds or an ISO date); null when absent or unreadable. */
export function resetTime(raw:string|null):number|null{
  if(!raw)return null;
  const time=/^\d+$/.test(raw)?Number(raw)*1000:Date.parse(raw);
  return Number.isFinite(time)?time:null;
}

/** Time left until `at`, as whole units ({days,hours,minutes}); null when it already passed. */
export function timeLeft(at:number,now:number):{days:number;hours:number;minutes:number}|null{
  const ms=at-now;
  if(ms<=0)return null;
  const total=Math.max(1,Math.ceil(ms/60000));
  return {days:Math.floor(total/1440),hours:Math.floor(total%1440/60),minutes:total%60};
}

export type CardState="loading"|"ready"|"empty"|"unavailable"|"local-on"|"local-off";
export type CardInput={windows:UsageWindow[];loading:boolean;error:boolean;okAt:number|null};
/** What a provider card shows: readings (maybe older, when the latest check failed), nothing returned, or nothing known. */
export function cardState(card:CardInput|undefined):CardState{
  if(!card||(card.loading&&card.okAt===null))return "loading";
  if(card.windows.length)return "ready";
  if(card.error)return "unavailable";
  return card.okAt===null?"loading":"empty";
}

/** Lower number = needs attention sooner. A failed check outranks healthy limits: it hides the real state. */
export function attentionRank(state:CardState,remaining:number|null):number{
  if(state==="ready"&&remaining!==null){const level=levelOf(remaining);return level==="critical"?0:level==="low"?1:3}
  if(state==="unavailable"||state==="local-off")return 2;
  if(state==="ready"||state==="local-on")return 3;
  return state==="empty"?4:5;
}
/** The window with the least left (null when none has a usable number). */
export function tightest(windows:UsageWindow[]):number|null{
  const values=windows.map(remainingPercent).filter((v):v is number=>v!==null);
  return values.length?Math.min(...values):null;
}
export function sortCards<T extends {rank:number;remaining:number|null}>(cards:T[]):T[]{
  return cards.map((card,index)=>({card,index})).sort((a,b)=>a.card.rank-b.card.rank||(a.card.remaining??101)-(b.card.remaining??101)||a.index-b.index).map(item=>item.card);
}
