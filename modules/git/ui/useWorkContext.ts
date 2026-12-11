import {useCallback,useEffect,useRef,useState} from "react";
import {GitError,gitOverview,selectWorkScope,toProblem,workScope} from "./api";
import {normalizeScope} from "./logic";
import type {Overview,Problem,WorkScope} from "./types";

/** The department's work scope (which project / worktree its agents work in) plus the Git overview that names the choices.
 *  The engine owns the selection; every view that calls this hook re-reads it when any of them changes it
 *  ("sheansuke-scope-changed"), when worktrees change, and when the window comes back to the front. So the header selector and
 *  the Changes tab always show the same thing. */
export function useWorkContext(departmentId:string,enabled=true){
  const [overview,setOverview]=useState<Overview|null>(null);
  const [scope,setScope]=useState<WorkScope>({projectId:null,worktreeId:null});
  const [loaded,setLoaded]=useState(false);
  const [failed,setFailed]=useState(false);
  const alive=useRef(true);
  const seq=useRef(0);
  useEffect(()=>{alive.current=true;return()=>{alive.current=false}},[]);
  const refresh=useCallback(async()=>{
    const mine=++seq.current;
    try{
      const [data,stored]=await Promise.all([gitOverview(departmentId),workScope(departmentId)]);
      if(!alive.current||mine!==seq.current)return;
      setOverview(data);setScope(normalizeScope(data,stored));setFailed(false);setLoaded(true);
    }catch{if(alive.current&&mine===seq.current){setFailed(true);setLoaded(true)}}
  },[departmentId]);
  useEffect(()=>{
    if(!enabled)return;
    void refresh();
    const changed=()=>void refresh();
    window.addEventListener("sheansuke-worktrees-changed",changed);
    window.addEventListener("sheansuke-scope-changed",changed);
    window.addEventListener("focus",changed);
    return()=>{window.removeEventListener("sheansuke-worktrees-changed",changed);window.removeEventListener("sheansuke-scope-changed",changed);window.removeEventListener("focus",changed)};
  },[enabled,refresh]);
  /** Saves a new scope. Returns the engine's refusal (busy, invalid…) instead of throwing. */
  const choose=useCallback(async(projectId:string|null,worktreeId:string|null):Promise<Problem|null>=>{
    try{await selectWorkScope(departmentId,projectId,projectId?worktreeId:null);setScope({projectId,worktreeId:projectId?worktreeId:null});return null}
    catch(error){return error instanceof GitError?error.problem:toProblem(error)}
  },[departmentId]);
  return {overview,scope,loaded,failed,refresh,choose};
}
