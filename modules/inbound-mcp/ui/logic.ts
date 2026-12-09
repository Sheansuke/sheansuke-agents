import type {InboundOverview,InboundPending} from "./types";

/** The error code inside an engine error ("Error: inbound.coordinatorOff" -> "inbound.coordinatorOff"); "" when there is none. */
export function errorCode(raw:unknown):string{
  const text=String(raw instanceof Error?raw.message:raw);
  return /\b((?:inbound|plan|flow|refs|task)\.[A-Za-z]+)/.exec(text)?.[1]??"";
}
/** Engine times are UTC without a zone ("2026-01-02 03:04:05"). */
export function parseEngineTime(text:string|null|undefined):number|null{
  if(!text)return null;
  const t=Date.parse(/[zZ]|[+-]\d\d:?\d\d$/.test(text)?text.replace(" ","T"):text.replace(" ","T")+"Z");
  return Number.isFinite(t)?t:null;
}
export function timeLabel(text:string|null|undefined,language:"es"|"en"):string{
  const t=parseEngineTime(text);
  return t===null?"":new Date(t).toLocaleString(language==="es"?"es":"en",{dateStyle:"short",timeStyle:"short"});
}
export const pendingIn=(overview:InboundOverview|null,departmentId:string):InboundPending|null=>overview?.pending.find(p=>p.departmentId===departmentId&&p.count>0)??null;
export const pendingTotal=(overview:InboundOverview|null):number=>overview?.pending.reduce((n,p)=>n+p.count,0)??0;
/** Names of the callers that left something, for the sentence of a notification ("codex-laptop, bot"). */
export const callersLabel=(callers:string[],max=3):string=>callers.length<=max?callers.join(", "):`${callers.slice(0,max).join(", ")} +${callers.length-max}`;
/** Whether a notification is due: the department holds more pending items than the last time it was looked at. */
export function newPending(before:Map<string,number>,pending:InboundPending[]):InboundPending[]{
  return pending.filter(p=>p.count>(before.get(p.departmentId)??0));
}

const slug=(name:string)=>name.toLowerCase().replace(/[^a-z0-9]+/g,"-").replace(/^-+|-+$/g,"")||"sheansuke";
/** Connection examples for a new token. The syntax follows each tool's own `mcp add` help; they were not run end to end against every client version. */
export function clientExamples(url:string,secret:string,tokenName:string){
  const name="sheansuke-"+slug(tokenName);
  return {
    claude:`claude mcp add --transport http ${name} ${url} --header "Authorization: Bearer ${secret}"`,
    codex:`$env:SHEANSUKE_MCP_TOKEN = "${secret}"\ncodex mcp add ${name} --url ${url} --bearer-token-env-var SHEANSUKE_MCP_TOKEN`,
    json:JSON.stringify({mcpServers:{[name]:{type:"http",url,headers:{Authorization:`Bearer ${secret}`}}}},null,2),
  };
}
/** A port as typed: 1024 to 65535 or null. */
export function parsePort(text:string):number|null{
  if(!/^\d{4,5}$/.test(text.trim()))return null;
  const n=Number(text);
  return n>=1024&&n<=65535?n:null;
}
