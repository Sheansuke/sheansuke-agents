import React,{useCallback,useEffect,useLayoutEffect,useMemo,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {backgroundPollAllowed} from "../../notifications/ui/notify";
import {fileActivity,restoreFile} from "../../agent-files/ui/api";
import {explorerDelete,explorerEditors,explorerList,explorerOpen,explorerPreview,type EditorInfo,type ExplorerListing,type ExplorerNode,type ExplorerPreview,type OpenTarget} from "./api";
import {changeFor,recentChanges,type Change} from "./changes";
import {PanelResizeHandle} from "../../../web/PanelResizeHandle";

const copy={
  es:{
    open:"Abrir explorador de archivos",title:"Archivos",close:"Cerrar explorador",refresh:"Actualizar",resizePanel:"Cambiar ancho del explorador de archivos",
    hint:"Usa el clic derecho o el menú «⋯» para ver las acciones.",
    moreActions:(name:string)=>`Más acciones de ${name}`,menu:"Acciones",openLocation:"Abrir ubicación en el Explorador",openFolderIn:"Abrir carpeta en el Explorador",bring:"Traer al chat",bringBlocked:"Los archivos sensibles no se traen al chat",deleteItem:"Eliminar…",deleteBlocked:"Las carpetas del departamento no se pueden eliminar",
    broughtToChat:(ref:string)=>`Referencia #${ref} agregada al chat.`,
    confirmTitle:(name:string,dir:boolean)=>dir?`¿Eliminar la carpeta «${name}»?`:`¿Eliminar «${name}»?`,
    confirmWhat:(ref:string)=>`Se moverá a la papelera de la app: ${ref}`,confirmFolder:"Incluye todo lo que hay dentro de la carpeta.",
    confirmRestore:"No se borra para siempre: podrás restaurarlo desde «Actividad de archivos» del departamento, o con «Deshacer» justo después.",
    confirmAssigned:"Está en una carpeta asignada, o sea en tu disco real, fuera de la carpeta del departamento.",confirmSensitive:"Es un archivo sensible (claves o credenciales).",
    cancel:"Cancelar",confirmDelete:"Mover a la papelera",deleting:"Moviendo…",deleted:(name:string)=>`«${name}» se movió a la papelera.`,undo:"Deshacer",restored:"Restaurado.",
    opening:(name:string)=>`Abrir «${name}» en:`,departmentFolder:"carpeta del departamento",explorer:"Explorador",
    loading:"Cargando…",empty:"Carpeta vacía.",more:(n:number)=>`Solo se muestran los primeros ${n} elementos.`,
    tree:"Árbol de archivos",assigned:"Carpeta asignada",ignored:"Carpeta pesada o generada: no se abre aquí.",locked:"Credenciales: se listan pero nunca se muestran.",
    changed:(agent:string,when:string)=>`Cambiado por ${agent} · ${when}`,changedIn:(agent:string,when:string)=>`Contiene cambios de ${agent} · ${when}`,
    previewTitle:"Vista previa",closePreview:"Cerrar vista previa",cut:"Vista previa recortada.",
    binary:"Archivo binario o de texto no UTF-8: no hay vista previa.",tooBig:"Archivo demasiado grande para la vista previa.",sensitive:"Este archivo puede tener credenciales: no se muestra su contenido.",
    ago:(ms:number)=>{const m=Math.round(ms/60000);return m<1?"hace instantes":m<60?`hace ${m} min`:`hace ${Math.round(m/60)} h`},
    errors:{"files.rootLocked":"Las carpetas del departamento (la propia y las asignadas) no se pueden eliminar.","files.outside":"Está fuera de las carpetas del departamento.","files.link":"La ruta pasa por un enlace: no se toca.","files.protected":"Es una carpeta privada de la app.","files.notFound":"No se encontró (¿ya se movió o se borró?).","files.restoreTaken":"No se restauró: ya existe algo en esa ruta.","files.io":"No se pudo completar la operación.","explorer.departmentNotFound":"No se encontró el departamento.","explorer.notFound":"No se encontró (¿se movió o se borró?).","explorer.outside":"Está fuera de las carpetas del departamento.","explorer.sensitive":"Es un archivo sensible: no se abre en editores.","explorer.notDir":"No es una carpeta.","explorer.notFile":"No es un archivo.","explorer.editorMissing":"Ese editor ya no se encuentra en este equipo.","explorer.openFailed":"No se pudo abrir."} as Record<string,string>,
    failed:"No se pudo cargar.",retry:"Reintentar",
  },
  en:{
    open:"Open file explorer",title:"Files",close:"Close file explorer",refresh:"Refresh",resizePanel:"Resize file explorer",
    hint:"Right-click an item or select “⋯” for more actions.",
    moreActions:(name:string)=>`More actions for ${name}`,menu:"Actions",openLocation:"Open location in Explorer",openFolderIn:"Open folder in Explorer",bring:"Bring to chat",bringBlocked:"Sensitive files are not brought to the chat",deleteItem:"Delete…",deleteBlocked:"Department folders cannot be deleted",
    broughtToChat:(ref:string)=>`Reference #${ref} added to the chat.`,
    confirmTitle:(name:string,dir:boolean)=>dir?`Delete the folder “${name}”?`:`Delete “${name}”?`,
    confirmWhat:(ref:string)=>`It moves to the app's trash: ${ref}`,confirmFolder:"This includes everything inside the folder.",
    confirmRestore:"It is not deleted for good: you can restore it from the department's “File activity”, or with “Undo” right after.",
    confirmAssigned:"It is in an assigned folder, that is, on your real disk, outside the department folder.",confirmSensitive:"It is a sensitive file (keys or credentials).",
    cancel:"Cancel",confirmDelete:"Move to trash",deleting:"Moving…",deleted:(name:string)=>`“${name}” was moved to the trash.`,undo:"Undo",restored:"Restored.",
    opening:(name:string)=>`Open “${name}” in:`,departmentFolder:"department folder",explorer:"Explorer",
    loading:"Loading…",empty:"Empty folder.",more:(n:number)=>`Only the first ${n} items are shown.`,
    tree:"File tree",assigned:"Assigned folder",ignored:"Heavy or generated folder: not opened here.",locked:"Credentials: listed but never shown.",
    changed:(agent:string,when:string)=>`Changed by ${agent} · ${when}`,changedIn:(agent:string,when:string)=>`Contains changes by ${agent} · ${when}`,
    previewTitle:"Preview",closePreview:"Close preview",cut:"Preview cut.",
    binary:"Binary or non-UTF-8 file: no preview.",tooBig:"File too big for the preview.",sensitive:"This file may hold credentials: its content is not shown.",
    ago:(ms:number)=>{const m=Math.round(ms/60000);return m<1?"just now":m<60?`${m} min ago`:`${Math.round(m/60)} h ago`},
    errors:{"files.rootLocked":"The department's folders (its own and the assigned ones) cannot be deleted.","files.outside":"It is outside the department's folders.","files.link":"The path goes through a link: it is left alone.","files.protected":"It is a private folder of the app.","files.notFound":"Not found (was it already moved or deleted?).","files.restoreTaken":"Not restored: something already exists at that path.","files.io":"The operation could not be completed.","explorer.departmentNotFound":"The department was not found.","explorer.notFound":"Not found (was it moved or deleted?).","explorer.outside":"It is outside the department's folders.","explorer.sensitive":"It is a sensitive file: it is not opened in editors.","explorer.notDir":"Not a folder.","explorer.notFile":"Not a file.","explorer.editorMissing":"That editor is no longer found on this computer.","explorer.openFailed":"It could not be opened."} as Record<string,string>,
    failed:"Could not load.",retry:"Retry",
  },
};
/** Label for the button that opens the sidebar. */
export const explorerLabel=(language:Language)=>copy[language].open;
const errorText=(error:unknown,language:Language)=>{const raw=String(error instanceof Error?error.message:error).replace(/^Error:\s*/,"").trim();return copy[language].errors[raw]??copy[language].errors["explorer.openFailed"]};
const POLL_MS=5000;
const MAX_REFRESH_FOLDERS=60;

const Icon=({d}:{d:string})=><svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d={d}/></svg>;
/** The button under the settings gear: a folder tree icon. */
export function ExplorerToggle({language,open,disabled,onClick,buttonRef}:{language:Language;open:boolean;disabled:boolean;onClick:()=>void;buttonRef:React.RefObject<HTMLButtonElement|null>}){
  return <button ref={buttonRef} className="sidebar-toggle explorer-toggle" type="button" aria-label={copy[language].open} title={copy[language].open} aria-expanded={open} aria-controls="file-explorer" disabled={disabled} onClick={onClick}>
    <svg aria-hidden="true" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d="M3 6.5A1.5 1.5 0 0 1 4.5 5h4l2 2h5A1.5 1.5 0 0 1 17 8.5V9"/><path d="M3 6.5V17a1.5 1.5 0 0 0 1.5 1.5H9"/><path d="M11 12h3m-3 4h3m3-4h3m-3 4h3"/><path d="M14 10.5v7"/></svg>
  </button>;
}

type Folder={status:"loading"|"ready"|"error";entries:ExplorerNode[];truncated:boolean;error?:string};
const formatSize=(n:number|null)=>n===null?"":n<1024?`${n} B`:n<1048576?`${(n/1024).toFixed(n<10240?1:0)} KB`:`${(n/1048576).toFixed(1)} MB`;

/** Sidebar with the tree of the current department's folders. Mount with key={departmentId}; it keeps its state while closed. */
export type ExplorerTabId="files"|"changes"|"worktrees"|"sources"|"commands";
export type ExplorerTab={label:string;render:(props:{active:boolean;onWide:(wide:boolean)=>void})=>React.ReactNode};
export function FileExplorer({departmentId,departmentName,language,open,onClose,returnFocus,onBringToChat,changesTab,worktreesTab,commandsTab,sourcesTab}:{departmentId:string;departmentName:string;language:Language;open:boolean;onClose:()=>void;returnFocus:React.RefObject<HTMLElement|null>;onBringToChat:(ref:string)=>void;
  /** An optional second tab (the Git changes of modules/git): this module does not know what it shows. */
  changesTab?:ExplorerTab;worktreesTab?:ExplorerTab;commandsTab?:ExplorerTab;sourcesTab?:ExplorerTab}){
  const c=copy[language];
  const [folders,setFolders]=useState<Record<string,Folder>>({});
  const [expanded,setExpanded]=useState<Set<string>>(()=>new Set());
  const [selected,setSelected]=useState<ExplorerNode|null>(null);
  const [preview,setPreview]=useState<{state:"loading"|"ready"|"error";data?:ExplorerPreview;error?:string}|null>(null);
  const [changes,setChanges]=useState<Map<string,Change>>(()=>new Map());
  const [editors,setEditors]=useState<EditorInfo[]>([]);
  const [notice,setNotice]=useState("");
  const [now,setNow]=useState(()=>Date.now());
  const [menu,setMenu]=useState<{node:ExplorerNode;x:number;y:number;from:HTMLElement|null}|null>(null);
  const [confirm,setConfirm]=useState<ExplorerNode|null>(null);
  const [deleting,setDeleting]=useState(false);
  const [confirmError,setConfirmError]=useState("");
  const [flash,setFlash]=useState<{text:string;undo?:{entryId:string}}|null>(null);
  const [tab,setTab]=useState<ExplorerTabId>("files");
  const [wide,setWide]=useState(false);
  const tabRef=useRef(tab);tabRef.current=tab;
  const alive=useRef(true);
  const busy=useRef(false);
  const expandedRef=useRef(expanded);expandedRef.current=expanded;
  const selectedRef=useRef(selected);selectedRef.current=selected;
  const tree=useRef<HTMLDivElement>(null);
  const previewSeq=useRef(0);
  useEffect(()=>{alive.current=true;return()=>{alive.current=false}},[]);

  const loadFolder=useCallback(async(ref:string)=>{
    setFolders(f=>({...f,[ref]:{status:f[ref]?.status==="ready"?"ready":"loading",entries:f[ref]?.entries??[],truncated:f[ref]?.truncated??false}}));
    try{
      const listing:ExplorerListing=await explorerList(departmentId,ref);
      if(alive.current)setFolders(f=>({...f,[ref]:{status:"ready",entries:listing.entries,truncated:listing.truncated}}));
    }catch(error){
      if(alive.current)setFolders(f=>({...f,[ref]:{status:"error",entries:[],truncated:false,error:errorText(error,language)}}));
    }
  },[departmentId,language]);
  const loadChanges=useCallback(async()=>{
    try{const entries=await fileActivity(departmentId);if(alive.current){setChanges(recentChanges(entries,Date.now()));setNow(Date.now())}}catch{/* Marks are optional. */}
  },[departmentId]);
  const refresh=useCallback(async()=>{
    if(busy.current)return;busy.current=true;
    try{await Promise.all([loadFolder(""),...[...expandedRef.current].slice(0,MAX_REFRESH_FOLDERS).map(loadFolder),loadChanges()])}finally{busy.current=false}
  },[loadFolder,loadChanges]);

  useEffect(()=>{
    if(!open)return;
    void refresh();
    void explorerEditors().then(list=>{if(alive.current)setEditors(list)}).catch(()=>{});
    const timer=window.setInterval(()=>{if(tabRef.current==="files"&&backgroundPollAllowed()&&document.visibilityState==="visible")void refresh()},POLL_MS);
    return()=>window.clearInterval(timer);
  },[open,refresh]);

  useEffect(()=>{
    if(!open)return;
    const key=(event:KeyboardEvent)=>{
      if(event.key!=="Escape"||event.defaultPrevented)return;
      if(document.querySelector("dialog[open]"))return;
      const target=event.target as HTMLElement|null;
      if(target&&(target.closest("input,textarea,select,[contenteditable=true]")))return;
      onClose();returnFocus.current?.focus({preventScroll:true});
    };
    document.addEventListener("keydown",key);
    return()=>document.removeEventListener("keydown",key);
  },[open,onClose,returnFocus]);

  function toggle(node:ExplorerNode){
    if(node.ignored||node.sensitive)return;
    setExpanded(current=>{const next=new Set(current);if(next.has(node.ref))next.delete(node.ref);else{next.add(node.ref);if(!folders[node.ref])void loadFolder(node.ref)}return next});
  }
  function select(node:ExplorerNode){
    setSelected(node);setNotice("");
    if(node.kind==="dir"){setPreview(null);toggle(node);return}
    const seq=++previewSeq.current;
    setPreview({state:"loading"});
    explorerPreview(departmentId,node.ref).then(data=>{if(alive.current&&seq===previewSeq.current)setPreview({state:"ready",data})}).catch(error=>{if(alive.current&&seq===previewSeq.current)setPreview({state:"error",error:errorText(error,language)})});
  }
  async function openIn(target:OpenTarget){
    setNotice("");
    try{await explorerOpen(departmentId,selected?.ref??"",target)}catch(error){if(alive.current)setNotice(errorText(error,language))}
  }

  function showMenu(node:ExplorerNode,x:number,y:number,from:HTMLElement|null){setMenu({node,x,y,from})}
  function closeMenu(restoreFocus=true){setMenu(current=>{if(current&&restoreFocus)current.from?.focus();return null})}
  async function revealNode(node:ExplorerNode){
    setNotice("");
    try{await explorerOpen(departmentId,node.ref,"explorer")}catch(error){if(alive.current)setNotice(errorText(error,language))}
  }
  function bring(node:ExplorerNode){
    onBringToChat(node.ref);
    setFlash({text:c.broughtToChat(node.ref)});
    if(window.innerWidth<=680){onClose()}
  }
  async function confirmDeletion(){
    if(!confirm||deleting)return;
    setDeleting(true);setConfirmError("");
    try{
      const node=confirm;
      const result=await explorerDelete(departmentId,node.ref);
      if(!alive.current)return;
      setConfirm(null);
      if(selectedRef.current&&(selectedRef.current.ref===node.ref||selectedRef.current.ref.startsWith(node.ref+"/"))){setSelected(null);setPreview(null)}
      setExpanded(current=>{const next=new Set([...current].filter(ref=>ref!==node.ref&&!ref.startsWith(node.ref+"/")));return next});
      setFlash({text:c.deleted(node.name),undo:{entryId:result.entryId}});
      void refresh();
    }catch(error){if(alive.current)setConfirmError(errorText(error,language))}
    finally{if(alive.current)setDeleting(false)}
  }
  async function undoDelete(entryId:string){
    try{await restoreFile(departmentId,entryId);if(alive.current){setFlash({text:c.restored});void refresh()}}
    catch(error){if(alive.current){setFlash(null);setNotice(errorText(error,language))}}
  }
  useEffect(()=>{if(!flash)return;const timer=window.setTimeout(()=>setFlash(null),flash.undo?12000:4000);return()=>window.clearTimeout(timer)},[flash]);
  useEffect(()=>{if(!open){setMenu(null);setConfirm(null)}},[open]);

  function moveFocus(event:React.KeyboardEvent<HTMLDivElement>){
    const rows=[...(tree.current?.querySelectorAll<HTMLButtonElement>("button[data-row]")??[])];
    const index=rows.indexOf(document.activeElement as HTMLButtonElement);
    if(index<0)return;
    const current=rows[index];const ref=current.dataset.ref??"";const isDir=current.dataset.kind==="dir";
    const isOpen=current.getAttribute("aria-expanded")==="true";
    if(event.key==="ArrowDown"){rows[Math.min(index+1,rows.length-1)].focus();event.preventDefault()}
    else if(event.key==="ArrowUp"){rows[Math.max(index-1,0)].focus();event.preventDefault()}
    else if(event.key==="Home"){rows[0].focus();event.preventDefault()}
    else if(event.key==="End"){rows[rows.length-1].focus();event.preventDefault()}
    else if(event.key==="ArrowRight"&&isDir){if(!isOpen)current.click();else rows[index+1]?.focus();event.preventDefault()}
    else if(event.key==="ArrowLeft"){
      if(isDir&&isOpen){current.click();event.preventDefault()}
      else{const parent=ref.includes("/")?ref.slice(0,ref.lastIndexOf("/")):"";rows.find(r=>r.dataset.ref===parent&&parent!=="")?.focus();event.preventDefault()}
    }
  }

  function rowsOf(ref:string,depth:number):React.ReactNode[]{
    const folder=folders[ref];
    if(!folder)return [];
    const out:React.ReactNode[]=[];
    if(folder.status==="error")out.push(<div key={"e"+ref} className="fx-note fx-error" style={{paddingLeft:12+depth*16}} role="alert">{folder.error||c.failed} <button type="button" className="fx-link" onClick={()=>void loadFolder(ref)}>{c.retry}</button></div>);
    for(const node of folder.entries){
      const isOpen=expanded.has(node.ref);
      const change=changeFor(changes,node.path,node.kind==="dir");
      const when=change?c.ago(now-change.time):"";
      const expandable=node.kind==="dir"&&!node.ignored&&!node.sensitive;
      const title=[node.root?c.assigned:"",node.ignored?c.ignored:"",node.sensitive?c.locked:"",change?(node.kind==="dir"?c.changedIn:c.changed)(change.agent,when):""].filter(Boolean).join(" — ")||node.ref;
      out.push(
        <div key={node.ref} role="treeitem" aria-level={depth+1} aria-expanded={node.kind==="dir"?isOpen:undefined} aria-selected={selected?.ref===node.ref} className="fx-item">
          <div className="fx-line">
          <button type="button" data-row="" data-ref={node.ref} data-kind={node.kind} aria-expanded={node.kind==="dir"?isOpen:undefined} tabIndex={selected?.ref===node.ref||(!selected&&ref===""&&node===folders[""]?.entries[0])?0:-1}
            className={"fx-row"+(selected?.ref===node.ref?" is-selected":"")+(node.ignored?" is-ignored":"")+(change?" is-changed":"")} style={{paddingLeft:8+depth*16}} title={title} onClick={()=>select(node)} onContextMenu={event=>{event.preventDefault();const rect=event.currentTarget.getBoundingClientRect();showMenu(node,event.clientX||rect.left+24,event.clientY||rect.bottom,event.currentTarget)}}>
            <span className="fx-chevron" aria-hidden="true">{expandable?(isOpen?"▾":"▸"):""}</span>
            <span className="fx-icon" aria-hidden="true">{node.kind==="dir"?<Icon d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>:<Icon d="M6 3h8l4 4v14H6zM14 3v4h4"/>}</span>
            <span className="fx-name">{node.name}</span>
            {node.root&&<span className="fx-badge">{c.assigned}</span>}
            {node.sensitive&&<span className="fx-badge fx-lock" aria-label={c.locked}>🔒</span>}
            {change&&<span className="fx-dot" role="img" aria-label={(node.kind==="dir"?c.changedIn:c.changed)(change.agent,when)}/>}
            {node.kind==="file"&&<span className="fx-size">{formatSize(node.size)}</span>}
          </button>
          <button type="button" className="fx-more" tabIndex={-1} aria-label={c.moreActions(node.name)} aria-haspopup="menu" title={c.menu} onClick={event=>{const rect=event.currentTarget.getBoundingClientRect();showMenu(node,rect.right,rect.bottom,event.currentTarget.parentElement?.querySelector<HTMLElement>("button[data-row]")??null)}}>⋯</button>
          </div>
          {node.kind==="dir"&&isOpen&&<div role="group">{folders[node.ref]?.status==="loading"&&!folders[node.ref]?.entries.length?<div className="fx-note" style={{paddingLeft:28+depth*16}}>{c.loading}</div>:rowsOf(node.ref,depth+1)}</div>}
        </div>
      );
    }
    if(folder.status==="ready"&&folder.entries.length===0)out.push(<div key={"m"+ref} className="fx-note" style={{paddingLeft:ref===""?12:28+(depth-1)*16}}>{c.empty}</div>);
    if(folder.truncated)out.push(<div key={"t"+ref} className="fx-note" style={{paddingLeft:ref===""?12:28+(depth-1)*16}}>{c.more(500)}</div>);
    return out;
  }
  const top=folders[""];
  const target=selected?.name??c.departmentFolder;
  const previewBody=useMemo(()=>{
    if(!preview)return null;
    if(preview.state==="loading")return <p className="fx-note">{c.loading}</p>;
    if(preview.state==="error")return <p className="fx-note fx-error" role="alert">{preview.error}</p>;
    const p=preview.data!;
    if(p.kind==="sensitive")return <p className="fx-note">🔒 {c.sensitive}</p>;
    if(p.kind==="binary")return <p className="fx-note">{c.binary}</p>;
    if(p.kind==="tooBig")return <p className="fx-note">{c.tooBig} ({formatSize(p.size)})</p>;
    return <><pre className="fx-code" tabIndex={0} aria-label={p.name}>{p.text||" "}</pre>{p.truncated&&<p className="fx-note">{c.cut}</p>}</>;
  },[preview,c]);

  const tabOrder:ExplorerTabId[]=["files",...(changesTab?["changes" as const]:[]),...(worktreesTab?["worktrees" as const]:[]),...(commandsTab?["commands" as const]:[]),...(sourcesTab?["sources" as const]:[])];
  const selectTab=(next:ExplorerTabId)=>{setTab(next);window.setTimeout(()=>document.getElementById("fx-tab-"+next)?.focus(),0)};
  const panelRef=useRef<HTMLElement|null>(null);
  return <aside ref={panelRef} id="file-explorer" className={"fx-drawer"+(open?" is-open":"")+(tab!=="files"&&wide?" is-wide":"")} aria-label={c.title} aria-hidden={!open} hidden={!open}>
    <header className="fx-header">
      <div className="fx-heading"><h2>{c.title}</h2><small title={departmentName}>{departmentName}</small></div>
      <button type="button" className="fx-icon-button" aria-label={c.refresh} title={c.refresh} onClick={()=>void refresh()}><Icon d="M20 11a8 8 0 1 0-2.3 5.7M20 5v6h-6"/></button>
      <button type="button" className="fx-icon-button" aria-label={c.close} title={c.close} onClick={()=>{onClose();returnFocus.current?.focus({preventScroll:true})}}><Icon d="M6 6l12 12M18 6L6 18"/></button>
    </header>
    {(changesTab||worktreesTab||sourcesTab)&&<div data-tour="files-tabs" className="fx-tabs" role="tablist" aria-label={c.title} onKeyDown={event=>{if(event.key==="ArrowRight"||event.key==="ArrowLeft"||event.key==="Home"||event.key==="End"){const index=tabOrder.indexOf(tab);const next=event.key==="Home"?tabOrder[0]:event.key==="End"?tabOrder.at(-1)!:tabOrder[(index+(event.key==="ArrowRight"?1:tabOrder.length-1))%tabOrder.length];selectTab(next);event.preventDefault()}}}>
      <button type="button" role="tab" id="fx-tab-files" aria-selected={tab==="files"} aria-controls="fx-files-panel" tabIndex={tab==="files"?0:-1} className={"fx-tab"+(tab==="files"?" is-on":"")} title={c.title} onClick={()=>setTab("files")}><Icon d="M3 6a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><span className="fx-tab-label">{c.title}</span></button>
      {changesTab&&<button type="button" role="tab" id="fx-tab-changes" aria-selected={tab==="changes"} aria-controls="gx-panel" tabIndex={tab==="changes"?0:-1} className={"fx-tab"+(tab==="changes"?" is-on":"")} title={changesTab.label} onClick={()=>setTab("changes")}><Icon d="M6 3a2 2 0 1 0 0 4 2 2 0 0 0 0-4zm0 14a2 2 0 1 0 0 4 2 2 0 0 0 0-4zm12-14a2 2 0 1 0 0 4 2 2 0 0 0 0-4zM6 7v10M18 7a6 6 0 0 1-6 6H6"/><span className="fx-tab-label">{changesTab.label}</span></button>}
      {worktreesTab&&<button type="button" role="tab" id="fx-tab-worktrees" aria-selected={tab==="worktrees"} aria-controls="worktrees-panel" tabIndex={tab==="worktrees"?0:-1} className={"fx-tab"+(tab==="worktrees"?" is-on":"")} title={worktreesTab.label} onClick={()=>setTab("worktrees")}><Icon d="M6 3v18M6 6h10a3 3 0 1 0-3-3M6 18h10a3 3 0 1 1-3 3"/><span className="fx-tab-label">{worktreesTab.label}</span></button>}
      {commandsTab&&<button type="button" role="tab" id="fx-tab-commands" aria-selected={tab==="commands"} aria-controls="commands-panel" tabIndex={tab==="commands"?0:-1} className={"fx-tab"+(tab==="commands"?" is-on":"")} aria-label={commandsTab.label} title={commandsTab.label} onClick={()=>setTab("commands")}><Icon d="M4 6l6 6-6 6M12 18h8"/><span className="fx-tab-label">{commandsTab.label}</span></button>}
      {sourcesTab&&<button type="button" role="tab" id="fx-tab-sources" aria-selected={tab==="sources"} aria-controls="sources-panel" tabIndex={tab==="sources"?0:-1} className={"fx-tab"+(tab==="sources"?" is-on":"")} title={sourcesTab.label} onClick={()=>setTab("sources")}><Icon d="M4 7a8 3 0 1 0 16 0 8 3 0 1 0-16 0zM4 7v5a8 3 0 0 0 16 0V7M4 12v5a8 3 0 0 0 16 0v-5"/><span className="fx-tab-label">{sourcesTab.label}</span></button>}
    </div>}
    <div id="fx-files-panel" className="fx-files" role={changesTab||worktreesTab||sourcesTab?"tabpanel":undefined} aria-labelledby={changesTab||worktreesTab||sourcesTab?"fx-tab-files":undefined} hidden={tab!=="files"}>
    <p className="fx-hint">{c.hint}</p>
    <div className="fx-actions" role="group" aria-label={c.opening(target)}>
      <span className="fx-actions-label" title={target}>{c.opening(target)}</span>
      <button type="button" className="fx-action" onClick={()=>void openIn("explorer")}>{c.explorer}</button>
      {editors.map(editor=><button key={editor.id} type="button" className="fx-action" onClick={()=>void openIn(editor.id)}>{editor.name}</button>)}
    </div>
    {notice&&<p className="fx-note fx-error" role="alert">{notice}</p>}
    {flash&&<p className="fx-note fx-flash" role="status">{flash.text}{flash.undo&&<button type="button" className="fx-link" onClick={()=>void undoDelete(flash.undo!.entryId)}>{c.undo}</button>}</p>}
    <div ref={tree} className="fx-tree" role="tree" aria-label={c.tree} onKeyDown={moveFocus}>
      {!top||(top.status==="loading"&&!top.entries.length)?<div className="fx-note">{c.loading}</div>:rowsOf("",0)}
    </div>
    {preview&&<section className="fx-preview" aria-label={c.previewTitle}>
      <div className="fx-preview-head"><strong title={selected?.ref}>{selected?.name}</strong><span>{formatSize(selected?.size??null)}</span>
        <button type="button" className="fx-icon-button" aria-label={c.closePreview} title={c.closePreview} onClick={()=>setPreview(null)}><Icon d="M6 6l12 12M18 6L6 18"/></button></div>
      <div className="fx-preview-body">{previewBody}</div>
    </section>}
    </div>
    {changesTab&&<div className="fx-changes" hidden={tab!=="changes"}>{changesTab.render({active:open&&tab==="changes",onWide:setWide})}</div>}
    {sourcesTab&&<div id="sources-panel" className="fx-changes" role="tabpanel" aria-labelledby="fx-tab-sources" hidden={tab!=="sources"}>{sourcesTab.render({active:open&&tab==="sources",onWide:setWide})}</div>}
    {worktreesTab&&<div id="worktrees-panel" className="fx-changes" role="tabpanel" aria-labelledby="fx-tab-worktrees" hidden={tab!=="worktrees"}>{worktreesTab.render({active:open&&tab==="worktrees",onWide:setWide})}</div>}
    {commandsTab&&<div id="commands-panel" className="fx-changes" role="tabpanel" aria-labelledby="fx-tab-commands" hidden={tab!=="commands"}>{commandsTab.render({active:open&&tab==="commands",onWide:setWide})}</div>}
    {menu&&<RowMenu c={c} node={menu.node} x={menu.x} y={menu.y} onClose={closeMenu}
      onReveal={()=>{closeMenu();void revealNode(menu.node)}} onBring={()=>{closeMenu(false);bring(menu.node)}} onDelete={()=>{closeMenu(false);setConfirmError("");setConfirm(menu.node)}}/>}
    {confirm&&<ConfirmDelete c={c} node={confirm} busy={deleting} error={confirmError} onConfirm={()=>void confirmDeletion()}
      onCancel={()=>{const node=confirm;setConfirm(null);setConfirmError("");window.setTimeout(()=>document.querySelector<HTMLElement>(`#file-explorer button[data-ref="${CSS.escape(node.ref)}"]`)?.focus(),0)}}/>}
    <PanelResizeHandle panel={panelRef} panelId="file-explorer" minWidth={380} maxWidth={940} label={c.resizePanel} expanded={tab!=="files"&&wide} expandedWidth={940} collapsedWidth={520}/>
  </aside>;
}

type Copy=typeof copy.es;
/** Context menu of one tree entry (right click, the menu key or the "⋯" button). */
function RowMenu({c,node,x,y,onClose,onReveal,onBring,onDelete}:{c:Copy;node:ExplorerNode;x:number;y:number;onClose:(restoreFocus?:boolean)=>void;onReveal:()=>void;onBring:()=>void;onDelete:()=>void}){
  const box=useRef<HTMLDivElement>(null);
  const [pos,setPos]=useState({left:x,top:y});
  useLayoutEffect(()=>{
    const el=box.current;if(!el)return;
    const r=el.getBoundingClientRect();
    setPos({left:Math.max(4,Math.min(x,window.innerWidth-r.width-4)),top:Math.max(4,Math.min(y,window.innerHeight-r.height-4))});
    el.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus();
  },[x,y]);
  useEffect(()=>{
    const down=(event:PointerEvent)=>{if(!box.current?.contains(event.target as Node))onClose(false)};
    const away=()=>onClose(false);
    document.addEventListener("pointerdown",down,true);window.addEventListener("resize",away);window.addEventListener("blur",away);
    return()=>{document.removeEventListener("pointerdown",down,true);window.removeEventListener("resize",away);window.removeEventListener("blur",away)};
  },[onClose]);
  function key(event:React.KeyboardEvent<HTMLDivElement>){
    const items=[...(box.current?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")??[])];
    const at=items.indexOf(document.activeElement as HTMLButtonElement);
    if(event.key==="Escape"||event.key==="Tab"){event.preventDefault();onClose(true)}
    else if(event.key==="ArrowDown"){event.preventDefault();items[(at+1)%items.length]?.focus()}
    else if(event.key==="ArrowUp"){event.preventDefault();items[(at-1+items.length)%items.length]?.focus()}
    else if(event.key==="Home"){event.preventDefault();items[0]?.focus()}
    else if(event.key==="End"){event.preventDefault();items[items.length-1]?.focus()}
  }
  return <div ref={box} className="fx-menu" role="menu" aria-label={node.name} style={pos} onKeyDown={key} onContextMenu={event=>event.preventDefault()}>
    <button type="button" role="menuitem" onClick={onReveal}>{node.kind==="dir"?c.openFolderIn:c.openLocation}</button>
    <button type="button" role="menuitem" disabled={node.sensitive} title={node.sensitive?c.bringBlocked:undefined} onClick={onBring}>{c.bring}</button>
    <hr/>
    <button type="button" role="menuitem" className="is-danger" disabled={node.root} title={node.root?c.deleteBlocked:undefined} onClick={onDelete}>{c.deleteItem}</button>
  </div>;
}

/** Confirmation before moving something to the app's trash: says what goes, that it is restorable and any extra risk. */
function ConfirmDelete({c,node,busy,error,onConfirm,onCancel}:{c:Copy;node:ExplorerNode;busy:boolean;error:string;onConfirm:()=>void;onCancel:()=>void}){
  const dialog=useRef<HTMLDialogElement>(null);
  useEffect(()=>{const el=dialog.current;if(el&&!el.open)el.showModal()},[]);
  const dir=node.kind==="dir";
  return <dialog ref={dialog} className="fx-confirm" aria-labelledby="fx-confirm-title" onCancel={event=>{event.preventDefault();if(!busy)onCancel()}}>
    <h3 id="fx-confirm-title">{c.confirmTitle(node.name,dir)}</h3>
    <p>{c.confirmWhat(node.path)}</p>
    {dir&&<p>{c.confirmFolder}</p>}
    {node.origin.startsWith("folder:")&&<p className="fx-warn">{c.confirmAssigned}</p>}
    {node.sensitive&&<p className="fx-warn">{c.confirmSensitive}</p>}
    <p>{c.confirmRestore}</p>
    {error&&<p className="fx-error" role="alert">{error}</p>}
    <div className="fx-confirm-actions">
      <button type="button" className="fx-action" autoFocus disabled={busy} onClick={onCancel}>{c.cancel}</button>
      <button type="button" className="fx-action fx-danger" disabled={busy} onClick={onConfirm}>{busy?c.deleting:c.confirmDelete}</button>
    </div>
  </dialog>;
}
