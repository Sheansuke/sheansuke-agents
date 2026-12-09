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

/** The name every example gives the server in the client's list. */
export const SERVER_NAME="sheansuke-agents";
/** Connection examples for a new token. The syntax follows each tool's own `mcp add` help; they were not run end to end against every client version.
 *  Codex reads the token from an environment variable of the process that launches it, so the variable must be saved (setx / profile) and Codex restarted. */
export function clientExamples(url:string,secret:string){
  return {
    claude:`claude mcp add --transport http ${SERVER_NAME} ${url} --header "Authorization: Bearer ${secret}"`,
    codexWindows:`setx SHEANSUKE_MCP_TOKEN "${secret}"
# close this window, open a new PowerShell, then:
codex mcp add ${SERVER_NAME} --url ${url} --bearer-token-env-var SHEANSUKE_MCP_TOKEN`,
    codexUnix:`echo 'export SHEANSUKE_MCP_TOKEN="${secret}"' >> ~/.profile
export SHEANSUKE_MCP_TOKEN="${secret}"
codex mcp add ${SERVER_NAME} --url ${url} --bearer-token-env-var SHEANSUKE_MCP_TOKEN`,
    json:JSON.stringify({mcpServers:{[SERVER_NAME]:{type:"http",url,headers:{Authorization:`Bearer ${secret}`}}}},null,2),
    testWindows:`curl.exe -s -X POST ${url} -H "Authorization: Bearer ${secret}" -H "Content-Type: application/json" -d '{\\"jsonrpc\\":\\"2.0\\",\\"id\\":1,\\"method\\":\\"tools/list\\"}'`,
    testUnix:`curl -s -X POST ${url} -H "Authorization: Bearer ${secret}" -H "Content-Type: application/json" -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'`,
  };
}
/** The tools the server offers and what each can do: the one table the settings text and both READMEs repeat. `write` is true only for the Inbox submission. */
export const MCP_TOOLS:readonly {name:string;write:boolean}[]=[
  {name:"list_departments",write:false},{name:"submit_task",write:true},{name:"list_tasks",write:false},{name:"get_task_status",write:false},{name:"get_plan",write:false},
];
/** What the token list shows for a token's reach: the department's name, or null for an all-departments token (the caller labels it). */
export const tokenReach=(token:{scope:string;departmentName:string|null}):string|null=>token.scope==="all"?null:(token.departmentName??"");
/** A port as typed: 1024 to 65535 or null. */
export function parsePort(text:string):number|null{
  if(!/^\d{4,5}$/.test(text.trim()))return null;
  const n=Number(text);
  return n>=1024&&n<=65535?n:null;
}
