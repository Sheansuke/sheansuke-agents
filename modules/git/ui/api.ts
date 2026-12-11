import {invoke,isTauri} from "@tauri-apps/api/core";
import type {Detail,Diff,Overview,Problem,Side} from "./types";

/** Engine calls for Git review and explicit worktree creation. Refusals are thrown as GitError carrying the engine's Problem. */
export class GitError extends Error{problem:Problem;constructor(problem:Problem){super(problem.code);this.problem=problem}}
export function toProblem(raw:unknown):Problem{
  const text=String(raw instanceof Error?raw.message:raw).replace(/^Error:\s*/,"").trim();
  try{const value=JSON.parse(text);if(value&&typeof value.code==="string")return value as Problem}catch{/* not JSON */}
  return {code:"failed"};
}
const base=(id:string)=>"/api/departments/"+encodeURIComponent(id)+"/git";
async function get<T>(command:string,args:Record<string,unknown>,url:string):Promise<T>{
  try{
    if(isTauri())return await invoke<T>(command,args);
    const r=await fetch(url);
    if(!r.ok)throw Error(await r.text());
    return await r.json();
  }catch(error){throw error instanceof GitError?error:new GitError(toProblem(error))}
}
/** Git itself and one card per repository the department's folders belong to. */
export const gitOverview=(departmentId:string)=>get<Overview>("git_overview",{departmentId},base(departmentId));
/** One repository: its card and the changed files (limited to the assigned folders). */
export const gitStatus=(departmentId:string,repo:string)=>get<Detail>("git_status",{departmentId,repo},base(departmentId)+"/status?repo="+encodeURIComponent(repo));
/** The diff of one file; `path` must be one the last status listed. */
export const gitDiff=(departmentId:string,repo:string,side:Side,path:string)=>get<Diff>("git_diff",{departmentId,repo,side,path},base(departmentId)+"/diff?repo="+encodeURIComponent(repo)+"&side="+side+"&path="+encodeURIComponent(path));
export async function gitCreateWorktree(departmentId:string,repo:string,name:string,branch:string):Promise<{id:string;path:string;branch?:string}> {
  const args={departmentId,repo,name,branch};
  try{
    if(isTauri())return await invoke<{id:string;path:string;branch?:string}>("git_create_worktree",args);
    const r=await fetch(base(departmentId)+"/worktrees",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify({repo,name,branch})});
    if(!r.ok)throw Error(await r.text());
    return await r.json();
  }catch(error){throw error instanceof GitError?error:new GitError(toProblem(error))}
}
