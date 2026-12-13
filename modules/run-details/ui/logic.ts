/** Pure logic of the run details (no React). Tests: node --experimental-strip-types --test modules/run-details/ui/logic.test.ts */
import type {RunRecord,RunSkill,SkillDelivery,Source} from "./types";
/** A local model under the name the user picked, not the app's 32k copy of it. */
const modelDisplay=(model:string)=>model.replace(/-ctx32k$/,"");

/** A token count for people: exact below 10,000, then "12.3k" / "1.2M". null stays null (shown as not available). */
export function tokens(n:number|null|undefined):string|null{
  if(n==null||!Number.isFinite(n)||n<0)return null;
  if(n<10_000)return n.toLocaleString("en-US");
  if(n<1_000_000)return `${(n/1000).toFixed(n<100_000?1:0).replace(/\.0$/,"")}k`;
  return `${(n/1_000_000).toFixed(1).replace(/\.0$/,"")}M`;
}

/** Wall time: "850 ms", "4.2 s", "2 min 5 s". */
export function elapsed(ms:number):string{
  if(!Number.isFinite(ms)||ms<0)return "—";
  if(ms<1000)return `${Math.round(ms)} ms`;
  if(ms<60_000)return `${(ms/1000).toFixed(ms<10_000?1:0).replace(/\.0$/,"")} s`;
  const s=Math.round(ms/1000);
  return `${Math.floor(s/60)} min${s%60?` ${s%60} s`:""}`;
}

/** The model to show and where it comes from: what the provider reported, else what was requested, else the client default. */
export function modelShown(run:RunRecord):{model:string|null;source:Source}{
  if(run.reportedModel)return {model:modelDisplay(run.reportedModel),source:"reported"};
  if(run.requestedModel)return {model:modelDisplay(run.requestedModel),source:"requested"};
  return {model:null,source:"none"};
}

/** Source of the token numbers: none when the provider gave no usage. */
export function usageSource(run:RunRecord):Source{
  if(!run.usage)return "none";
  return run.usage.derived?"derived":"reported";
}

export const DELIVERIES:readonly SkillDelivery[]=["full","onDemand","catalogOnly","omitted"];
/** How many skills went each way, in a fixed order, leaving out the ways no skill went. */
export function skillCounts(skills:RunSkill[]):{delivery:SkillDelivery;count:number}[]{
  return DELIVERIES.map(delivery=>({delivery,count:skills.filter(s=>s.delivery===delivery).length})).filter(x=>x.count>0);
}

const PROVIDERS:Record<string,string>={claude:"Claude",codex:"Codex",antigravity:"Antigravity"};
/** "Ollama" when the run used a local model (then `id` is only the platform CLI that ran it). */
export function providerName(id:string,runtime?:string|null):string{return runtime==="ollama"?"Ollama":(PROVIDERS[id]??id)}
/** The platform of a local-model run ("Claude Code"), null for any other run. */
export function platformName(id:string,runtime?:string|null):string|null{return runtime==="ollama"?({claude:"Claude Code",codex:"Codex CLI"} as Record<string,string>)[id]??id:null}
