import React,{useCallback,useEffect,useRef,useState} from "react";
import type {DepartmentFolder,DepartmentInfo,Language} from "../../../web/types";
import {listDepartmentFolders,addDepartmentFolder,removeDepartmentFolder,openDepartmentFolder,pickFolder} from "../../../web/transport";

const copy={
  en:{folders:"Folders",foldersHint:"Agents of this department will take these folders into account. The department folder is where they work by default.",
    own:"Department folder",ownBadge:"Default",ownHint:"Working folder. It cannot be removed.",openFolder:"Open folder",openError:"Could not open the folder.",
    add:"Add folder",typePath:"Type a path",pathLabel:"Folder path",pathPlaceholder:"D:\\Projects\\client",assign:"Assign",cancel:"Cancel",pickTitle:"Choose a folder for the department",picking:"Choosing…",browse:"Browse…",pickingHint:"The system folder picker is open; it may appear behind this window.",pickerFallback:"Type the path instead.",
    remove:"Remove",removeFor:"Remove folder",removeQuestion:"Remove this folder from the department?",removeSafe:"Nothing is deleted from disk: the folder and its files stay where they are; it just stops being assigned. Agents lose access to it, and if it was the active project the scope goes back to “All”.",
    kindGit:"Git",kindPlain:"no Git",kindHolds:"holds Git repos",kindTitle:{git:"This folder is inside a Git repository.",plain:"This folder is not inside a Git repository.","contains-git":"This folder is not a repository itself but holds Git repositories in its subfolders.",unknown:""},
    locked:"Blocked while a flow or reply is running: finish or stop it first.",
    missing:"Not found",missingHint:"This folder was moved or deleted. Remove it or restore it on disk.",broadBadge:"Broad",
    empty:"No extra folders yet.",loading:"Loading folders…",loadError:"Could not load the folders.",retry:"Retry",
    replaced:(n:number)=>n===1?"1 assigned folder was inside the new one and was replaced by it.":`${n} assigned folders were inside the new one and were replaced by it.`,
    broadTitle:"This folder is very broad",
    broadBody:"It is a drive root, your user folder (or a folder that contains it) or a system folder. Later, agents in this department will be able to create, modify and delete files in their assigned folders, and here that would reach everything inside: documents, settings, other projects and installed programs.",
    broadAdvice:"Assigning a specific subfolder is safer.",broadAccept:"I understand the risks and want to assign it anyway.",broadConfirm:"Assign anyway",
    errors:{flowRunning:"A flow or reply is running in this department: finish or stop it before removing a folder.",empty:"Type or choose a folder.",invalid:"That path is not valid.",notAbsolute:"Use a full path, for example D:\\Projects\\client.",notFound:"That folder does not exist.",notAccessible:"That folder cannot be accessed (permissions).",notDirectory:"That path is a file, not a folder.",duplicate:"That folder is already assigned.",insideDepartment:"It is already inside the department folder.",appData:"It is an internal app folder (database) and cannot be assigned.",limit:"A department can have up to 20 extra folders.",notAssigned:"That folder was no longer assigned.",departmentNotFound:"The department no longer exists.",pickerBusy:"A folder picker is already open.",pickerFailed:"The folder picker could not be opened.",pickerUnavailable:"The folder picker is not available here.",unknown:"The folder could not be saved."} as Record<string,string>,
    coveredBy:(path:string)=>`It is already included in ${path}.`},
  es:{folders:"Carpetas",foldersHint:"Los agentes de este departamento tendrán en cuenta estas carpetas. La carpeta del departamento es donde trabajan por defecto.",
    own:"Carpeta del departamento",ownBadge:"Predeterminada",ownHint:"Carpeta de trabajo. No se puede quitar.",openFolder:"Abrir carpeta",openError:"No se pudo abrir la carpeta.",
    add:"Agregar carpeta",typePath:"Escribir ruta",pathLabel:"Ruta de la carpeta",pathPlaceholder:"D:\\Proyectos\\cliente",assign:"Asignar",cancel:"Cancelar",pickTitle:"Elige una carpeta para el departamento",picking:"Eligiendo…",browse:"Examinar…",pickingHint:"El selector de carpetas del sistema está abierto; puede aparecer detrás de esta ventana.",pickerFallback:"Escribe la ruta en su lugar.",
    remove:"Quitar",removeFor:"Quitar carpeta",removeQuestion:"¿Quitar esta carpeta del departamento?",removeSafe:"No se borra nada del disco: la carpeta y sus archivos se quedan donde están; solo deja de estar asignada. Los agentes pierden el acceso y, si era el proyecto activo, el alcance vuelve a «Todos».",
    kindGit:"Git",kindPlain:"sin Git",kindHolds:"contiene repos Git",kindTitle:{git:"Esta carpeta está dentro de un repositorio Git.",plain:"Esta carpeta no está dentro de un repositorio Git.","contains-git":"Esta carpeta no es un repositorio, pero tiene repositorios Git en sus subcarpetas.",unknown:""},
    locked:"Bloqueado mientras corre un flujo o una respuesta: termínalo o deténlo antes.",
    missing:"No encontrada",missingHint:"Esta carpeta se movió o se borró. Quítala o restáurala en el disco.",broadBadge:"Amplia",
    empty:"Todavía no hay carpetas extra.",loading:"Cargando carpetas…",loadError:"No se pudieron cargar las carpetas.",retry:"Reintentar",
    replaced:(n:number)=>n===1?"1 carpeta asignada estaba dentro de la nueva y quedó reemplazada por ella.":`${n} carpetas asignadas estaban dentro de la nueva y quedaron reemplazadas por ella.`,
    broadTitle:"Esta carpeta es muy amplia",
    broadBody:"Es una raíz de unidad, tu carpeta de usuario (o una que la contiene) o una carpeta del sistema. Más adelante los agentes de este departamento podrán crear, modificar y borrar archivos en sus carpetas asignadas, y aquí eso alcanzaría todo lo que hay dentro: documentos, configuraciones, otros proyectos y programas instalados.",
    broadAdvice:"Es más seguro asignar una subcarpeta concreta.",broadAccept:"Entiendo los riesgos y quiero asignarla igualmente.",broadConfirm:"Asignar de todos modos",
    errors:{flowRunning:"Hay un flujo o una respuesta en curso en este departamento: termínalo o deténlo antes de quitar una carpeta.",empty:"Escribe o elige una carpeta.",invalid:"La ruta no es válida.",notAbsolute:"Usa una ruta completa, por ejemplo D:\\Proyectos\\cliente.",notFound:"Esa carpeta no existe.",notAccessible:"No se puede acceder a esa carpeta (permisos).",notDirectory:"Esa ruta es un archivo, no una carpeta.",duplicate:"Esa carpeta ya está asignada.",insideDepartment:"Ya está dentro de la carpeta del departamento.",appData:"Es una carpeta interna de la app (base de datos) y no se puede asignar.",limit:"Un departamento puede tener hasta 20 carpetas extra.",notAssigned:"Esa carpeta ya no estaba asignada.",departmentNotFound:"El departamento ya no existe.",pickerBusy:"Ya hay un selector de carpetas abierto.",pickerFailed:"No se pudo abrir el selector de carpetas.",pickerUnavailable:"El selector de carpetas no está disponible aquí.",unknown:"No se pudo guardar la carpeta."} as Record<string,string>,
    coveredBy:(path:string)=>`Ya está incluida en ${path}.`},
};
type Copy=typeof copy.en;

/** Turns a "folder.*" code from the engine into a translated message. */
function folderMessage(error:unknown,c:Copy):string{
  const raw=String(error instanceof Error?error.message:error).replace(/^Error:\s*/,"");
  if(raw.startsWith("folder.coveredBy:"))return c.coveredBy(raw.slice("folder.coveredBy:".length));
  const code=raw.startsWith("folder.")?raw.slice(7):"unknown";
  return c.errors[code]??c.errors.unknown;
}
const isBroadRefusal=(error:unknown)=>String(error instanceof Error?error.message:error).includes("folder.broadNeedsConfirmation");

/** Folders of one department: its own working folder (fixed) plus extra folders the user assigns. Mount with key={department.id}. */
export type FolderGitKind="git"|"plain"|"contains-git"|"unknown";
/** `gitKind` (optional) marks each assigned folder as Git or not; the Sources tab of the file explorer passes it. The same component is used in Settings and in the scene,
 *  so adding and removing folders (picker, broad-folder warning, confirmation) can never differ between those places. */
export function DepartmentFolders({department,language,disabled,gitKind,idSuffix=""}:{department:DepartmentInfo;language:Language;disabled:boolean;gitKind?:(folderId:string)=>FolderGitKind;idSuffix?:string}){
  const c=copy[language];
  const uid=department.id+idSuffix;
  const [folders,setFolders]=useState<DepartmentFolder[]|null>(null);
  const [loadFailed,setLoadFailed]=useState(false);
  const [pending,setPending]=useState(false);
  const [error,setError]=useState("");
  const [notice,setNotice]=useState("");
  const [openError,setOpenError]=useState(false);
  const [typing,setTyping]=useState(false);
  const [draft,setDraft]=useState("");
  const [broad,setBroad]=useState<string|null>(null);
  const [accepted,setAccepted]=useState(false);
  const [removing,setRemoving]=useState<string|null>(null);
  const alive=useRef(true);
  useEffect(()=>()=>{alive.current=false},[]);
  const acceptBox=useRef<HTMLInputElement>(null);
  const removeCancel=useRef<HTMLButtonElement>(null);
  const addButton=useRef<HTMLButtonElement>(null);
  useEffect(()=>{if(broad!==null)acceptBox.current?.focus()},[broad]);
  useEffect(()=>{if(removing!==null)removeCancel.current?.focus()},[removing]);
  // Closing the path field returns focus to "Add folder" instead of dropping it on the page.
  const wasTyping=useRef(false);
  useEffect(()=>{if(typing)wasTyping.current=true;else if(wasTyping.current){wasTyping.current=false;addButton.current?.focus()}},[typing]);

  const load=useCallback(async()=>{
    setLoadFailed(false);
    try{const list=await listDepartmentFolders(department.id);if(alive.current)setFolders(list)}
    catch{if(alive.current)setLoadFailed(true)}
  },[department.id]);
  useEffect(()=>{void load()},[load]);

  const busy=disabled||pending;
  async function assign(path:string,confirmBroad:boolean){
    setPending(true);setError("");setNotice("");
    try{
      const added=await addDepartmentFolder(department.id,path,confirmBroad);
      if(!alive.current)return;
      setBroad(null);setAccepted(false);setTyping(false);setDraft("");
      if(added.replaced.length)setNotice(c.replaced(added.replaced.length));
      await load();
      window.dispatchEvent(new Event("sheansuke-folders-changed"));
      addButton.current?.focus();
    }catch(e){
      if(!alive.current)return;
      if(isBroadRefusal(e)){setBroad(path);setAccepted(false)}
      else{setBroad(null);setError(folderMessage(e,c))}
    }finally{if(alive.current)setPending(false)}
  }
  const [picking,setPicking]=useState(false);
  async function addFolder(){
    setError("");setNotice("");setPicking(true);
    let picked:string|null=null;
    try{picked=await pickFolder(c.pickTitle)}
    catch(e){if(alive.current){setError((String(e instanceof Error?e.message:e).includes("folder.")?folderMessage(e,c):c.errors.pickerFailed)+" "+c.pickerFallback);setTyping(true)}} // No picker: say why and offer the path field.
    finally{if(alive.current)setPicking(false)}
    if(picked&&alive.current)await assign(picked,false);
  }
  /** "Browse…" next to the path field: fills the field with the chosen folder; the user then assigns it. */
  async function browse(){
    setError("");setPicking(true);
    try{const picked=await pickFolder(c.pickTitle);if(picked&&alive.current)setDraft(picked)}
    catch(e){if(alive.current)setError(String(e instanceof Error?e.message:e).includes("folder.")?folderMessage(e,c):c.errors.pickerFailed)}
    finally{if(alive.current)setPicking(false)}
  }
  async function remove(folder:DepartmentFolder){
    setPending(true);setError("");setNotice("");
    try{await removeDepartmentFolder(department.id,folder.id)}
    catch(e){if(alive.current)setError(folderMessage(e,c))}
    finally{if(alive.current){setRemoving(null);setPending(false);await load();window.dispatchEvent(new Event("sheansuke-folders-changed"));window.dispatchEvent(new Event("sheansuke-scope-changed"));addButton.current?.focus()}}
  }
  async function openOwn(){setOpenError(false);try{await openDepartmentFolder(department.id)}catch{setOpenError(true)}}

  return <section className="space-folders" aria-labelledby={`folders-${uid}`}>
    <div className="space-folders-heading">
      <strong id={`folders-${uid}`}>{c.folders}</strong>
      <small>{c.foldersHint}</small>
    </div>
    <ul className="folder-list">
      {department.folder&&<li className="folder-row is-own">
        <div className="folder-main">
          <span className="folder-label">{c.own}<span className="folder-badge is-default">{c.ownBadge}</span></span>
          <code title={department.folder}>{department.folder}</code>
          <small>{c.ownHint}</small>
          {openError&&<small className="error" role="alert">{c.openError}</small>}
        </div>
        <button type="button" className="alt compact" onClick={()=>void openOwn()}>{c.openFolder}</button>
      </li>}
      {folders?.map(folder=><li key={folder.id} className={"folder-row"+(folder.exists?"":" is-missing")}>
        <div className="folder-main">
          <code title={folder.path}>{folder.path}</code>
          {(!folder.exists||folder.broad||(gitKind&&gitKind(folder.id)!=="unknown"))&&<span className="folder-flags">
            {gitKind&&gitKind(folder.id)!=="unknown"&&<span className={"folder-badge is-kind is-"+gitKind(folder.id)} title={c.kindTitle[gitKind(folder.id) as "git"]}>{gitKind(folder.id)==="git"?c.kindGit:gitKind(folder.id)==="plain"?c.kindPlain:c.kindHolds}</span>}
            {!folder.exists&&<span className="folder-badge is-missing">⚠ {c.missing}</span>}
            {folder.broad&&<span className="folder-badge is-broad">⚠ {c.broadBadge}</span>}
          </span>}
          {!folder.exists&&<small>{c.missingHint}</small>}
          {removing===folder.id&&<div className="folder-confirm" role="alertdialog" aria-labelledby={`remove-q-${uid}-${folder.id}`} aria-describedby={`remove-d-${uid}-${folder.id}`} onKeyDown={e=>{if(e.key==="Escape"){e.preventDefault();e.stopPropagation();setRemoving(null)}}}>
            <strong id={`remove-q-${uid}-${folder.id}`}>{c.removeQuestion}</strong>
            <p id={`remove-d-${uid}-${folder.id}`}>{c.removeSafe}</p>
            <span className="inline-actions"><button type="button" className="compact" disabled={busy} onClick={()=>void remove(folder)}>{c.remove}</button><button ref={removeCancel} type="button" className="alt compact" onClick={()=>setRemoving(null)}>{c.cancel}</button></span>
          </div>}
        </div>
        {removing!==folder.id&&<button type="button" className="alt compact" disabled={busy} aria-label={`${c.removeFor} ${folder.path}`} onClick={()=>setRemoving(folder.id)}>{c.remove}</button>}
      </li>)}
    </ul>
    {folders===null&&!loadFailed&&<small className="folder-status" role="status">{c.loading}</small>}
    {loadFailed&&<small className="folder-status error" role="alert">{c.loadError} <button type="button" className="link-button" onClick={()=>void load()}>{c.retry}</button></small>}
    {folders?.length===0&&<small className="folder-status">{c.empty}</small>}
    {broad!==null&&<div className="folder-warning" role="alertdialog" aria-labelledby={`broad-t-${uid}`} aria-describedby={`broad-d-${uid}`} onKeyDown={e=>{if(e.key==="Escape"){e.preventDefault();e.stopPropagation();setBroad(null);(addButton.current??document.getElementById(`folder-path-${uid}`))?.focus()}}}>
      <strong id={`broad-t-${uid}`}>⚠ {c.broadTitle}</strong>
      <code>{broad}</code>
      <p id={`broad-d-${uid}`}>{c.broadBody} {c.broadAdvice}</p>
      <label className="folder-accept"><input ref={acceptBox} type="checkbox" checked={accepted} onChange={e=>setAccepted(e.target.checked)}/><span>{c.broadAccept}</span></label>
      <span className="inline-actions"><button type="button" className="compact danger" disabled={busy||!accepted} onClick={()=>void assign(broad,true)}>{c.broadConfirm}</button><button type="button" className="alt compact" onClick={()=>{setBroad(null);(addButton.current??document.getElementById(`folder-path-${uid}`))?.focus()}}>{c.cancel}</button></span>
    </div>}
    {typing?<form className="folder-add-form" onSubmit={e=>{e.preventDefault();void assign(draft,false)}} onKeyDown={e=>{if(e.key==="Escape"){e.preventDefault();e.stopPropagation();setTyping(false)}}}>
      <label htmlFor={`folder-path-${uid}`}>{c.pathLabel}</label>
      <input id={`folder-path-${uid}`} autoFocus value={draft} maxLength={1024} disabled={busy} placeholder={c.pathPlaceholder} spellCheck={false} onChange={e=>{setDraft(e.target.value);setError("")}} aria-invalid={!!error} aria-describedby={`folder-error-${uid}`}/>
      <button type="button" className="alt compact" disabled={busy||picking} onClick={()=>void browse()}>{picking?c.picking:c.browse}</button>
      <span className="inline-actions"><button type="submit" className="compact" disabled={busy||picking||!draft.trim()}>{c.assign}</button><button type="button" className="alt compact" onClick={()=>{setTyping(false);setError("")}}>{c.cancel}</button></span>
    </form>:<span className="inline-actions folder-actions">
      <button ref={addButton} type="button" className="compact" disabled={busy||picking||folders===null} onClick={()=>void addFolder()}>{picking?c.picking:`+ ${c.add}`}</button>
      <button type="button" className="alt compact" disabled={busy||picking||folders===null} onClick={()=>{setError("");setNotice("");setTyping(true)}}>{c.typePath}</button>
    </span>}
    {picking&&<small className="folder-status" role="status">{c.pickingHint}</small>}
    {error&&<small id={`folder-error-${uid}`} className="folder-status error" role="alert">{error}</small>}
    {notice&&<small className="folder-status" role="status">{notice}</small>}
  </section>;
}
