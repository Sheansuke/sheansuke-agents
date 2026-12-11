import React,{useCallback,useEffect,useMemo,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {fileActivity} from "../../agent-files/ui/api";
import {backgroundPollAllowed} from "../../notifications/ui/notify";
import {GitError,gitDiff,gitOverview,gitStatus,toProblem,workScope} from "./api";
import {SECTIONS,agentsOf,changesTarget,joinPath,omittedCount,parseDiff,pickRepo,recordedByPath,recordedFor,splitPath,totalChanges,visible,type DiffLine,type Recorded,type Section} from "./logic";
import type {Change,ChangeStatus,Detail,Diff,Overview,Problem,RepoCard,Side,WorkScope} from "./types";

const copy={
  es:{
    tab:"Cambios",
    intro:"Cambios de Git de lo que elegiste arriba: por defecto todo el departamento (todas sus fuentes).",
    scopeAll:"Alcance: todo el departamento.",scopeProject:(name:string)=>`Alcance: solo el proyecto ${name} (cambia «Proyecto activo» arriba para ver todo el departamento).`,scopeWorktree:(repo:string,name:string)=>`Alcance: solo el worktree ${name} de ${repo}.`,
    notApplicable:(name:string)=>`No aplica: «${name}» no es un repositorio Git, así que no hay cambios de Git que mostrar. Los archivos que tocan los agentes en carpetas sin Git aparecen en el registro de actividad de archivos.`,scopeMissing:"El proyecto o worktree activo ya no está disponible. Elige otro arriba (o «Todos»).",
    refresh:"Actualizar",loading:"Leyendo Git…",retry:"Reintentar",generated:(ago:string)=>`Leído ${ago}`,
    ago:(ms:number)=>{const s=Math.round(ms/1000);return s<5?"ahora":s<60?`hace ${s} s`:s<3600?`hace ${Math.round(s/60)} min`:`hace ${Math.round(s/3600)} h`},
    gitMissing:"Git no está instalado, o la app no lo encuentra. Instálalo desde git-scm.com y pulsa Actualizar. El resto de la app funciona igual.",
    gitOld:(v:string)=>`Tu Git es demasiado antiguo${v?` (${v})`:""}: hace falta la versión 2.20 o posterior.`,
    noRepos:"Ninguna carpeta de este departamento pertenece a un repositorio Git. No pasa nada: el resto de la app funciona igual, y esta pestaña mostrará los cambios si asignas una carpeta con Git.",
    withoutGit:(n:number)=>`Sin Git (${n} ${n===1?"carpeta":"carpetas"})`,withoutGitHint:"Estas carpetas no están dentro de un repositorio Git: no aplica (no hay cambios de Git). No es un error.",deptFolder:"Carpeta del departamento",
    omitted:(n:number)=>`${n} proyectos o worktrees más no se muestran por el límite de la lista.`,
    repos:"Repositorios",back:"Volver",backRepos:"Volver a los repositorios",worktrees:"Worktrees de este proyecto",switchWorktree:(n:string)=>`Abrir ${n}`,createWorktree:"Crear worktree",worktreeName:"Nombre de carpeta",branchName:"Nombre de la nueva rama",baseBranch:"Crear desde la rama",worktreePathHint:"Se creará una rama nueva desde la rama base elegida. Ruta: departamento/worktrees/.",creatingWorktree:"Creando worktree…",worktreesEmpty:"Todavía no hay worktrees administrados por Sheansuke para este proyecto.",cancel:"Cancelar",create:"Crear",
    openRepo:(name:string)=>`Abrir el repositorio ${name}`,
    changesCount:(n:number)=>n===0?"Sin cambios":n===1?"1 cambio":`${n} cambios`,
    head:{branch:(b:string)=>`Rama ${b}`,detached:(o:string)=>`HEAD desacoplado${o?` en ${o}`:""}`,unborn:(b:string)=>`Sin commits todavía${b?` en ${b}`:""}`},
    detachedHint:"HEAD desacoplado: no estás en ninguna rama; lo que hagas ahora no queda en una rama.",
    upstream:(u:string,a:number|undefined,b:number|undefined)=>`${u}${a!==undefined||b!==undefined?` · ${a??0} por delante, ${b??0} por detrás`:""}`,
    upstreamNote:"Según el último fetch: la app nunca consulta la red.",
    oper:{merge:"un merge",rebase:"un rebase",cherryPick:"un cherry-pick",revert:"un revert",bisect:"un bisect"} as Record<string,string>,
    operChip:{merge:"merge en curso",rebase:"rebase en curso",cherryPick:"cherry-pick en curso",revert:"revert en curso",bisect:"bisect en curso"} as Record<string,string>,
    opBanner:(o:string)=>`Hay ${o} en curso en este repositorio. Esta vista solo lee: no lo continúa ni lo cancela.`,
    worktree:(n:string)=>`Es un worktree enlazado de «${n}»: comparte historial y configuración con ese repositorio.`,
    limited:(where:string,root:string)=>`Solo se muestran los cambios dentro de ${where}. El repositorio empieza en ${root} y puede tener más cambios fuera de lo asignado.`,
    attrTitle:"Qué es esto",
    attrBody:"Git muestra todo lo que difiere del último commit, incluido tu trabajo previo. Las etiquetas «Sheansuke registró» salen solo del registro de archivos de la app (lo que los agentes hicieron con sus herramientas de archivos); no significan que todo el diff sea de ese agente, y sin etiqueta no significa que lo hicieras tú: los comandos de shell y las herramientas MCP no se registran.",
    onlyRecorded:"Solo archivos con actividad registrada por Sheansuke",onlyRecordedEmpty:"Ningún archivo de esta lista tiene actividad registrada por Sheansuke.",
    section:{conflicts:"Conflictos",staged:"Staged (índice vs. último commit)",unstaged:"Sin stage (carpeta de trabajo vs. índice)",untracked:"Sin seguimiento (archivos nuevos que Git no sigue)"} as Record<Section,string>,
    sectionHint:{conflicts:"Hay que resolverlos en tu herramienta de Git: aquí no se muestra su diff.",staged:"Lo que entraría en el próximo commit.",unstaged:"Cambios en archivos que Git ya sigue y todavía no están en staged.",untracked:"Git no los sigue: se muestran como «todo añadido». Las carpetas nuevas aparecen sin abrir."} as Record<Section,string>,
    empty:"Nada en esta sección.",clean:"Sin cambios: la carpeta de trabajo coincide con el último commit.",
    status:{modified:"modificado",added:"añadido",deleted:"eliminado",typeChanged:"tipo cambiado",conflict:"conflicto"} as Record<ChangeStatus,string>,
    isNew:"nuevo",folder:"carpeta nueva",submodule:"submódulo",symlink:"enlace",locked:"sin diff (sensible)",oddName:"nombre no UTF-8",
    recorded:(agent:string,more:number,when:string)=>`Sheansuke registró a ${agent}${more>0?` y ${more} más`:""} · ${when}`,
    recordedTip:"Hay actividad registrada por Sheansuke sobre este archivo. El diff incluye todos los cambios desde el último commit, no solo los de ese agente.",
    truncatedList:(n:number)=>`Lista incompleta: faltan ${n} archivos (se muestran los primeros 1000). Los contadores sí son completos.`,
    notShown:"Qué no se muestra",
    notShownList:["Archivos ignorados por .gitignore (Git no los considera cambios).","Cambios fuera de las carpetas asignadas, cuando el repositorio es más grande.","El contenido de archivos con credenciales o claves: se listan pero sin diff.","Los archivos dentro de submódulos y de carpetas nuevas sin seguimiento.","Renombrados: aparecen como eliminado + añadido."],
    diffOf:(p:string)=>`Diff de ${p}`,sides:{staged:"Staged",unstaged:"Sin stage",untracked:"Sin seguimiento",conflict:"Conflicto"} as Record<Side,string>,
    copyPath:"Copiar ruta",copied:"Ruta copiada.",lines:(a:number,r:number)=>`+${a} −${r}`,
    diffLoading:"Leyendo el diff…",diffCut:"Diff recortado (límite de tamaño): abre el archivo en tu editor para ver el resto.",
    kind:{
      binary:"Archivo binario o no UTF-8: no hay diff de texto.",tooBig:(s:string)=>`Archivo nuevo demasiado grande para mostrarlo${s?` (${s})`:""}.`,
      sensitive:"Este archivo puede tener credenciales o claves: Git dice que cambió, pero la app no lee ni muestra su contenido.",
      submodule:"Es un submódulo: la app no entra en él ni muestra su diff.",conflict:"Archivo en conflicto: resuélvelo en tu herramienta de Git. Aquí no se muestra su diff.",
      folder:"Carpeta nueva sin seguimiento: sus archivos no se listan.",symlink:"Es un enlace: la app no lo sigue ni muestra lo que hay detrás.",invalidName:"El nombre del archivo no es UTF-8: no se puede pedir su diff desde aquí.",
    },
    recordedTitle:"Registrado por Sheansuke",recordedNote:"Esto sale del registro de archivos de la app, no de Git. El diff de arriba incluye todos los cambios desde el último commit, no solo los de estos agentes.",
    did:{write:"escribió",edit:"editó",createFolder:"creó la carpeta",move:"movió",delete:"borró"} as Record<string,string>,
    problems:{
      worktreeNotFound:"Ese worktree ya no existe. Actualiza la lista.",worktreeLocked:"El worktree está bloqueado en Git: desbloquéalo desde tu terminal antes de quitarlo.",worktreeActive:"Es el worktree activo de los agentes: cambia el worktree activo antes de quitarlo.",worktreeRemoveFailed:"Git no quitó el worktree (suele tener trabajo sin confirmar: confírmalo o descártalo antes).",projectContextInvalid:"Ese proyecto ya no está entre las fuentes del departamento.",
      notInstalled:"Git no está instalado, o la app no lo encuentra.",tooOld:"Tu Git es demasiado antiguo.",
      unsafeDirectory:"Git no confía en esta carpeta (el dueño no es tu usuario: «dubious ownership»). La app no cambia esa configuración. Si la carpeta es tuya, márcala como segura desde tu terminal con «git config --global --add safe.directory» y su ruta.",
      bare:"Es un repositorio sin carpeta de trabajo (bare): no hay archivos que revisar.",
      localConfig:(keys:string)=>`El repositorio define ajustes que hacen que Git ejecute programas (${keys}). Sheansuke no ejecuta comandos definidos por un repositorio, así que no lo lee. Revisa su .git/config si no los pusiste tú.`,
      timeout:"Git tardó demasiado en responder. Puede ser un repositorio muy grande o un disco lento: reintenta.",outside:"La carpeta de trabajo que Git indica para este repositorio no coincide con la carpeta asignada, así que no se lee.",
      notChanged:"Este archivo ya no tiene ese cambio. Actualiza la lista.",repoNotFound:"Ese repositorio ya no está en el departamento. Actualiza.",departmentNotFound:"No se encontró el departamento.",notRepo:"La carpeta ya no está en un repositorio Git.",
      failed:"Git no pudo leer este repositorio.",baseBranchNotFound:"La rama base ya no existe. Actualiza la lista e inténtalo de nuevo.",invalidBaseBranch:"El nombre de la rama base no es válido.",branchExists:"Ya existe una rama con ese nombre. Elige otro nombre para la nueva rama.",worktreeContextBusy:"No se puede cambiar el worktree mientras hay una tarea del departamento en curso.",worktreeContextInvalid:"Ese worktree ya no está disponible.",
      invalidWorktreeName:"Usa para la carpeta solo letras, números, guiones o guiones bajos (máximo 64 caracteres).",invalidBranch:"Ese nombre de rama no es válido.",worktreePathExists:"Ya existe una carpeta con ese nombre en el destino.",worktreePathUnsafe:"La carpeta de destino contiene un enlace o no es una carpeta segura.",worktreeCreateFailed:"No se pudo preparar la carpeta dentro del departamento.",worktreeFailed:"Git no pudo crear el worktree. Revisa si la rama ya existe o está en uso.",
    } as Record<string,unknown>,
    detailLabel:"Detalle de Git",
  },
  en:{
    tab:"Changes",
    intro:"Git changes for what you chose above: the whole department (all its sources) by default.",
    scopeAll:"Scope: the whole department.",scopeProject:(name:string)=>`Scope: only the project ${name} (change “Active project” above to see the whole department).`,scopeWorktree:(repo:string,name:string)=>`Scope: only worktree ${name} of ${repo}.`,
    notApplicable:(name:string)=>`Not applicable: “${name}” is not a Git repository, so there are no Git changes to show. Files agents touch in folders without Git show up in the file activity log.`,scopeMissing:"The active project or worktree is no longer available. Choose another above (or “All”).",
    refresh:"Refresh",loading:"Reading Git…",retry:"Retry",generated:(ago:string)=>`Read ${ago}`,
    ago:(ms:number)=>{const s=Math.round(ms/1000);return s<5?"just now":s<60?`${s} s ago`:s<3600?`${Math.round(s/60)} min ago`:`${Math.round(s/3600)} h ago`},
    gitMissing:"Git is not installed, or the app cannot find it. Install it from git-scm.com and press Refresh. The rest of the app works the same.",
    gitOld:(v:string)=>`Your Git is too old${v?` (${v})`:""}: version 2.20 or later is needed.`,
    noRepos:"None of this department's folders is part of a Git repository. That is fine: the rest of the app works the same, and this tab will show changes if you assign a folder that uses Git.",
    withoutGit:(n:number)=>`Without Git (${n} ${n===1?"folder":"folders"})`,withoutGitHint:"These folders are not inside a Git repository: not applicable (no Git changes). That is not an error.",deptFolder:"Department folder",
    omitted:(n:number)=>`${n} more projects or worktrees are hidden by the list limit.`,
    repos:"Repositories",back:"Back",backRepos:"Back to repositories",worktrees:"Worktrees for this project",switchWorktree:(n:string)=>`Open ${n}`,createWorktree:"Create worktree",worktreeName:"Folder name",branchName:"New branch name",baseBranch:"Create from branch",worktreePathHint:"A new branch will be created from the selected base branch. Path: department/worktrees/.",creatingWorktree:"Creating worktree…",worktreesEmpty:"There are no Sheansuke-managed worktrees for this project yet.",cancel:"Cancel",create:"Create",
    openRepo:(name:string)=>`Open the repository ${name}`,
    changesCount:(n:number)=>n===0?"No changes":n===1?"1 change":`${n} changes`,
    head:{branch:(b:string)=>`Branch ${b}`,detached:(o:string)=>`Detached HEAD${o?` at ${o}`:""}`,unborn:(b:string)=>`No commits yet${b?` on ${b}`:""}`},
    detachedHint:"Detached HEAD: you are not on any branch; work you commit now does not stay on a branch.",
    upstream:(u:string,a:number|undefined,b:number|undefined)=>`${u}${a!==undefined||b!==undefined?` · ${a??0} ahead, ${b??0} behind`:""}`,
    upstreamNote:"As of the last fetch: the app never uses the network.",
    oper:{merge:"a merge",rebase:"a rebase",cherryPick:"a cherry-pick",revert:"a revert",bisect:"a bisect"} as Record<string,string>,
    operChip:{merge:"merge in progress",rebase:"rebase in progress",cherryPick:"cherry-pick in progress",revert:"revert in progress",bisect:"bisect in progress"} as Record<string,string>,
    opBanner:(o:string)=>`There is ${o} in progress in this repository. This view only reads: it does not continue or cancel it.`,
    worktree:(n:string)=>`A linked worktree of “${n}”: it shares history and configuration with that repository.`,
    limited:(where:string,root:string)=>`Only changes inside ${where} are shown. The repository starts at ${root} and may have more changes outside what was assigned.`,
    attrTitle:"What this is",
    attrBody:"Git shows everything that differs from the last commit, including your earlier work. The “Sheansuke recorded” labels come only from the app's file log (what agents did with their file tools); they do not mean the whole diff belongs to that agent, and no label does not mean you did it: shell commands and MCP tools are not recorded.",
    onlyRecorded:"Only files with activity recorded by Sheansuke",onlyRecordedEmpty:"No file in this list has activity recorded by Sheansuke.",
    section:{conflicts:"Conflicts",staged:"Staged (index vs. last commit)",unstaged:"Not staged (working folder vs. index)",untracked:"Untracked (new files Git does not follow)"} as Record<Section,string>,
    sectionHint:{conflicts:"They must be resolved in your Git tool: their diff is not shown here.",staged:"What the next commit would contain.",unstaged:"Changes to files Git already follows that are not staged yet.",untracked:"Git does not follow them: they are shown as “all added”. New folders appear unopened."} as Record<Section,string>,
    empty:"Nothing in this section.",clean:"No changes: the working folder matches the last commit.",
    status:{modified:"modified",added:"added",deleted:"deleted",typeChanged:"type changed",conflict:"conflict"} as Record<ChangeStatus,string>,
    isNew:"new",folder:"new folder",submodule:"submodule",symlink:"link",locked:"no diff (sensitive)",oddName:"non-UTF-8 name",
    recorded:(agent:string,more:number,when:string)=>`Sheansuke recorded ${agent}${more>0?` and ${more} more`:""} · ${when}`,
    recordedTip:"Sheansuke recorded activity on this file. The diff includes every change since the last commit, not only that agent's.",
    truncatedList:(n:number)=>`Incomplete list: ${n} files are missing (the first 1000 are shown). The counters are complete.`,
    notShown:"What is not shown",
    notShownList:["Files ignored by .gitignore (Git does not count them as changes).","Changes outside the assigned folders, when the repository is bigger.","The content of files with credentials or keys: listed, but without a diff.","Files inside submodules and inside new untracked folders.","Renames: they appear as deleted + added."],
    diffOf:(p:string)=>`Diff of ${p}`,sides:{staged:"Staged",unstaged:"Not staged",untracked:"Untracked",conflict:"Conflict"} as Record<Side,string>,
    copyPath:"Copy path",copied:"Path copied.",lines:(a:number,r:number)=>`+${a} −${r}`,
    diffLoading:"Reading the diff…",diffCut:"Diff cut (size limit): open the file in your editor to see the rest.",
    kind:{
      binary:"Binary or non-UTF-8 file: there is no text diff.",tooBig:(s:string)=>`New file too big to show${s?` (${s})`:""}.`,
      sensitive:"This file may hold credentials or keys: Git says it changed, but the app does not read or show its content.",
      submodule:"This is a submodule: the app does not enter it or show its diff.",conflict:"File in conflict: resolve it in your Git tool. Its diff is not shown here.",
      folder:"New untracked folder: its files are not listed.",symlink:"This is a link: the app does not follow it or show what is behind it.",invalidName:"The file name is not UTF-8: its diff cannot be requested from here.",
    },
    recordedTitle:"Recorded by Sheansuke",recordedNote:"This comes from the app's file log, not from Git. The diff above includes every change since the last commit, not only these agents'.",
    did:{write:"wrote",edit:"edited",createFolder:"created the folder",move:"moved",delete:"deleted"} as Record<string,string>,
    problems:{
      worktreeNotFound:"That worktree no longer exists. Refresh the list.",worktreeLocked:"The worktree is locked in Git: unlock it from your terminal before removing it.",worktreeActive:"It is the agents' active worktree: change the active worktree before removing it.",worktreeRemoveFailed:"Git did not remove the worktree (it usually has uncommitted work: commit or discard it first).",projectContextInvalid:"That project is no longer one of the department's sources.",
      notInstalled:"Git is not installed, or the app cannot find it.",tooOld:"Your Git is too old.",
      unsafeDirectory:"Git does not trust this folder (its owner is not your user: “dubious ownership”). The app does not change that setting. If the folder is yours, mark it safe from your terminal with “git config --global --add safe.directory” and its path.",
      bare:"A repository without a working folder (bare): there are no files to review.",
      localConfig:(keys:string)=>`The repository defines settings that make Git run programs (${keys}). Sheansuke does not run commands defined by a repository, so it does not read it. Check its .git/config if you did not set them.`,
      timeout:"Git took too long to answer. It may be a very large repository or a slow disk: retry.",outside:"The working folder Git reports for this repository does not match the assigned folder, so it is not read.",
      notChanged:"This file no longer has that change. Refresh the list.",repoNotFound:"That repository is no longer in the department. Refresh.",departmentNotFound:"The department was not found.",notRepo:"The folder is no longer inside a Git repository.",
      failed:"Git could not read this repository.",baseBranchNotFound:"The base branch no longer exists. Refresh the list and try again.",invalidBaseBranch:"The base branch name is invalid.",branchExists:"That branch already exists. Choose another name for the new branch.",worktreeContextBusy:"You cannot switch worktrees while a department task is running.",worktreeContextInvalid:"That worktree is no longer available.",
      invalidWorktreeName:"Use only letters, numbers, hyphens or underscores for the folder (64 characters max).",invalidBranch:"That branch name is not valid.",worktreePathExists:"A folder with that name already exists at the destination.",worktreePathUnsafe:"The destination contains a link or is not a safe folder.",worktreeCreateFailed:"Could not prepare the folder inside the department.",worktreeFailed:"Git could not create the worktree. Check whether the branch already exists or is in use.",
    } as Record<string,unknown>,
    detailLabel:"Git detail",
  },
};
type Copy=typeof copy.es;
/** Label of the tab in the explorer drawer. */
export const gitTabLabel=(language:Language)=>copy[language].tab;

function problemText(c:Copy,problem:Problem):string{
  const entry=c.problems[problem.code];
  if(problem.code==="localConfig")return (c.problems.localConfig as (k:string)=>string)((problem.keys??[]).join(", "));
  if(problem.code==="tooOld")return c.gitOld(problem.detail??"");
  const base=typeof entry==="string"?entry:c.problems.failed as string;
  return (problem.code==="failed"||problem.code==="worktreeFailed"||problem.code==="worktreeRemoveFailed"||problem.code==="unsafeDirectory")&&problem.detail?`${base} (${problem.detail})`:base;
}
/** Text of an engine refusal, for the other Git panels (worktree management). */
export const gitProblemText=(language:Language,problem:Problem)=>problemText(copy[language],problem);
const formatSize=(n:number|undefined)=>n===undefined?"":n<1024?`${n} B`:n<1048576?`${(n/1024).toFixed(0)} KB`:`${(n/1048576).toFixed(1)} MB`;
const savedKey=(departmentId:string)=>"git-repo-changes-"+departmentId;
const readSaved=(departmentId:string)=>{try{return localStorage.getItem(savedKey(departmentId))}catch{return null}};
const writeSaved=(departmentId:string,repo:string|null)=>{try{if(repo)localStorage.setItem(savedKey(departmentId),repo);else localStorage.removeItem(savedKey(departmentId))}catch{/* a preference only */}};

type Load<T>={status:"idle"|"loading"|"ready"|"error";data?:T;problem?:Problem};
type DiffView={side:Side;change:Change;load:Load<Diff>};
const STATUS_LETTER:Record<ChangeStatus,string>={modified:"M",added:"A",deleted:"D",typeChanged:"T",conflict:"U"};

/** Git review and department-managed worktree creation/switching in the explorer drawer.
 *  Engine: modules/git/backend.rs. It reads Git while `active`; worktree creation is an explicit user action. */
export function GitChanges({departmentId,language,active,onWide}:{departmentId:string;language:Language;active:boolean;onWide:(wide:boolean)=>void}){
  const c=copy[language];
  const [overview,setOverview]=useState<Load<Overview>>({status:"idle"});
  const [scope,setScope]=useState<WorkScope>({projectId:null,worktreeId:null});
  const [repo,setRepo]=useState<string|null>(()=>readSaved(departmentId));
  const [detail,setDetail]=useState<Load<Detail>>({status:"idle"});
  const [recorded,setRecorded]=useState<Map<string,Recorded[]>>(()=>new Map());
  const [onlyRecorded,setOnlyRecorded]=useState(false);
  const [view,setView]=useState<DiffView|null>(null);
  const [notice,setNotice]=useState("");
  const [now,setNow]=useState(()=>Date.now());
  const alive=useRef(true);
  const seq=useRef({overview:0,detail:0,diff:0});
  const repoRef=useRef(repo);repoRef.current=repo;
  const viewRef=useRef(view);viewRef.current=view;
  const activeRef=useRef(active);activeRef.current=active;
  const lastRow=useRef<string>("");
  useEffect(()=>{alive.current=true;return()=>{alive.current=false}},[]);
  useEffect(()=>{onWide(!!view);return()=>onWide(false)},[view,onWide]);

  const loadDiff=useCallback(async(repoId:string,side:Side,change:Change)=>{
    const mine=++seq.current.diff;
    setView({side,change,load:{status:"loading"}});
    try{const data=await gitDiff(departmentId,repoId,side,change.path);if(alive.current&&mine===seq.current.diff)setView({side,change,load:{status:"ready",data}})}
    catch(error){if(alive.current&&mine===seq.current.diff)setView({side,change,load:{status:"error",problem:error instanceof GitError?error.problem:toProblem(error)}})}
  },[departmentId]);

  const loadDetail=useCallback(async(repoId:string)=>{
    const mine=++seq.current.detail;
    setDetail(d=>({status:"loading",data:d.data?.id===repoId?d.data:undefined}));
    try{
      const [data,entries]=await Promise.all([gitStatus(departmentId,repoId),fileActivity(departmentId).catch(()=>[])]);
      if(!alive.current||mine!==seq.current.detail)return;
      setDetail({status:"ready",data});setRecorded(recordedByPath(entries));setNow(Date.now());
    }catch(error){if(alive.current&&mine===seq.current.detail)setDetail({status:"error",problem:error instanceof GitError?error.problem:toProblem(error)})}
  },[departmentId]);

  const loadOverview=useCallback(async()=>{
    const mine=++seq.current.overview;
    setOverview(o=>({status:"loading",data:o.data}));
    try{
      const [data,stored]=await Promise.all([gitOverview(departmentId),workScope(departmentId).catch(()=>({projectId:null,worktreeId:null}))]);
      if(!alive.current||mine!==seq.current.overview)return;
      setOverview({status:"ready",data});setNow(Date.now());
      // The scope chosen in the header decides what is shown: the whole department by default, otherwise only that project or worktree.
      const target=changesTarget(data,stored);
      setScope(stored);
      let next:string|null;
      if(target.kind==="repo")next=target.id;
      else if(target.kind==="all")next=data.worktrees.some(w=>w.id===repoRef.current)?null:pickRepo(data.repos,repoRef.current,false);
      else next=null;
      if(next!==repoRef.current){setRepo(next);writeSaved(departmentId,next);setView(null)}
      if(next)void loadDetail(next);
    }catch(error){if(alive.current&&mine===seq.current.overview)setOverview({status:"error",problem:error instanceof GitError?error.problem:toProblem(error)})}
  },[departmentId,loadDetail]);

  const refresh=useCallback(()=>{
    void loadOverview();
    const open=viewRef.current;
    if(open&&repoRef.current)void loadDiff(repoRef.current,open.side,open.change);
  },[loadOverview,loadDiff]);

  // Read Git when the tab is shown and when the window comes back to the front; never on a timer.
  useEffect(()=>{if(active)refresh()},[active]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(()=>{
    if(!active)return;
    let last=0;
    const focus=()=>{if(!backgroundPollAllowed()||document.visibilityState!=="visible"||Date.now()-last<3000)return;last=Date.now();refresh()};
    window.addEventListener("focus",focus);
    return()=>window.removeEventListener("focus",focus);
  },[active,refresh]);

  useEffect(()=>{
    const changed=()=>{if(activeRef.current)refresh()};
    window.addEventListener("sheansuke-scope-changed",changed);window.addEventListener("sheansuke-worktrees-changed",changed);
    return()=>{window.removeEventListener("sheansuke-scope-changed",changed);window.removeEventListener("sheansuke-worktrees-changed",changed)};
  },[refresh]);

  function chooseRepo(id:string|null){
    setRepo(id);writeSaved(departmentId,id);setView(null);setNotice("");setDetail({status:id?"loading":"idle"});
    if(id)void loadDetail(id);
  }
  function openDiff(side:Side,change:Change){
    if(!repo)return;
    lastRow.current=side+":"+change.path;setNotice("");
    void loadDiff(repo,side,change);
  }
  function closeDiff(){
    setView(null);
    const key=lastRow.current;
    window.setTimeout(()=>document.querySelector<HTMLElement>(`#gx-panel [data-row="${CSS.escape(key)}"]`)?.focus(),0);
  }
  async function copyPath(root:string,change:Change){
    try{await navigator.clipboard.writeText(joinPath(root,change.path));setNotice(c.copied)}catch{setNotice("")}
  }

  const data=overview.data;
  const target=data?changesTarget(data,scope):null;
  const when=data?c.ago(now-data.generatedAt):"";
  const selectedWorktree=data?.worktrees.find(w=>w.id===repo);
  const parentCard=selectedWorktree?data?.repos.find(r=>r.id===selectedWorktree.repoId):undefined;
  const card=data?.repos.find(r=>r.id===repo)??(selectedWorktree&&parentCard?{...parentCard,id:selectedWorktree.id,name:selectedWorktree.name,root:selectedWorktree.path,sources:[{key:selectedWorktree.id,label:selectedWorktree.name,scope:""}],limited:false,head:{branch:selectedWorktree.branch,detached:selectedWorktree.detached,unborn:false},worktreeOf:selectedWorktree.repoName,counts:{staged:0,unstaged:0,untracked:0,conflicts:0},truncated:false}:null);
  const refreshButton=<button type="button" className="fx-action gx-refresh" disabled={overview.status==="loading"} onClick={refresh}>{overview.status==="loading"?c.loading:c.refresh}</button>;

  let body:React.ReactNode;
  if(overview.status==="idle"||(overview.status==="loading"&&!data))body=<p className="fx-note" role="status">{c.loading}</p>;
  else if(overview.status==="error"||!data)body=<div className="gx-state" role="alert"><p>{problemText(c,overview.problem??{code:"failed"})}</p><button type="button" className="fx-action" onClick={refresh}>{c.retry}</button></div>;
  else if(!data.git.available)body=<div className="gx-state" role="alert"><p>{data.git.problem?.code==="tooOld"?c.gitOld(data.git.problem.detail??data.git.version):c.gitMissing}</p></div>;
  else if(view&&card)body=<DiffPanel c={c} language={language} card={card} view={view} recorded={recorded} now={now} onBack={closeDiff} onCopy={()=>void copyPath(card.root,view.change)} notice={notice} onStale={refresh}/>;
  else if(target?.kind==="notApplicable")body=<p className="gx-empty" role="note">{c.notApplicable(target.name)}</p>;
  else if(target?.kind==="missing")body=<div className="gx-state" role="alert"><p>{c.scopeMissing}</p></div>;
  else if(card)body=<RepoPanel c={c} card={card} detail={detail} recorded={recorded} now={now} onlyRecorded={onlyRecorded} onOnly={setOnlyRecorded} canGoBack={target?.kind==="all"&&data.repos.length>1} onBack={()=>chooseRepo(null)} onOpen={openDiff} onRetry={()=>repo&&void loadDetail(repo)}/>;
  else body=<RepoList c={c} data={data} onOpen={id=>chooseRepo(id)}/>;

  const scopeText=!data||!target?"":target.kind==="all"?c.scopeAll:target.kind==="repo"?(selectedWorktree?c.scopeWorktree(selectedWorktree.repoName,selectedWorktree.name):c.scopeProject(data.repos.find(r=>r.id===repo)?.name??"")):target.kind==="notApplicable"?c.scopeProject(target.name):"";
  return <div id="gx-panel" className="gx-panel" role="tabpanel" aria-label={c.detailLabel} aria-busy={overview.status==="loading"}>
    {!view&&<div className="gx-top"><p className="fx-hint gx-intro">{c.intro}</p>{scopeText&&<p className="gx-scope" role="status">{scopeText}</p>}<div className="gx-bar">{data&&<span className="gx-when">{c.generated(when)}</span>}{refreshButton}</div></div>}
    <div className="gx-body">{body}</div>
  </div>;
}

function headText(c:Copy,card:RepoCard):string{
  if(card.head.detached)return c.head.detached(card.head.shortOid??"");
  if(card.head.unborn)return c.head.unborn(card.head.branch??"");
  return c.head.branch(card.head.branch??"?");
}
const Chip=({children,tone,title}:{children:React.ReactNode;tone?:string;title?:string})=><span className={"gx-chip"+(tone?" is-"+tone:"")} title={title}>{children}</span>;

function Counts({c,card}:{c:Copy;card:RepoCard}){
  const n=card.counts;
  return <span className="gx-counts">
    {n.conflicts>0&&<Chip tone="danger">{c.section.conflicts} {n.conflicts}</Chip>}
    {n.staged>0&&<Chip>Staged {n.staged}</Chip>}
    {n.unstaged>0&&<Chip>{c.sides.unstaged} {n.unstaged}</Chip>}
    {n.untracked>0&&<Chip>{c.sides.untracked} {n.untracked}</Chip>}
  </span>;
}

function RepoList({c,data,onOpen}:{c:Copy;data:Overview;onOpen:(id:string)=>void}){
  return <>
    {data.repos.length===0&&<p className="gx-empty">{c.noRepos}</p>}
    {data.repos.length>0&&<><h3 className="gx-h">{c.repos}</h3>
      <ul className="gx-repos">{data.repos.map(r=><li key={r.id}>
        <button type="button" className="gx-repo" onClick={()=>onOpen(r.id)} aria-label={c.openRepo(r.name)}>
          <span className="gx-repo-name">{r.name}</span>
          {r.state==="ok"?<>
            <span className="gx-repo-line"><Chip tone={r.head.detached?"warn":undefined}>{headText(c,r)}</Chip>{r.operation&&<Chip tone="warn">{c.operChip[r.operation]}</Chip>}{r.worktreeOf&&<Chip>worktree</Chip>}</span>
            <span className="gx-repo-line">{totalChanges(r.counts)===0?<span className="gx-muted">{c.changesCount(0)}</span>:<Counts c={c} card={r}/>}{r.truncated&&<span className="gx-muted">…</span>}</span>
          </>:<span className="gx-repo-line gx-problem">{r.problem?problemText(c,r.problem):""}</span>}
          <span className="gx-repo-line gx-muted">{r.sources.map(s=>(s.label||c.deptFolder)+(s.scope?" › "+s.scope:"")).join(" · ")}</span>
        </button></li>)}</ul></>}
    {data.omitted>0&&<p className="fx-note">{c.omitted(data.omitted)}</p>}
    {data.withoutGit.length>0&&<details className="gx-plain"><summary>{c.withoutGit(data.withoutGit.length)}</summary><p className="fx-note">{c.withoutGitHint}</p><ul>{data.withoutGit.map(f=><li key={f.key}>{f.label||c.deptFolder}</li>)}</ul></details>}
  </>;
}

function whereText(c:Copy,card:RepoCard):string{
  return card.sources.filter(s=>s.scope).map(s=>`«${s.scope}»`).join(", ")||card.sources.map(s=>s.label||c.deptFolder).join(", ");
}

function RepoPanel({c,card,detail,recorded,now,onlyRecorded,onOnly,canGoBack,onBack,onOpen,onRetry}:{c:Copy;card:RepoCard;detail:Load<Detail>;recorded:Map<string,Recorded[]>;now:number;onlyRecorded:boolean;onOnly:(v:boolean)=>void;canGoBack:boolean;onBack:()=>void;onOpen:(side:Side,change:Change)=>void;onRetry:()=>void}){
  const d=detail.data?.id===card.id?detail.data:undefined;
  const shown=d??card;
  return <>
    <div className="gx-head">
      {canGoBack&&<button type="button" className="fx-link gx-back" onClick={onBack}>← {c.backRepos}</button>}
      <h3 className="gx-title" title={card.root}>{card.name}</h3>
      <div className="gx-chips">
        {shown.state==="ok"&&<Chip tone={shown.head.detached?"warn":undefined} title={shown.head.detached?c.detachedHint:undefined}>{headText(c,shown)}</Chip>}
        {shown.upstream&&<Chip title={c.upstreamNote}>{c.upstream(shown.upstream,shown.ahead,shown.behind)}</Chip>}
      </div>
      <p className="gx-path" title={card.root}>{card.root}</p>
    </div>
    {shown.operation&&<p className="gx-banner is-warn" role="note">{c.opBanner(c.oper[shown.operation])}</p>}
    {shown.head.detached&&<p className="gx-banner" role="note">{c.detachedHint}</p>}
    {shown.worktreeOf&&<p className="gx-banner" role="note">{c.worktree(shown.worktreeOf)}</p>}
    {shown.limited&&<p className="gx-banner" role="note">{c.limited(whereText(c,shown),card.root)}</p>}
    {(shown.state!=="ok"?<div className="gx-state" role="alert"><p>{shown.problem?problemText(c,shown.problem):c.problems.failed as string}</p><button type="button" className="fx-action" onClick={onRetry}>{c.retry}</button></div>
    :detail.status==="error"?<div className="gx-state" role="alert"><p>{problemText(c,detail.problem??{code:"failed"})}</p><button type="button" className="fx-action" onClick={onRetry}>{c.retry}</button></div>
    :!d?<p className="fx-note" role="status">{c.loading}</p>
    :<>
      <details className="gx-attr"><summary>{c.attrTitle}</summary><p>{c.attrBody}</p></details>
      <label className="gx-filter"><input type="checkbox" checked={onlyRecorded} onChange={e=>onOnly(e.target.checked)}/> {c.onlyRecorded}</label>
      {totalChanges(d.counts)===0&&<p className="gx-empty">{c.clean}</p>}
      {d.truncated&&omittedCount(d)>0&&<p className="gx-banner is-warn" role="note">{c.truncatedList(omittedCount(d))}</p>}
      {SECTIONS.map(section=>{
        const all=d[section];
        if(!all.length)return null;
        const list=visible(d,section,recorded,onlyRecorded);
        return <details key={section} className="gx-section" open>
          <summary><span>{c.section[section]}</span><span className="gx-count">{list.length===all.length?all.length:`${list.length}/${all.length}`}</span></summary>
          <p className="fx-note gx-hint">{c.sectionHint[section]}</p>
          {list.length===0?<p className="fx-note">{c.onlyRecordedEmpty}</p>:<ul className="gx-files">{list.map(change=><FileRow key={section+":"+change.path} c={c} section={section} change={change} root={d.root} recorded={recorded} now={now} onOpen={onOpen}/>)}</ul>}
        </details>;
      })}
      <details className="gx-attr"><summary>{c.notShown}</summary><ul>{c.notShownList.map(line=><li key={line}>{line}</li>)}</ul></details>
    </>)}
  </>;
}

function FileRow({c,section,change,root,recorded,now,onOpen}:{c:Copy;section:Section;change:Change;root:string;recorded:Map<string,Recorded[]>;now:number;onOpen:(side:Side,change:Change)=>void}){
  const {dir,name}=splitPath(change.path);
  const items=recordedFor(recorded,root,change);
  const agents=agentsOf(items);
  const side:Side=section==="conflicts"?"conflict":section==="staged"?"staged":section==="unstaged"?"unstaged":"untracked";
  const word=section==="untracked"?(change.dir?c.folder:c.isNew):c.status[change.status];
  const letter=section==="untracked"?"?":STATUS_LETTER[change.status];
  return <li>
    <button type="button" className="gx-file" data-row={side+":"+change.path} onClick={()=>onOpen(side,change)}>
      <span className={"gx-letter is-"+(section==="untracked"?"added":change.status)} aria-hidden="true">{letter}</span>
      <span className="gx-word">{word}</span>
      <span className="gx-fname" title={change.path}><span className="gx-dir">{dir}</span><strong>{name}{change.dir?"/":""}</strong></span>
      {change.submodule&&<Chip>{c.submodule}</Chip>}{change.symlink&&<Chip>{c.symlink}</Chip>}{change.sensitive&&<Chip tone="lock">🔒 {c.locked}</Chip>}{change.invalidName&&<Chip>{c.oddName}</Chip>}
      {items.length>0&&<Chip tone="rec" title={c.recordedTip}>{c.recorded(agents[0],agents.length-1,c.ago(now-items[0].time))}</Chip>}
    </button>
  </li>;
}

function DiffPanel({c,language,card,view,recorded,now,onBack,onCopy,notice,onStale}:{c:Copy;language:Language;card:RepoCard;view:DiffView;recorded:Map<string,Recorded[]>;now:number;onBack:()=>void;onCopy:()=>void;notice:string;onStale:()=>void}){
  const {change,side,load}=view;
  const items=recordedFor(recorded,card.root,change);
  const data=load.data;
  const lines=useMemo<DiffLine[]>(()=>data&&data.kind==="text"?parseDiff(data.text):[],[data]);
  useEffect(()=>{if(load.status==="error"&&load.problem?.code==="notChanged")onStale()},[load.status,load.problem?.code]); // eslint-disable-line react-hooks/exhaustive-deps
  return <section className="gx-diffview" aria-label={c.diffOf(change.path)}>
    <div className="gx-diffhead">
      <button type="button" className="fx-link gx-back" onClick={onBack}>← {c.back}</button>
      <h3 className="gx-title" title={change.path}>{change.path}</h3>
      <div className="gx-chips"><Chip>{c.sides[side]}</Chip>{data&&data.kind==="text"&&<Chip title={c.lines(data.added,data.removed)}><span className="gx-plus">+{data.added}</span> <span className="gx-minus">−{data.removed}</span></Chip>}{data?.size!==undefined&&<Chip>{formatSize(data.size)}</Chip>}
        <button type="button" className="fx-link" onClick={onCopy}>{c.copyPath}</button></div>
      <p className="gx-path" title={card.root}>{card.name} · {headText(c,card)}</p>
      {notice&&<p className="fx-note" role="status">{notice}</p>}
    </div>
    {items.length>0&&<div className="gx-banner is-rec" role="note"><strong>{c.recordedTitle}</strong>
      <ul>{items.map((r,i)=><li key={i}>{r.agentName} · {c.did[r.op]??r.op} · {c.ago(now-r.time)}</li>)}</ul><p>{c.recordedNote}</p></div>}
    <div className="gx-diffbody">
      {load.status==="loading"&&<p className="fx-note" role="status">{c.diffLoading}</p>}
      {load.status==="error"&&<p className="fx-note fx-error" role="alert">{problemText(c,load.problem??{code:"failed"})}</p>}
      {data&&data.kind!=="text"&&<p className="gx-kind" role="note">{data.kind==="tooBig"?c.kind.tooBig(formatSize(data.size)):c.kind[data.kind]}</p>}
      {data&&data.kind==="text"&&<>
        {lines.length===0?<p className="gx-kind">{language==="es"?"Sin cambios de texto que mostrar.":"No text changes to show."}</p>
        :<div className="gx-diff" role="region" aria-label={c.diffOf(change.path)} tabIndex={0}>{lines.map((l,i)=><div key={i} className={"gx-l is-"+l.kind}>
          <span className="gx-no" aria-hidden="true">{l.old??""}</span><span className="gx-no" aria-hidden="true">{l.now??""}</span>
          <span className="gx-sign">{l.kind==="add"?"+":l.kind==="del"?"−":l.kind==="ctx"?" ":""}</span><span className="gx-text">{l.text||" "}</span></div>)}</div>}
        {data.truncated&&<p className="gx-banner is-warn" role="note">{c.diffCut}</p>}
      </>}
    </div>
  </section>;
}
