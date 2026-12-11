import React,{useState} from "react";
import type {Language} from "../../../web/types";
import {projectsOf,scopeKind,worktreesOf} from "./logic";
import {useWorkContext} from "./useWorkContext";

const copy={
  es:{project:"Proyecto activo",worktree:"Worktree activo",all:"Todos · contexto del departamento",main:(branch:string)=>`${branch} · copia principal`,mainNoBranch:"copia principal",git:"Git",noGit:"sin Git",stale:"El proyecto o worktree seleccionado ya no está disponible",
    busy:"Termina el flujo o la respuesta actual antes de cambiar el alcance",failed:"No se pudo cambiar el alcance de los agentes.",
    scopeAll:"Los agentes ven todas las fuentes asignadas.",
    scopeMain:(name:string,branch:string)=>`⚠ Los agentes trabajan solo en ${name}${branch?` (rama ${branch})`:""}, en el checkout real: lo que escriban cambia tu carpeta, no una copia aislada.`,
    scopePlain:(name:string)=>`Los agentes trabajan solo en ${name}.`,
    scopeWorktree:(name:string)=>`Los agentes trabajan solo en el worktree ${name} (copia aislada).`,
    locked:"Bloqueado mientras corre un flujo o una respuesta."},
  en:{project:"Active project",worktree:"Active worktree",all:"All · department context",main:(branch:string)=>`${branch} · main copy`,mainNoBranch:"main copy",git:"Git",noGit:"no Git",stale:"The selected project or worktree is no longer available",
    busy:"Finish the current flow or reply before changing the scope",failed:"Could not change what the agents can reach.",
    scopeAll:"Agents see every assigned source.",
    scopeMain:(name:string,branch:string)=>`⚠ Agents work only in ${name}${branch?` (branch ${branch})`:""}, in the real checkout: what they write changes your folder, not an isolated copy.`,
    scopePlain:(name:string)=>`Agents work only in ${name}.`,
    scopeWorktree:(name:string)=>`Agents work only in worktree ${name} (isolated copy).`,
    locked:"Locked while a flow or reply is running."},
} as const;

/** Header selector: which project (and, for a Git repository, which worktree of it) the department's agents work in.
 *  "All · department context" is the default and means every assigned source. The engine enforces the choice in the file gate. */
export function WorkContextSelector({departmentId,language,locked=false}:{departmentId:string;language:Language;locked?:boolean}){
  const c=copy[language];
  const {overview,scope,loaded,choose}=useWorkContext(departmentId);
  const [saving,setSaving]=useState(false);
  const [error,setError]=useState("");
  if(!loaded||!overview)return null;
  const projects=projectsOf(overview);
  const project=projects.find(p=>p.id===scope.projectId);
  const worktrees=worktreesOf(overview,scope.projectId);
  const worktree=worktrees.find(w=>w.id===scope.worktreeId);
  const stale=(!!scope.projectId&&!project)||(!!scope.worktreeId&&!worktree);
  // Nothing to choose from: no assigned source and nothing selected.
  if(!projects.length&&!scope.projectId)return null;
  const disabled=saving||locked;
  async function change(projectId:string|null,worktreeId:string|null){
    setSaving(true);setError("");
    const problem=await choose(projectId,worktreeId);
    if(problem)setError(problem.code==="worktreeContextBusy"?c.busy:c.failed);
    setSaving(false);
  }
  const kind=scopeKind(scope);
  const summary=stale?c.stale:kind==="all"?c.scopeAll:kind==="worktree"?c.scopeWorktree(worktree?.name??""):project?.git?c.scopeMain(project.name,project.branch??""):c.scopePlain(project?.name??"");
  const mainLabel=project?.git?(project.branch&&!project.detached?c.main(project.branch):c.mainNoBranch):"";
  return <div className="department-scope">
    <label className="department-worktree-picker">
      <span>{c.project}</span>
      <select aria-label={c.project} value={scope.projectId??""} disabled={disabled} title={locked?c.locked:undefined} onChange={event=>void change(event.target.value||null,null)}>
        <option value="">{c.all}</option>
        {stale&&scope.projectId&&!project&&<option value={scope.projectId}>{c.stale}</option>}
        {projects.map(p=><option key={p.id} value={p.id}>{p.name} · {p.git?c.git:c.noGit}</option>)}
      </select>
    </label>
    {project?.git&&<label className="department-worktree-picker">
      <span>{c.worktree}</span>
      <select aria-label={c.worktree} value={scope.worktreeId??""} disabled={disabled} title={locked?c.locked:undefined} onChange={event=>void change(scope.projectId,event.target.value||null)}>
        <option value="">{mainLabel}</option>
        {!!scope.worktreeId&&!worktree&&<option value={scope.worktreeId}>{c.stale}</option>}
        {worktrees.map(w=><option key={w.id} value={w.id} disabled={w.locked||w.prunable}>{w.name}{w.branch?` · ${w.branch}`:""}</option>)}
      </select>
    </label>}
    {saving&&<small role="status">…</small>}
    <small className={"department-scope-chip is-"+(stale?"stale":kind)} role="status" title={locked?c.locked:undefined}>{summary}</small>
    {error&&<small className="department-worktree-error" role="alert">{error}</small>}
  </div>;
}
