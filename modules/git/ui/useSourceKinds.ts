import {useCallback,useEffect,useRef,useState} from "react";
import {gitOverview} from "./api";
import {sourceKind,type SourceKind} from "./logic";
import type {Overview} from "./types";

/** Which assigned folders are Git repositories, for the Sources tab. Reads Git only while `active` and when worktrees or the
 *  folder list change ("sheansuke-folders-changed"); `unknown` until it is read or when Git is not installed. */
export function useSourceKinds(departmentId:string,active:boolean){
  const [overview,setOverview]=useState<Overview|null>(null);
  const alive=useRef(true);
  const seq=useRef(0);
  useEffect(()=>{alive.current=true;return()=>{alive.current=false}},[]);
  const refresh=useCallback(async()=>{
    const mine=++seq.current;
    try{const data=await gitOverview(departmentId);if(alive.current&&mine===seq.current)setOverview(data)}
    catch{if(alive.current&&mine===seq.current)setOverview(null)}
  },[departmentId]);
  useEffect(()=>{
    if(!active)return;
    void refresh();
    const changed=()=>void refresh();
    window.addEventListener("sheansuke-folders-changed",changed);
    window.addEventListener("sheansuke-worktrees-changed",changed);
    window.addEventListener("focus",changed);
    return()=>{window.removeEventListener("sheansuke-folders-changed",changed);window.removeEventListener("sheansuke-worktrees-changed",changed);window.removeEventListener("focus",changed)};
  },[active,refresh]);
  const kindOf=useCallback((folderId:string):SourceKind=>overview&&overview.git.available?sourceKind(overview,folderId):"unknown",[overview]);
  return {kindOf,refresh,known:!!overview&&overview.git.available};
}
