/** Agent skills as the engine returns them, plus the same input rules the engine applies (shown before saving). */

/** kind "agent": the agent's own skill. "department": .agents/skills of the department folder (edited in the app).
 * "folder": .agents/skills of a folder assigned to the department (read only: the app never writes there). */
export type SkillOrigin={kind:"agent"}|{kind:"department"}|{kind:"folder";id:string;path:string};
/** active: the agent sees it. disabled: the agent switched it off. shadowed: a more specific skill with the same name wins. */
export type SkillStatus="active"|"disabled"|"shadowed";
/** How an active skill reaches the agent each turn: whole, as name + description only, or not at all (over the budget). */
export type SkillDelivery="full"|"catalogOnly"|"omitted";
/** A file of a skill folder. executable: script or program (scripts/ folder, .py/.sh/.ps1/.exe…, or Unix execute bit). */
export type SkillFile={path:string;bytes:number;executable:boolean};
/** Every file of the skill folder (SKILL.md first). truncated: more files than listed. */
export type SkillFiles={list:SkillFile[];truncated:boolean};
/** body: content to read or edit (at most maxBody characters); bodyTruncated: a hand-made SKILL.md longer than that (not editable here). */
export type AgentSkill={name:string;description:string;origin:SkillOrigin;originKey:string;status:SkillStatus;shadowedBy:string|null;chars:number;delivery:SkillDelivery|null;body?:string;bodyTruncated?:boolean;files?:SkillFiles};
/** folder: skill folder name, or the whole path when the place itself has the problem. origin: origin key where it was found. */
export type SkillProblem={folder:string;code:string;origin?:string};
/** For an agent: its resolved catalog and the engine's delivery plan (`used` characters of `budget`, each active skill's `delivery`).
 * budget null = no limit. For a department: its own skills plus those of its assigned folders (budget 0, used 0). */
export type AgentSkills={skills:AgentSkill[];problems:SkillProblem[];budget:number|null;used:number;maxBody:number;maxDescription:number;maxSkills:number;maxSourceSkills?:number};
export type SkillInput={name:string;description:string;body:string};

/** A skill found in a .zip, before it is imported. */
export type ImportedSkill={index:number;folder:string;name:string;description:string;chars:number;files:SkillFiles;problem:string|null;needsRename:boolean;conflict:boolean};
export type ImportPreview={token:string;owner:string;skills:ImportedSkill[];ignored:number;freeSlots:number};
export type ImportAction="import"|"rename"|"replace"|"skip";
export type ImportChoice={index:number;action:ImportAction;name?:string};
export type ImportResult={imported:string[];skills:AgentSkills};
/** Same as the engine: largest .zip accepted. */
export const MAX_ZIP_BYTES=20*1024*1024;

/** Files other than SKILL.md: scripts/, references/, assets/… */
export const resources=(files:SkillFiles|undefined)=>(files?.list??[]).filter(file=>file.path!=="SKILL.md");
export const hasExecutables=(files:SkillFiles|undefined)=>(files?.list??[]).some(file=>file.executable);
/** "1.2 MB", "340 KB", "12 B". */
export function formatBytes(bytes:number,language:string){
  const units=["B","KB","MB","GB"];let value=bytes;let unit=0;
  while(value>=1024&&unit<units.length-1){value/=1024;unit++}
  return `${unit===0?value:value.toLocaleString(language,{maximumFractionDigits:value<10?1:0})} ${units[unit]}`;
}
/** A free name for a renamed import: "pdf" -> "pdf-2", "pdf-3"… */
export function freeName(base:string,taken:string[]){
  const clean=validSkillName(base)?base:suggestSkillName(base)||"skill";
  for(let i=2;i<1000;i++){const name=`${clean.slice(0,MAX_SKILL_NAME-1-String(i).length)}-${i}`;if(!taken.includes(name))return name}
  return clean;
}
/** The choice each skill starts with: import as is when possible, otherwise rename to a free name; broken ones are skipped. */
export function defaultChoices(preview:ImportPreview,ownNames:string[]):ImportChoice[]{
  const used=[...ownNames];
  return preview.skills.map(skill=>{
    if(skill.problem)return {index:skill.index,action:"skip"};
    if(!skill.needsRename&&!skill.conflict&&!used.includes(skill.name)){used.push(skill.name);return {index:skill.index,action:"import"}}
    // An invalid name becomes its suggested form ("My Skill" -> "my-skill") when that is free; otherwise name-2, name-3…
    const suggested=suggestSkillName(skill.name);
    const name=skill.needsRename&&validSkillName(suggested)&&!used.includes(suggested)?suggested:freeName(skill.name,used);
    used.push(name);return {index:skill.index,action:"rename",name};
  });
}
/** Final names that would collide (with each other or with skills the agent keeps). */
export function choiceProblems(preview:ImportPreview,choices:ImportChoice[],ownNames:string[]):Record<number,"invalidName"|"nameTaken"|"importDuplicate">{
  const out:Record<number,"invalidName"|"nameTaken"|"importDuplicate">={};
  const seen=new Map<string,number>();
  for(const choice of choices){
    const skill=preview.skills.find(s=>s.index===choice.index);
    if(!skill||choice.action==="skip")continue;
    const name=choice.action==="rename"?(choice.name??"").trim():skill.name;
    if(!validSkillName(name)){out[choice.index]="invalidName";continue}
    if(choice.action!=="replace"&&ownNames.includes(name)){out[choice.index]="nameTaken";continue}
    if(seen.has(name)){out[choice.index]="importDuplicate";continue}
    seen.set(name,choice.index);
  }
  return out;
}

export const MAX_SKILL_NAME=64;
/** Lowercase letters, digits and hyphens; no hyphen at either end and no "--" (Agent Skills format). */
export function validSkillName(name:string){return name.length>0&&name.length<=MAX_SKILL_NAME&&/^[a-z0-9]+(-[a-z0-9]+)*$/.test(name)}
/** Suggests a valid name from free text: "Revisar PRs rápido" -> "revisar-prs-rapido". */
export function suggestSkillName(text:string){return text.normalize("NFD").replace(/[̀-ͯ]/g,"").toLowerCase().replace(/[^a-z0-9]+/g,"-").replace(/^-+|-+$/g,"").slice(0,MAX_SKILL_NAME).replace(/-+$/,"")}
/** Same cleaning as the engine. */
export const cleanDescription=(text:string)=>text.replace(/[\r\n]+/g," ").trim();
export const cleanBody=(text:string)=>text.replace(/\r\n?/g,"\n").trim();
/** Characters as the engine counts them (Unicode code points). */
export const countChars=(text:string)=>Array.from(text).length;

export type SkillCheck={name?:"invalidName"|"nameTaken";description?:"descriptionRequired"|"descriptionTooLong";body?:"bodyRequired"|"bodyTooLong"};
/** Problems to show next to each field. `taken` holds the names of the agent's other own skills. */
export function checkSkill(input:SkillInput,limits:{maxDescription:number;maxBody:number},taken:string[]):SkillCheck{
  const out:SkillCheck={};
  const name=input.name.trim();
  if(!validSkillName(name))out.name="invalidName";else if(taken.includes(name))out.name="nameTaken";
  const description=cleanDescription(input.description);
  if(!description)out.description="descriptionRequired";else if(countChars(description)>limits.maxDescription)out.description="descriptionTooLong";
  const body=cleanBody(input.body);
  if(!body)out.body="bodyRequired";else if(countChars(body)>limits.maxBody)out.body="bodyTooLong";
  return out;
}

/** Who "wins" label key for a shadowed row: "agent", "department" or "folder". */
export const originKind=(key:string|null|undefined)=>!key?"":key.startsWith("folder:")?"folder":key;
/** Problems grouped by place, in the order the places are resolved (agent, department, folders). */
export function problemsByOrigin(problems:SkillProblem[]){
  const rank=(key:string)=>key==="agent"?0:key==="department"?1:2;
  const groups=new Map<string,SkillProblem[]>();
  for(const problem of problems){const key=problem.origin??"agent";groups.set(key,[...(groups.get(key)??[]),problem])}
  return [...groups.entries()].sort((a,b)=>rank(a[0])-rank(b[0]));
}

export type ZipDropCheck="ok"|"none"|"many"|"notZip"|"tooBig";
/** What a drop of files on the skills area means: exactly one .zip within the size limit (the engine checks the content). */
export function checkDroppedZip(files:{name:string;size:number}[]):ZipDropCheck{
  if(files.length===0)return "none";
  if(files.length>1)return "many";
  if(!/\.zip$/i.test(files[0].name.trim()))return "notZip";
  if(files[0].size>MAX_ZIP_BYTES)return "tooBig";
  return "ok";
}

/** The global limit of skills text sent per turn (Settings › Agents). budget null = no limit. */
export type SkillsBudgetSetting={budget:number|null;default:number;min:number;max:number;codexLimit:number};

/** The active skills grouped by how the engine delivers them: nothing is dropped without showing up in one of these lists. */
export function deliverySummary(skills:AgentSkill[]){
  const active=skills.filter(skill=>skill.status==="active");
  const names=(kind:SkillDelivery)=>active.filter(skill=>skill.delivery===kind).map(skill=>skill.name);
  return {full:names("full"),catalogOnly:names("catalogOnly"),omitted:names("omitted")};
}

/** What the user typed in the limit field: a whole number of characters within range (thousands separators and spaces
 * are ignored), or null when it is not one. Same range as the engine, which validates again. */
export function parseBudgetInput(text:string,limits:{min:number;max:number}):number|null{
  const digits=text.replace(/[\s.,_']/g,"");
  if(!/^\d{1,9}$/.test(digits))return null;
  const value=Number(digits);
  return value>=limits.min&&value<=limits.max?value:null;
}
