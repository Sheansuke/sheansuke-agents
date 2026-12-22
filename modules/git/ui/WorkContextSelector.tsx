import styles from "./WorkContextSelector.module.css";
import React,{useState} from "react";
import type {Language} from "../../../web/types";
import {projectsOf,scopeKind,worktreesOf} from "./logic";
import {useWorkContext} from "./useWorkContext";

const copy={
  es:{project:"Proyecto activo",worktree:"Worktree activo",all:"Todos · contexto del departamento",main:(branch:string)=>`${branch} · copia principal`,mainNoBranch:"copia principal",git:"Git",noGit:"sin Git",stale:"El proyecto o worktree seleccionado ya no está disponible",
    busy:"Termina el flujo o la respuesta actual antes de cambiar el alcance",failed:"No se pudo cambiar el alcance de los agentes.",
    scopeAll:"Los agentes ven todas las fuentes asignadas.",
    locked:"Bloqueado mientras corre un flujo o una respuesta."},
  en:{project:"Active project",worktree:"Active worktree",all:"All · department context",main:(branch:string)=>`${branch} · main copy`,mainNoBranch:"main copy",git:"Git",noGit:"no Git",stale:"The selected project or worktree is no longer available",
    busy:"Finish the current flow or reply before changing the scope",failed:"Could not change what the agents can reach.",
    scopeAll:"Agents see every assigned source.",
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
  // The selected project/worktree is already explicit in its picker. Keep only
  // guidance that adds information: all assigned sources, stale scope, and the
  // real-checkout warning for Git projects.
  const summary=stale?c.stale:kind==="all"?c.scopeAll:null;
  const mainLabel=project?.git?(project.branch&&!project.detached?c.main(project.branch):c.mainNoBranch):"";
  const checkout=worktree?[worktree.name,worktree.branch].filter(Boolean).join(" · "):scope.worktreeId?c.stale:mainLabel;
  return <div className={`department-scope${kind==="all"?" is-all":""}`}>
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
      <span className={styles.checkout} title={locked?checkout+" · "+c.locked:checkout}>
        <span aria-hidden="true">{worktree?.branch?<>{worktree.name} <span className={styles.branch}><svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2"><circle cx="6" cy="5" r="3"/><circle cx="18" cy="5" r="3"/><circle cx="6" cy="19" r="3"/><path d="M6 8v8m12-8q0 6-12 6"/></svg> {worktree.branch}</span></>:checkout}</span>
        <select aria-label={c.worktree} value={scope.worktreeId??""} disabled={disabled} title={locked?c.locked:undefined} onChange={event=>void change(scope.projectId,event.target.value||null)}>
          <option value="">{mainLabel}</option>
          {!!scope.worktreeId&&!worktree&&<option value={scope.worktreeId}>{c.stale}</option>}
          {worktrees.map(w=><option key={w.id} value={w.id} disabled={w.locked||w.prunable}>{w.name}{w.branch?` · ${w.branch}`:""}</option>)}
        </select>
      </span>
    </label>}
    {saving&&<small role="status">…</small>}
    {summary&&<small className={"department-scope-chip is-"+(stale?"stale":kind)} role="status" title={locked?c.locked:undefined}>{summary}</small>}
    {error&&<small className="department-worktree-error" role="alert">{error}</small>}
  </div>;
}
