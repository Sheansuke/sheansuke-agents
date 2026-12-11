import type {Change,Detail,Overview,Project,RepoCard,WorkScope,Worktree} from "./types";
import type {FileActivityEntry} from "../../agent-files/ui/types";

/** Same text for the same path whatever the separators, case (Windows) or `\\?\` prefix (same rule as file-explorer/ui/changes.ts). */
export function normalizePath(path:string):string{
  return path.replace(/^\\\\\?\\/,"").replace(/\\/g,"/").replace(/\/+$/,"").toLowerCase();
}
/** A path inside a repository: its top folder plus the repo-relative path, as text. */
export const joinPath=(root:string,relative:string)=>root.replace(/[\\/]+$/,"")+"/"+relative;

// ---- Diff text → lines -------------------------------------------------------------------------------------

export type DiffLine={kind:"meta"|"hunk"|"add"|"del"|"ctx"|"noeol";text:string;old?:number;now?:number};
/** Splits a unified diff into lines with their numbers. The `diff --git`, `index`, `---` and `+++` lines are not shown (the file is named
 *  above); mode and rename lines are kept as "meta". */
export function parseDiff(text:string):DiffLine[]{
  const out:DiffLine[]=[];
  let old=0,now=0,inHunk=false;
  for(const raw of text.split("\n")){
    if(raw===""&&!inHunk)continue;
    const hunk=/^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@ ?(.*)$/.exec(raw);
    if(hunk){old=Number(hunk[1]);now=Number(hunk[2]);inHunk=true;out.push({kind:"hunk",text:raw});continue}
    if(!inHunk){
      if(/^(diff --git|index |--- |\+\+\+ )/.test(raw))continue;
      out.push({kind:"meta",text:raw});continue;
    }
    if(raw.startsWith("\\")){out.push({kind:"noeol",text:raw});continue}
    if(raw.startsWith("+")){out.push({kind:"add",text:raw.slice(1),now:now++});continue}
    if(raw.startsWith("-")){out.push({kind:"del",text:raw.slice(1),old:old++});continue}
    out.push({kind:"ctx",text:raw.startsWith(" ")?raw.slice(1):raw,old:old++,now:now++});
  }
  // The text ends with a newline: do not show an empty last context line.
  while(out.length&&out[out.length-1].kind==="ctx"&&out[out.length-1].text===""&&text.endsWith("\n"))out.pop();
  return out;
}

// ---- What Sheansuke itself recorded -----------------------------------------------------------------------------

export type RecordedOp="write"|"edit"|"createFolder"|"move"|"delete";
export type Recorded={agentName:string;op:RecordedOp;time:number;flowId?:string};
const CHANGING:ReadonlySet<string>=new Set(["write","edit","createFolder","move","delete"]);
/** The file log reduced to what agents DID to paths (newest first, at most `perPath` per path). It says what Sheansuke saw an agent do
 *  through its own file tools: not what Git shows (which also holds the user's work and anything done by shell or MCP). */
export function recordedByPath(entries:FileActivityEntry[],perPath=5):Map<string,Recorded[]>{
  const out=new Map<string,Recorded[]>();
  const add=(path:string|undefined,item:Recorded)=>{
    if(!path)return;
    const key=normalizePath(path);
    const list=out.get(key)??[];
    list.push(item);
    out.set(key,list);
  };
  for(const e of entries){
    if(e.agentId==="user"||e.outcome!=="done"||!CHANGING.has(e.op))continue;
    const item:Recorded={agentName:e.agentName,op:e.op as RecordedOp,time:e.time,flowId:e.flowId};
    add(e.path,item);
    if(e.op==="move")add(e.to,item);
  }
  for(const [key,list] of out)out.set(key,list.sort((a,b)=>b.time-a.time).slice(0,perPath));
  return out;
}
/** What was recorded for a changed path of a repository; for an untracked folder, anything recorded below it. */
export function recordedFor(map:Map<string,Recorded[]>,root:string,change:Change):Recorded[]{
  const key=normalizePath(joinPath(root,change.path));
  const own=map.get(key)??[];
  if(!change.dir)return own;
  const prefix=key+"/";
  const below:Recorded[]=[];
  for(const [k,list] of map)if(k.startsWith(prefix))below.push(...list);
  return [...own,...below].sort((a,b)=>b.time-a.time).slice(0,5);
}
/** Distinct agent names of a list, newest first. */
export const agentsOf=(items:Recorded[])=>[...new Set(items.map(i=>i.agentName))];

// ---- Lists and repositories ---------------------------------------------------------------------------------------

export type Section="conflicts"|"staged"|"unstaged"|"untracked";
export const SECTIONS:Section[]=["conflicts","staged","unstaged","untracked"];
export function listed(detail:Detail):number{return detail.staged.length+detail.unstaged.length+detail.untracked.length+detail.conflicts.length}
/** Files Git reported that the list does not carry (the list is capped; the counters are not). */
export function omittedCount(detail:Detail):number{
  const total=detail.counts.staged+detail.counts.unstaged+detail.counts.untracked+detail.counts.conflicts;
  return Math.max(0,total-listed(detail));
}
export const totalChanges=(c:RepoCard["counts"])=>c.staged+c.unstaged+c.untracked+c.conflicts;
/** The section's files, optionally only those the file log has a record for. */
export function visible(detail:Detail,section:Section,recorded:Map<string,Recorded[]>,onlyRecorded:boolean):Change[]{
  const list=detail[section];
  return onlyRecorded?list.filter(c=>recordedFor(recorded,detail.root,c).length>0):list;
}
/** Which repository to open without asking: the saved one if it is still there, the only one (unless `listFirst`), or none. */
export function pickRepo(repos:RepoCard[],saved:string|null,listFirst=false):string|null{
  if(saved&&repos.some(r=>r.id===saved))return saved;
  return !listFirst&&repos.length===1?repos[0].id:null;
}
/** "dir/" and "file.ts" of a repo-relative path. */
export function splitPath(path:string):{dir:string;name:string}{
  const i=path.lastIndexOf("/");
  return i<0?{dir:"",name:path}:{dir:path.slice(0,i+1),name:path.slice(i+1)};
}

// ---- Work scope: project and worktree ---------------------------------------------------------------------------

/** Everything the department can be limited to: its Git repositories and its folders without Git. The department's own folder is not a project. */
export function projectsOf(overview:Overview):Project[]{
  const git:Project[]=overview.repos.map(r=>({id:r.id,name:r.name,git:true,branch:r.head.branch,detached:r.head.detached,path:r.root,state:r.state}));
  const plain:Project[]=overview.withoutGit.filter(f=>f.key!=="department").map(f=>({id:f.key,name:f.label||f.key,git:false,path:f.label||f.key}));
  return [...git,...plain];
}
export const worktreesOf=(overview:Overview,projectId:string|null):Worktree[]=>projectId?overview.worktrees.filter(w=>w.repoId===projectId):[];
/** A worktree stored by an older version has no project: it belongs to the repository the worktree lists. */
export function normalizeScope(overview:Overview,scope:WorkScope):WorkScope{
  if(scope.projectId||!scope.worktreeId)return scope;
  const owner=overview.worktrees.find(w=>w.id===scope.worktreeId)?.repoId??null;
  return owner?{projectId:owner,worktreeId:scope.worktreeId}:scope;
}
export type ScopeKind="all"|"main"|"worktree";
export const scopeKind=(scope:WorkScope):ScopeKind=>scope.worktreeId?"worktree":scope.projectId?"main":"all";
/** What the Changes tab shows: the whole department, one repository (the project's main copy or a worktree), or "not applicable". */
export type ChangesTarget={kind:"all"}|{kind:"repo";id:string}|{kind:"notApplicable";name:string}|{kind:"missing"};
export function changesTarget(overview:Overview,scope:WorkScope):ChangesTarget{
  const s=normalizeScope(overview,scope);
  if(s.worktreeId)return overview.worktrees.some(w=>w.id===s.worktreeId)?{kind:"repo",id:s.worktreeId}:{kind:"missing"};
  if(!s.projectId)return {kind:"all"};
  if(overview.repos.some(r=>r.id===s.projectId))return {kind:"repo",id:s.projectId};
  const plain=overview.withoutGit.find(f=>f.key===s.projectId);
  return plain?{kind:"notApplicable",name:plain.label||plain.key}:{kind:"missing"};
}
export type SourceKind="git"|"plain"|"contains-git"|"unknown";
/** Whether an assigned folder (`folder:<id>`) is a Git repository, has none, or only holds repositories (`folder:<id>#child`). */
export function sourceKind(overview:Overview,folderId:string):SourceKind{
  const key="folder:"+folderId;
  const keys=overview.repos.flatMap(r=>r.sources.map(s=>s.key));
  if(keys.includes(key))return "git";
  if(overview.withoutGit.some(f=>f.key===key))return "plain";
  if(keys.some(k=>k.startsWith(key+"#"))||overview.repos.some(r=>r.id.startsWith(key+"#")))return "contains-git";
  return "unknown";
}
