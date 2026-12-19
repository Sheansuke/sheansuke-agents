import type {GitDetail,GitOverview,GitSide} from "../../git";
import type {CommandRun} from "../../agent-commands";
import type {FileChange} from "./types";

/** Preserve case on Unix paths. Windows paths can come from either platform's separators. */
export function reviewPath(path:string):string{
  const clean=path.replace(/^\\\\\?\\/,"").replace(/\\/g,"/").replace(/\/+$/,"");
  return /^(?:[a-z]:\/|\/\/)/i.test(clean)?clean.toLowerCase():clean;
}

export type ReviewRepo={id:string;root:string};
export function reviewRepos(overview:GitOverview):ReviewRepo[]{
  return [...overview.repos.filter(r=>r.state==="ok").map(r=>({id:r.id,root:r.root})),
    ...overview.worktrees.map(w=>({id:w.id,root:w.path}))]
    .sort((a,b)=>reviewPath(b.root).length-reviewPath(a.root).length);
}

/** Match a recorded path to its most specific checkout before consulting Git status. */
export function reviewTargets(files:readonly FileChange[],repos:readonly ReviewRepo[]):Map<string,Set<string>>{
  const result=new Map<string,Set<string>>();
  const sorted=[...repos].sort((a,b)=>reviewPath(b.root).length-reviewPath(a.root).length);
  for(const file of files){
    if(file.undone||file.kind==="folder")continue;
    for(const path of [file.path,...(file.to?[file.to]:[])]){
      const p=reviewPath(path);
      const repo=sorted.find(r=>p.startsWith(reviewPath(r.root)+"/"));
      if(!repo)continue;
      const paths=result.get(repo.id)??new Set<string>();
      paths.add(p);result.set(repo.id,paths);
    }
  }
  return result;
}

export type ReviewDiff={repo:string;root:string;path:string;side:GitSide};
/** Only return paths that Git itself listed, as required by the diff endpoint. */
export function reviewDiffs(detail:GitDetail,paths:ReadonlySet<string>):ReviewDiff[]{
  const sides:[GitSide,GitDetail["staged"]][]=[["staged",detail.staged],["unstaged",detail.unstaged],["untracked",detail.untracked],["conflict",detail.conflicts]];
  return sides.flatMap(([side,changes])=>changes.filter(c=>paths.has(reviewPath(detail.root+"/"+c.path)))
    .map(c=>({repo:detail.id,root:detail.root,path:c.path,side})));
}

export function taskCommandRuns(runs:readonly CommandRun[],departmentId:string,flowId:string):CommandRun[]{
  return runs.filter(r=>r.departmentId===departmentId&&r.flowId===flowId);
}
