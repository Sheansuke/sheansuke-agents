import type {InboundOverview,InboundPending} from "./types";

/** Pending Inbox items and pending proposals count together per department (badge, notification). Callers are listed once. */
export function mergePending(items:InboundPending[],proposals:InboundPending[]):InboundPending[]{
  const out=new Map<string,InboundPending>();
  for(const p of [...items,...proposals]){
    const x=out.get(p.departmentId);
    out.set(p.departmentId,x?{departmentId:p.departmentId,count:x.count+p.count,callers:[...x.callers,...p.callers.filter(c=>!x.callers.includes(c))]}:{...p,callers:[...p.callers]});
  }
  return [...out.values()];
}
/** Cooldown choices of a token, in seconds (0 = off). A custom value that is not listed is shown as is. */
export const COOLDOWN_CHOICES:readonly number[]=[0,30,120,600,1200];
export const cooldownLabel=(secs:number,language:"es"|"en"):string=>secs===0?(language==="es"?"Sin enfriamiento":"Off"):secs<120?`${secs} s`:`${Math.round(secs/60)} min`;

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
/** Everything waiting for the user in a department's Tasks: Inbox requests plus proposed changes (the badge of the Tasks button). */
export const waitingIn=(overview:InboundOverview|null,departmentId:string):number=>(pendingIn(overview,departmentId)?.count??0)+(overview?.proposalsPending?.find(p=>p.departmentId===departmentId)?.count??0);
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
    antigravity:JSON.stringify({mcpServers:{[SERVER_NAME]:{serverUrl:url,headers:{Authorization:`Bearer ${secret}`}}}},null,2),
    // mcp-remote README: one --header per header; on Windows a space inside args gets mangled, so the "Bearer " part lives in env.
    claudeDesktop:JSON.stringify({mcpServers:{[SERVER_NAME]:{command:"npx",args:["-y","mcp-remote",url,"--transport","http-only","--allow-http","--header","Authorization:${SHEANSUKE_AUTH}"],env:{SHEANSUKE_AUTH:`Bearer ${secret}`}}}},null,2),
    testWindows:`curl.exe -s -X POST ${url} -H "Authorization: Bearer ${secret}" -H "Content-Type: application/json" -d '{\\"jsonrpc\\":\\"2.0\\",\\"id\\":1,\\"method\\":\\"tools/list\\"}'`,
    testUnix:`curl -s -X POST ${url} -H "Authorization: Bearer ${secret}" -H "Content-Type: application/json" -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'`,
  };
}
/** Stands in for the token when a token that already exists is shown: the app keeps only its fingerprint. */
export const TOKEN_PLACEHOLDER="YOUR_TOKEN";
/** A snippet as shown on screen: the real token (if any) is replaced by a mask, so a screenshot or a screen share never carries it. Copying uses the real text. */
export const maskSecret=(text:string,secret:string):string=>secret?text.split(secret).join("shg_••••••••"):text;
/** The tools the server offers and what each can do: the one table the settings text and both READMEs repeat. `write` is true only for the Inbox submission. */
export const MCP_TOOLS:readonly {name:string;write:boolean}[]=[
  {name:"list_departments",write:false},{name:"submit_task",write:true},{name:"list_tasks",write:false},{name:"get_task_status",write:false},{name:"get_plan",write:false},{name:"get_app_context",write:false},{name:"get_office_status",write:false},{name:"get_office_events",write:false},
];
/** The configuration tools, offered only to tokens with "read" or "write" access. `write` = changes something (directly for empty creation, otherwise as a proposal). */
export const CONFIG_TOOLS:readonly {name:string;write:boolean;level:"read"|"write"}[]=[
  {name:"list_agents",write:false,level:"read"},{name:"get_agent",write:false,level:"read"},{name:"get_flow",write:false,level:"read"},{name:"get_coordinator",write:false,level:"read"},{name:"get_proposal_status",write:false,level:"read"},{name:"list_models",write:false,level:"read"},
  {name:"create_department",write:true,level:"write"},{name:"create_agent",write:true,level:"write"},
  {name:"propose_set_instructions",write:true,level:"write"},{name:"propose_add_skill",write:true,level:"write"},{name:"propose_set_flow",write:true,level:"write"},{name:"propose_move_agent",write:true,level:"write"},{name:"propose_set_coordinator",write:true,level:"write"},{name:"propose_set_agent_model",write:true,level:"write"},
];
/** What the token list shows for a token's reach: the department's name, or null for an all-departments token (the caller labels it). */
export const tokenReach=(token:{scope:string;departmentName:string|null}):string|null=>token.scope==="all"?null:(token.departmentName??"");
/** A port as typed: 1024 to 65535 or null. */
export function parsePort(text:string):number|null{
  if(!/^\d{4,5}$/.test(text.trim()))return null;
  const n=Number(text);
  return n>=1024&&n<=65535?n:null;
}

export type InboundActivity={token:string;created:number;tasks:number;changes:number};
const CREATES=["create_department","create_agent"],PROPOSES=["propose_set_instructions","propose_add_skill","propose_set_flow","propose_move_agent","propose_set_coordinator","propose_set_agent_model"];
/** State-changing calls of the log newer than `after`, grouped by token. Creating a department or an agent always counts; a task or a proposal only
 *  when its token has automatic accepting on (detail "auto"), because otherwise it waits in the Inbox, which has its own notification. Reads and
 *  refused calls never count. `last` is the newest id seen (carry it to the next call). */
export function newActivity(after:number,log:{id:number;tokenName:string;tool:string;outcome:string;detail:string}[]):{last:number;groups:InboundActivity[]}{
  const groups:InboundActivity[]=[];
  let last=after;
  for(const row of [...log].sort((a,b)=>a.id-b.id)){
    if(row.id<=after)continue;
    last=Math.max(last,row.id);
    if(row.outcome!=="ok")continue;
    const create=CREATES.includes(row.tool),task=row.tool==="submit_task",change=PROPOSES.includes(row.tool);
    if(!create&&!((task||change)&&row.detail==="auto"))continue;
    let g=groups.find(x=>x.token===row.tokenName);
    if(!g){g={token:row.tokenName,created:0,tasks:0,changes:0};groups.push(g)}
    if(create)g.created++;else if(task)g.tasks++;else g.changes++;
  }
  return {last,groups};
}

export type ReviewChange={kind:"instructions"}|{kind:"setup"}|{kind:"others"}|{kind:"added"|"removed"|"changed";name:string}|{kind:"problems"};
type ReviewLike={instructions:string;setup?:unknown;skills:{origin:string;name:string;description:string;content:string;files?:unknown}[];notices?:unknown;others?:unknown};
/** What differs between the content of a coordinator approval the person saw and the content it has now (skills are matched by origin and name). */
export function reviewChanges(before:ReviewLike,after:ReviewLike):ReviewChange[]{
  const out:ReviewChange[]=[];
  if(before.instructions!==after.instructions)out.push({kind:"instructions"});
  if(JSON.stringify(before.setup??null)!==JSON.stringify(after.setup??null))out.push({kind:"setup"});
  const key=(s:{origin:string;name:string})=>`${s.origin}/${s.name}`;
  const was=new Map(before.skills.map(s=>[key(s),s]));
  const now=new Map(after.skills.map(s=>[key(s),s]));
  for(const [k,s] of now){const old=was.get(k);if(!old)out.push({kind:"added",name:s.name});else if(old.description!==s.description||old.content!==s.content||JSON.stringify(old.files??null)!==JSON.stringify(s.files??null))out.push({kind:"changed",name:s.name})}
  for(const [k,s] of was)if(!now.has(k))out.push({kind:"removed",name:s.name});
  if(JSON.stringify(before.others??null)!==JSON.stringify(after.others??null))out.push({kind:"others"});
  if(JSON.stringify(before.notices??null)!==JSON.stringify(after.notices??null))out.push({kind:"problems"});
  return out;
}

/** The sentence for each kind of change in a coordinator approval, in both languages. Typed over every kind: a kind added to `ReviewChange` without a text does not compile. */
const REVIEW_CHANGE_TEXT:Record<ReviewChange["kind"],{es:(n:string)=>string;en:(n:string)=>string}>={
  instructions:{es:()=>"Las instrucciones cambiaron.",en:()=>"The instructions changed."},
  setup:{es:()=>"El proveedor, modelo o nivel cambió.",en:()=>"The provider, model or level changed."},
  others:{es:()=>"Cambió qué skills están apagadas o reemplazadas.",en:()=>"Which skills are switched off or replaced changed."},
  added:{es:n=>`Skill añadida: ${n}.`,en:n=>`Skill added: ${n}.`},
  removed:{es:n=>`Skill quitada: ${n}.`,en:n=>`Skill removed: ${n}.`},
  changed:{es:n=>`Skill modificada: ${n}.`,en:n=>`Skill modified: ${n}.`},
  problems:{es:()=>"Cambió lo que no se pudo mostrar completo.",en:()=>"What could not be shown in full changed."},
};
export const REVIEW_CHANGE_KINDS=Object.keys(REVIEW_CHANGE_TEXT) as ReviewChange["kind"][];
export function reviewChangeText(change:ReviewChange,language:"es"|"en"):string{
  const entry=REVIEW_CHANGE_TEXT[change.kind];
  return entry?entry[language](("name" in change)?change.name:""):(language==="es"?"Algo cambió.":"Something changed.");
}
