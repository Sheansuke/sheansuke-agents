import React,{useCallback,useEffect,useState} from "react";
import type {Language} from "../../../web/types";
import {activeWorktree,gitOverview,GitError,selectActiveWorktree,toProblem} from "./api";
import type {Overview,Worktree} from "./types";

const copy={
  es:{label:"Worktree activo",all:"Todos · contexto del departamento",loading:"Cargando worktrees…",stale:"El worktree seleccionado ya no está disponible",busy:"Termina el flujo o la respuesta actual antes de cambiar de worktree",failed:"No se pudo cambiar el worktree activo."},
  en:{label:"Active worktree",all:"All · department context",loading:"Loading worktrees…",stale:"The selected worktree is no longer available",busy:"Finish the current flow or reply before switching worktrees",failed:"Could not change the active worktree."},
} as const;

/** Department-wide work context. The engine validates and persists every selection. */
export function WorktreeContextSelector({departmentId,language}:{departmentId:string;language:Language}){
  const [overview,setOverview]=useState<Overview|null>(null);
  const [selected,setSelected]=useState<string|null>(null);
  const [loading,setLoading]=useState(true);
  const [saving,setSaving]=useState(false);
  const [error,setError]=useState("");
  const c=copy[language];
  const refresh=useCallback(async()=>{
    setLoading(true);
    try{const [data,id]=await Promise.all([gitOverview(departmentId),activeWorktree(departmentId)]);setOverview(data);setSelected(id);setError("")}
    catch{setError(c.failed)}finally{setLoading(false)}
  },[departmentId,c.failed]);
  useEffect(()=>{
    void refresh();
    const changed=()=>void refresh();
    window.addEventListener("sheansuke-worktrees-changed",changed);
    window.addEventListener("focus",changed);
    return()=>{window.removeEventListener("sheansuke-worktrees-changed",changed);window.removeEventListener("focus",changed)};
  },[refresh]);
  const worktrees=overview?.worktrees??[];
  const stale=!!selected&&!worktrees.some(item=>item.id===selected);
  if(!loading&&!worktrees.length&&!selected&&!error)return null;
  async function change(value:string){
    const next=value||null;if(next===selected)return;
    setSaving(true);setError("");
    try{await selectActiveWorktree(departmentId,next);setSelected(next)}
    catch(error){const problem=error instanceof GitError?error.problem:toProblem(error);setError(problem.code==="worktreeContextBusy"?c.busy:c.failed)}
    finally{setSaving(false)}
  }
  return <label className="department-worktree-picker">
    <span>{c.label}</span>
    <select aria-label={c.label} value={selected??""} disabled={loading||saving||(!worktrees.length&&!stale)} onChange={event=>void change(event.target.value)}>
      <option value="">{c.all}</option>
      {stale&&<option value={selected!}>{c.stale}</option>}
      {worktrees.map((item:Worktree)=><option key={item.id} value={item.id} disabled={item.locked||item.prunable}>{item.repoName} / {item.name}{item.branch?` · ${item.branch}`:""}</option>)}
    </select>
    {(loading||saving)&&<small role="status">{loading?c.loading:"…"}</small>}
    {error&&<small className="department-worktree-error" role="alert">{error}</small>}
  </label>;
}
