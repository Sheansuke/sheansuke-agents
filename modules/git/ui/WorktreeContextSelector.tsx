import React,{useCallback,useEffect,useState} from "react";
import type {Language} from "../../../web/types";
import {activeWorktree,gitOverview,GitError,selectActiveWorktree,toProblem} from "./api";
import type {Overview,Worktree} from "./types";

const copy={
  es:{label:"Worktree activo",all:"Todos · contexto del departamento",stale:"El worktree seleccionado ya no está disponible",busy:"Termina el flujo o la respuesta actual antes de cambiar de worktree",failed:"No se pudo cambiar el worktree activo."},
  en:{label:"Active worktree",all:"All · department context",stale:"The selected worktree is no longer available",busy:"Finish the current flow or reply before switching worktrees",failed:"Could not change the active worktree."},
} as const;

/** Department-wide work context. The engine validates and persists every selection. */
export function WorktreeContextSelector({departmentId,language}:{departmentId:string;language:Language}){
  const [overview,setOverview]=useState<Overview|null>(null);
  const [selected,setSelected]=useState<string|null>(null);
  const [loaded,setLoaded]=useState(false);
  const [saving,setSaving]=useState(false);
  const [error,setError]=useState("");
  const c=copy[language];
  const refresh=useCallback(async()=>{
    try{const [data,id]=await Promise.all([gitOverview(departmentId),activeWorktree(departmentId)]);setOverview(data);setSelected(id);setError("");setLoaded(true)}
    catch{setError(c.failed)}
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
  // Hidden until the engine has said this department has an app-managed worktree (or one is still selected): no flash of
  // a loading state and no empty picker for departments that never created one.
  if(!loaded||(!worktrees.length&&!selected))return null;
  async function change(value:string){
    const next=value||null;if(next===selected)return;
    setSaving(true);setError("");
    try{await selectActiveWorktree(departmentId,next);setSelected(next)}
    catch(error){const problem=error instanceof GitError?error.problem:toProblem(error);setError(problem.code==="worktreeContextBusy"?c.busy:c.failed)}
    finally{setSaving(false)}
  }
  return <label className="department-worktree-picker">
    <span>{c.label}</span>
    <select aria-label={c.label} value={selected??""} disabled={saving||(!worktrees.length&&!stale)} onChange={event=>void change(event.target.value)}>
      <option value="">{c.all}</option>
      {stale&&<option value={selected!}>{c.stale}</option>}
      {worktrees.map((item:Worktree)=><option key={item.id} value={item.id} disabled={item.locked||item.prunable}>{item.repoName} / {item.name}{item.branch?` · ${item.branch}`:""}</option>)}
    </select>
    {saving&&<small role="status">…</small>}
    {error&&<small className="department-worktree-error" role="alert">{error}</small>}
  </label>;
}
