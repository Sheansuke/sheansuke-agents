import {invoke,isTauri} from "@tauri-apps/api/core";
import type {AgentId} from "../../../web/types";
import type {AgentSkills,ImportChoice,ImportPreview,ImportResult,SkillInput,SkillsBudgetSetting} from "./rules";

/** Who keeps the skills the app edits: an agent (its own) or a department (.agents\skills of its folder, shared by
 * its agents). Skills of assigned folders are read only, so they have no owner here. */
export type SkillOwner={kind:"agent";id:AgentId}|{kind:"department";id:string};

/** Every call returns the owner's skills as they are after the change. Errors carry a "skill.*" code. */
const headers={"Content-Type":"application/json","X-Sheansuke-UI":"v1"};
const base=(owner:SkillOwner)=>(owner.kind==="agent"?"/api/agents/":"/api/departments/")+encodeURIComponent(owner.id);
const command=(owner:SkillOwner,action:"list"|"create"|"update"|"delete")=>owner.kind==="agent"
  ?{list:"agent_skills",create:"create_agent_skill",update:"update_agent_skill",delete:"delete_agent_skill"}[action]
  :{list:"department_skills",create:"create_department_skill",update:"update_department_skill",delete:"delete_department_skill"}[action];
async function send(url:string,method:string,body?:unknown):Promise<AgentSkills>{
  const r=await fetch(url,{method,headers,body:body===undefined?undefined:JSON.stringify(body)});
  if(!r.ok)throw Error((await r.text()).trim()||"skill.disk");
  return r.json();
}
export async function listSkills(owner:SkillOwner):Promise<AgentSkills>{
  if(isTauri())return invoke(command(owner,"list"),{id:owner.id});
  const r=await fetch(base(owner)+"/skills");if(!r.ok)throw Error((await r.text()).trim()||"skill.disk");return r.json();
}
export async function createSkill(owner:SkillOwner,input:SkillInput):Promise<AgentSkills>{
  if(isTauri())return invoke(command(owner,"create"),{id:owner.id,...input});
  return send(base(owner)+"/skills","POST",input);
}
export async function updateSkill(owner:SkillOwner,current:string,input:SkillInput):Promise<AgentSkills>{
  if(isTauri())return invoke(command(owner,"update"),{id:owner.id,current,...input});
  return send(base(owner)+"/skills/"+encodeURIComponent(current),"PUT",input);
}
export async function deleteSkill(owner:SkillOwner,name:string):Promise<AgentSkills>{
  if(isTauri())return invoke(command(owner,"delete"),{id:owner.id,name});
  return send(base(owner)+"/skills/"+encodeURIComponent(name),"DELETE");
}
/** Switches are per agent, for skills of any origin (agent, department, folder:<id>). */
export async function switchSkill(id:AgentId,origin:string,name:string,enabled:boolean):Promise<AgentSkills>{
  if(isTauri())return invoke("switch_agent_skill",{id,origin,name,enabled});
  return send(base({kind:"agent",id})+"/skill-switches","PUT",{origin,name,enabled});
}
/** An independent copy for an agent: from another agent or from a department ("Copy to agent"). */
export async function copySkill(owner:SkillOwner,name:string,targetAgentId:AgentId):Promise<AgentSkills>{
  if(isTauri())return invoke(owner.kind==="agent"?"copy_agent_skill":"copy_department_skill",{id:owner.id,name,targetAgentId});
  return send(base(owner)+"/skills/"+encodeURIComponent(name)+"/copy","POST",{targetAgentId});
}
/** "Promote to department skill": a copy of the agent's skill in its department's folder. */
export async function promoteSkill(id:AgentId,name:string):Promise<AgentSkills>{
  if(isTauri())return invoke("promote_agent_skill",{id,name});
  return send(base({kind:"agent",id})+"/skills/"+encodeURIComponent(name)+"/promote","POST");
}
/** Step 1 of a .zip import: the engine checks and unpacks it into a staging folder; nothing is added yet. */
export async function previewImport(owner:SkillOwner,zip:ArrayBuffer):Promise<ImportPreview>{
  if(isTauri())return invoke("preview_skill_import",new Uint8Array(zip),{headers:{[owner.kind==="agent"?"agent-id":"department-id"]:owner.id}});
  const r=await fetch(base(owner)+"/skill-imports",{method:"POST",headers:{"Content-Type":"application/zip","X-Sheansuke-UI":"v1"},body:zip});
  if(!r.ok)throw Error((await r.text()).trim()||(r.status===413?"skill.zipTooLarge":"skill.disk"));
  return r.json();
}
/** Step 2: adds the chosen skills. Skills without a choice are skipped. */
export async function commitImport(owner:SkillOwner,token:string,choices:ImportChoice[]):Promise<ImportResult>{
  if(isTauri())return invoke("commit_skill_import",{id:owner.id,token,choices,department:owner.kind==="department"});
  const r=await fetch(base(owner)+"/skill-imports/"+encodeURIComponent(token),{method:"POST",headers,body:JSON.stringify({choices})});
  if(!r.ok)throw Error((await r.text()).trim()||"skill.disk");
  return r.json();
}
export async function cancelImport(owner:SkillOwner,token:string):Promise<void>{
  if(isTauri()){await invoke("cancel_skill_import",{token});return}
  await fetch(base(owner)+"/skill-imports/"+encodeURIComponent(token),{method:"DELETE",headers});
}

/** The global limit of skills text sent with each turn (Settings › Agents). Errors carry a "skill.*" code. */
export async function getSkillsBudget():Promise<SkillsBudgetSetting>{
  if(isTauri())return invoke("skills_budget");
  const r=await fetch("/api/skills-budget");if(!r.ok)throw Error((await r.text()).trim()||"skill.disk");return r.json();
}
/** budget null = no limit. The engine validates the range again. */
export async function setSkillsBudget(budget:number|null):Promise<SkillsBudgetSetting>{
  if(isTauri())return invoke("set_skills_budget",{budget});
  const r=await fetch("/api/skills-budget",{method:"PUT",headers,body:JSON.stringify({budget})});
  if(!r.ok)throw Error((await r.text()).trim()||"skill.disk");return r.json();
}
