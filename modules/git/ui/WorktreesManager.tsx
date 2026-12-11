import React,{useEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {GitError,gitCreateWorktree,gitRemoveWorktree,toProblem} from "./api";
import {gitProblemText} from "./GitChanges";
import {worktreesOf} from "./logic";
import type {RepoCard,Worktree} from "./types";
import {useWorkContext} from "./useWorkContext";

const copy={
  es:{tab:"Worktrees",intro:"Crea, revisa y quita los worktrees de cada proyecto Git. Viven en la carpeta del departamento (worktrees/) y son copias aisladas: elige uno arriba en «Worktree activo» para que los agentes trabajen solo en él. Los cambios se ven en la pestaña Cambios.",
    refresh:"Actualizar",loading:"Leyendo Git…",retry:"Reintentar",failed:"No se pudo leer Git.",gitMissing:"Git no está instalado, o la app no lo encuentra. Instálalo desde git-scm.com y pulsa Actualizar.",
    none:"Ninguna fuente del departamento es un repositorio Git: no hay worktrees que gestionar. Añade una en la pestaña Fuentes.",
    main:"Copia principal",worktrees:"Worktrees",empty:"Sin worktrees",active:"Activo",lockedChip:"bloqueado",prunableChip:"no encontrado",add:"Crear worktree",close:"Cerrar",
    remove:"Quitar",removeFor:(n:string)=>`Quitar el worktree ${n}`,removeQuestion:(n:string)=>`¿Quitar el worktree «${n}»?`,removeSafe:"Se borra la carpeta de este worktree, pero la rama de Git se conserva. Si tiene cambios sin confirmar, Git se niega y no se pierde nada.",confirm:"Quitar worktree",cancel:"Cancelar",removing:"Quitando…",
    busy:"No se puede quitar mientras corre un flujo o una respuesta del departamento.",activeBlocked:"Es el worktree activo: cambia el activo antes de quitarlo.",
    create:"Crear worktree",createFor:(n:string)=>`Crear worktree en ${n}`,name:"Nombre de carpeta",branch:"Nombre de la nueva rama",base:"Crear desde la rama",hint:"Se crea una rama nueva desde la rama base. Ruta: departamento/worktrees/.",creating:"Creando…",
    branchLine:(b:string)=>`Rama ${b}`,detached:"HEAD desacoplado"},
  en:{tab:"Worktrees",intro:"Create, review and remove each Git project's worktrees. They live in the department folder (worktrees/) and are isolated copies: pick one above in “Active worktree” so agents work only in it. Changes show in the Changes tab.",
    refresh:"Refresh",loading:"Reading Git…",retry:"Retry",failed:"Could not read Git.",gitMissing:"Git is not installed, or the app cannot find it. Install it from git-scm.com and press Refresh.",
    none:"None of the department's sources is a Git repository: there are no worktrees to manage. Add one in the Sources tab.",
    main:"Main copy",worktrees:"Worktrees",empty:"No worktrees yet",active:"Active",lockedChip:"locked",prunableChip:"missing",add:"Create worktree",close:"Close",
    remove:"Remove",removeFor:(n:string)=>`Remove worktree ${n}`,removeQuestion:(n:string)=>`Remove worktree “${n}”?`,removeSafe:"The folder of this worktree is deleted, but the Git branch is kept. If it has uncommitted changes, Git refuses and nothing is lost.",confirm:"Remove worktree",cancel:"Cancel",removing:"Removing…",
    busy:"Cannot be removed while a department flow or reply is running.",activeBlocked:"It is the active worktree: change the active one before removing it.",
    create:"Create worktree",createFor:(n:string)=>`Create worktree in ${n}`,name:"Folder name",branch:"New branch name",base:"Create from branch",hint:"A new branch is created from the base branch. Path: department/worktrees/.",creating:"Creating…",
    branchLine:(b:string)=>`Branch ${b}`,detached:"Detached HEAD"},
} as const;
type Copy=(typeof copy)[Language];
export const worktreesTabLabel=(language:Language)=>copy[language].tab;

/** Worktree management only: create, list and remove the worktrees of each Git project. What changed in them is the Changes tab's job. */
export function WorktreesManager({departmentId,language,active,locked=false}:{departmentId:string;language:Language;active:boolean;locked?:boolean}){
  const c=copy[language];
  const {overview,scope,loaded,failed,refresh}=useWorkContext(departmentId,active);
  const repos=(overview?.repos??[]).filter(r=>!r.worktreeOf);
  return <div id="gx-worktrees-view" className="gx-panel gx-manager" role="tabpanel" aria-label={c.tab} aria-busy={!loaded}>
    <div className="gx-top"><p className="fx-hint gx-intro">{c.intro}</p><div className="gx-bar"><button type="button" className="fx-action gx-refresh" onClick={()=>void refresh()}>{c.refresh}</button></div></div>
    <div className="gx-body">
      {!loaded&&<p className="fx-note" role="status">{c.loading}</p>}
      {loaded&&failed&&<div className="gx-state" role="alert"><p>{c.failed}</p><button type="button" className="fx-action" onClick={()=>void refresh()}>{c.retry}</button></div>}
      {loaded&&!failed&&overview&&!overview.git.available&&<div className="gx-state" role="alert"><p>{c.gitMissing}</p></div>}
      {loaded&&!failed&&overview?.git.available&&repos.length===0&&<p className="gx-empty">{c.none}</p>}
      {loaded&&!failed&&overview?.git.available&&repos.map(repo=><ProjectWorktrees key={repo.id} c={c} language={language} departmentId={departmentId} repo={repo} worktrees={worktreesOf(overview,repo.id)} activeId={scope.worktreeId} locked={locked} onChanged={()=>void refresh()}/>)}
    </div>
  </div>;
}

function ProjectWorktrees({c,language,departmentId,repo,worktrees,activeId,locked,onChanged}:{c:Copy;language:Language;departmentId:string;repo:RepoCard;worktrees:Worktree[];activeId:string|null;locked:boolean;onChanged:()=>void}){
  const [name,setName]=useState("");
  const [branch,setBranch]=useState("");
  const [base,setBase]=useState("");
  const [creating,setCreating]=useState(false);
  const [error,setError]=useState("");
  const [removing,setRemoving]=useState<string|null>(null);
  const [pending,setPending]=useState(false);
  const [removeError,setRemoveError]=useState("");
  const [createOpen,setCreateOpen]=useState(false);
  const [expanded,setExpanded]=useState(true);
  const createDialog=useRef<HTMLDialogElement>(null);
  const createButton=useRef<HTMLButtonElement>(null);
  useEffect(()=>{setBase(current=>current&&repo.localBranches.includes(current)?current:repo.localBranches.includes("main")?"main":repo.head.branch&&repo.localBranches.includes(repo.head.branch)?repo.head.branch:repo.localBranches[0]??"")},[repo.id,repo.localBranches,repo.head.branch]);
  useEffect(()=>{const dialog=createDialog.current;if(createOpen&&dialog&&!dialog.open){dialog.showModal();dialog.querySelector<HTMLInputElement>("input")?.focus()}},[createOpen]);
  const problem=(e:unknown)=>gitProblemText(language,e instanceof GitError?e.problem:toProblem(e));
  async function create(event:React.FormEvent<HTMLFormElement>){
    event.preventDefault();setCreating(true);setError("");
    try{await gitCreateWorktree(departmentId,repo.id,name.trim(),branch.trim(),base);setName("");setBranch("");setCreateOpen(false);createDialog.current?.close();createButton.current?.focus({preventScroll:true});onChanged()}
    catch(e){setError(problem(e))}
    finally{setCreating(false)}
  }
  async function remove(item:Worktree){
    setPending(true);setRemoveError("");
    try{await gitRemoveWorktree(departmentId,item.id);setRemoving(null);onChanged()}
    catch(e){setRemoveError(problem(e))}
    finally{setPending(false)}
  }
  const headText=repo.head.detached?c.detached:repo.head.branch?c.branchLine(repo.head.branch):"";
  return <section className="gx-project" aria-label={repo.name}>
    <header className="gx-project-heading"><button type="button" className="gx-project-toggle" aria-expanded={expanded} onClick={()=>setExpanded(value=>!value)}><svg className="gx-project-chevron" aria-hidden="true" viewBox="0 0 16 16"><path d="m6 4 4 4-4 4"/></svg><span className="gx-project-icon" aria-hidden="true"><svg viewBox="0 0 20 20"><path d="M3 5.5h5l1.5 2H17v7.8H3z"/><path d="M3 7.5h14"/></svg></span><span className="gx-project-heading-copy"><strong className="gx-title" title={repo.root}>{repo.name}</strong><span className="gx-path" title={repo.root}>{c.main} · {headText}</span></span></button>{repo.state==="ok"&&<button ref={createButton} type="button" className="fx-icon-button gx-add-worktree" aria-label={`${c.add}: ${repo.name}`} title={c.add} onClick={()=>{setError("");setCreateOpen(true)}}>+</button>}</header>
    <div className="gx-project-content" hidden={!expanded}>
    {repo.state!=="ok"&&<p className="gx-banner is-warn" role="note">{repo.problem?gitProblemText(language,repo.problem):""}</p>}
    {worktrees.length===0?<p className="fx-note gx-empty-worktrees">{c.empty}</p>:<><h4 className="gx-worktree-legend">{c.worktrees}</h4><ul className="gx-worktree-list gx-managed">{worktrees.map(item=><li key={item.id}>
      <div className="gx-worktree-main"><strong title={item.name}>{item.name}</strong><span className="gx-muted" title={item.branch??(item.detached?c.detached:"")}>{item.branch??(item.detached?c.detached:"")}</span>{activeId===item.id&&<span className="gx-chip is-rec">{c.active}</span>}{item.locked&&<span className="gx-chip is-warn">{c.lockedChip}</span>}{item.prunable&&<span className="gx-chip is-warn">{c.prunableChip}</span>}</div>
      {removing===item.id?<div className="folder-confirm" role="alertdialog" aria-label={c.removeQuestion(item.name)} onKeyDown={e=>{if(e.key==="Escape"){e.preventDefault();e.stopPropagation();setRemoving(null)}}}>
        <strong>{c.removeQuestion(item.name)}</strong><p>{c.removeSafe}</p>
        {removeError&&<p className="fx-error" role="alert">{removeError}</p>}
        <span className="inline-actions"><button type="button" className="fx-action fx-danger" disabled={pending} onClick={()=>void remove(item)}>{pending?c.removing:c.confirm}</button><button type="button" className="fx-action" autoFocus onClick={()=>{setRemoving(null);setRemoveError("")}}>{c.cancel}</button></span>
      </div>:<button type="button" className="fx-icon-button gx-remove-worktree" disabled={locked||activeId===item.id} title={locked?c.busy:activeId===item.id?c.activeBlocked:c.remove} aria-label={c.removeFor(item.name)} onClick={()=>{setRemoving(item.id);setRemoveError("")}}>×</button>}
    </li>)}</ul></>}
    </div>
    {repo.state==="ok"&&<dialog ref={createDialog} className="gx-create-dialog" aria-labelledby={`gx-create-title-${repo.id}`} onCancel={e=>{if(creating)e.preventDefault();else setCreateOpen(false)}} onClose={()=>{setCreateOpen(false);createButton.current?.focus({preventScroll:true})}} onClick={e=>{if(e.target===e.currentTarget&&!creating){setCreateOpen(false);e.currentTarget.close()}}}>
      <header><div><h3 id={`gx-create-title-${repo.id}`}>{c.create}</h3><p>{repo.name}</p></div><button type="button" className="fx-icon-button" aria-label={c.close} disabled={creating} onClick={()=>{setCreateOpen(false);createDialog.current?.close()}}>×</button></header>
      <form className="gx-worktree-form" onSubmit={e=>void create(e)} aria-label={c.createFor(repo.name)}>
      <label>{c.name}<input required maxLength={64} pattern="[A-Za-z0-9_\-]+" value={name} disabled={creating} onChange={e=>setName(e.target.value)}/></label>
      <label>{c.branch}<input required maxLength={240} value={branch} placeholder="feature/my-change" disabled={creating} onChange={e=>setBranch(e.target.value)}/></label>
      <label>{c.base}<select required value={base} disabled={creating||repo.localBranches.length===0} onChange={e=>setBase(e.target.value)}>{repo.localBranches.map(b=><option key={b} value={b}>{b}</option>)}</select></label>
      <p className="fx-note">{c.hint}</p>
      {error&&<p className="fx-error" role="alert">{error}</p>}
      <span className="inline-actions"><button type="submit" className="fx-action" disabled={creating||!name.trim()||!branch.trim()||!base}>{creating?c.creating:c.create}</button><button type="button" className="fx-action" disabled={creating} onClick={()=>{setCreateOpen(false);createDialog.current?.close()}}>{c.cancel}</button></span>
      </form>
    </dialog>}
  </section>;
}
