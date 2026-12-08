import React,{useEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import * as transport from "../../../web/transport";
import {referenceAtCaret,findReferences,insertReference,MAX_REFERENCES,type RefState,type Segment} from "./composer";

/** "#" references: suggestions while typing, existence checks for highlighting, chips in sent messages and warnings. */
const TEXT={
  es:{list:"Archivos y carpetas del departamento",empty:"No hay coincidencias en las carpetas del departamento.",loading:"Buscando…",hint:"↑↓ elegir · Enter insertar · → entrar en carpeta · Esc cerrar",open:"Entrar en la carpeta",department:"Departamento",folder:"Carpeta asignada",
    missing:"No existe en las carpetas del departamento: se enviará como texto.",outside:"Apunta fuera de las carpetas del departamento: no se adjunta.",invalid:"Ruta no válida: no se adjunta.",
    pathOnly:"Solo viaja la ruta; en modo real el agente puede abrirlo con sus herramientas de archivos.",sensitive:"Archivo sensible: no se adjunta su contenido; el agente solo puede leerlo si tú lo apruebas.",folderRef:"Carpeta: se envía su ruta y un listado superficial.",fileRef:"Archivo: se envía su contenido (máx. 20.000 caracteres).",
    tooMany:`Puedes referenciar como máximo ${MAX_REFERENCES} archivos o carpetas por mensaje.`,noDepartment:"Este agente no está en un departamento: no puede recibir referencias.",departmentNotFound:"No se encontró el departamento para resolver las referencias.",
    notesLabel:"Referencias del mensaje",chipLabel:"Referencia a"},
  en:{list:"Department files and folders",empty:"No matches in the department folders.",loading:"Searching…",hint:"↑↓ choose · Enter insert · → open folder · Esc close",open:"Open folder",department:"Department",folder:"Assigned folder",
    missing:"Not found in the department folders: it will be sent as text.",outside:"Points outside the department folders: not attached.",invalid:"Invalid path: not attached.",
    pathOnly:"Only the path travels; in live mode the agent can open it with its file tools.",sensitive:"Sensitive file: its content is not attached; the agent can only read it if you approve.",folderRef:"Folder: its path and a shallow listing are sent.",fileRef:"File: its content is sent (max 20,000 characters).",
    tooMany:`You can reference at most ${MAX_REFERENCES} files or folders per message.`,noDepartment:"This agent is not in a department, so it cannot receive references.",departmentNotFound:"The department to resolve references was not found.",
    notesLabel:"Message references",chipLabel:"Reference to"},
};
export const referenceText=(language:Language)=>TEXT[language];
/** Turns "refs.*" codes (and the composer's limit message) into the user's language; other messages are returned unchanged. */
export function referenceError(message:string,language:Language):string{
  const t=TEXT[language];
  if(message.includes("refs.tooMany")||message===TEXT.es.tooMany)return t.tooMany;
  if(message.includes("refs.noDepartment"))return t.noDepartment;
  if(message.includes("refs.departmentNotFound"))return t.departmentNotFound;
  if(message.includes("attachment.tooLarge"))return language==="es"?"El archivo es demasiado grande para adjuntarlo (máximo 1 GB).":"The file is too large to attach (1 GB maximum).";
  if(message.includes("attachment.disk")||message.includes("attachment.invalid"))return language==="es"?"No pude copiar el archivo adjunto a la carpeta del departamento.":"Could not copy the attached file into the department folder.";
  return message;
}
const key=(ref:string)=>ref.toLowerCase().replace(/\\/g,"/").replace(/\/+$/,"");

/**
 * State for "#": the suggestion list for the reference being typed at the caret (debounced search),
 * and a cache of checks for references in the draft and in the visible history.
 */
export function useReferences(departmentId:string,draft:string,caret:number,historyTexts:string[]){
  const at=referenceAtCaret(draft,Math.min(caret,draft.length));
  const query=at?.query??null;
  const [items,setItems]=useState<transport.ReferenceEntry[]>([]);
  const [loading,setLoading]=useState(false);
  const [choice,setChoice]=useState(0);
  const [dismissed,setDismissed]=useState<string|null>(null);
  const [checks,setChecks]=useState<Record<string,transport.ReferenceCheck>>({});
  useEffect(()=>{setChecks({});setItems([])},[departmentId]);
  useEffect(()=>{
    if(query===null||!departmentId||dismissed===query)return;
    let live=true;setLoading(true);
    const timer=window.setTimeout(()=>{transport.departmentReferences(departmentId,query).then(found=>{if(live){setItems(found);setChoice(0)}}).catch(()=>{if(live)setItems([])}).finally(()=>{if(live)setLoading(false)})},150);
    return()=>{live=false;window.clearTimeout(timer)};
  },[query,departmentId,dismissed]);
  useEffect(()=>{if(query===null)setDismissed(null)},[query]);
  // References in the draft are always checked again (files come and go); history ones only once.
  const draftRefs=findReferences(draft);
  const draftKey=draftRefs.map(key).join("\n");
  const historyRefs=[...new Set(historyTexts.flatMap(findReferences))];
  const historyKey=historyRefs.map(key).join("\n");
  useEffect(()=>{
    if(!departmentId)return;
    const pending=[...draftRefs,...historyRefs.filter(r=>!checks[key(r)])].filter((r,i,all)=>all.findIndex(x=>key(x)===key(r))===i).slice(0,100);
    if(!pending.length)return;
    let live=true;
    const timer=window.setTimeout(()=>{transport.checkReferences(departmentId,pending).then(found=>{if(live)setChecks(current=>{const next={...current};for(const item of found)next[key(item.ref)]=item;return next})}).catch(()=>{})},250);
    return()=>{live=false;window.clearTimeout(timer)};
  },[draftKey,historyKey,departmentId]);
  const open=query!==null&&dismissed!==query;
  const status=(ref:string):RefState=>{const found=checks[key(ref)];return !found?"pending":found.status==="file"||found.status==="dir"?"valid":"missing"};
  return {open,query,items:open?items:[],loading,choice:items.length?choice%items.length:0,setChoice,dismiss:()=>setDismissed(query),checks,status,info:(ref:string)=>checks[key(ref)],draftRefs,
    /** Inserts the chosen entry; for folders open=true enters it instead. */
    choose:(entry:transport.ReferenceEntry,openFolder:boolean)=>insertReference(draft,Math.min(caret,draft.length),entry.ref,openFolder&&entry.kind==="dir")};
}
export type References=ReturnType<typeof useReferences>;

const FolderIcon=()=><svg className="ref-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>;
const FileIcon=()=><svg className="ref-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5"/></svg>;
function originLabel(entry:{origin:string;root?:string},language:Language){const t=TEXT[language];return entry.origin==="department"?t.department:`${t.folder}${entry.root?` · ${entry.root}`:""}`}
function sizeLabel(size:number|null|undefined){if(size==null)return "";if(size<1024)return `${size} B`;if(size<1024*1024)return `${(size/1024).toFixed(1)} KB`;return `${(size/1024/1024).toFixed(1)} MB`}

/** The suggestion list shown above the composer while a "#reference" is typed. */
export function ReferenceList({refs,language,onPick}:{refs:References;language:Language;onPick:(entry:transport.ReferenceEntry,open:boolean)=>void}){
  const t=TEXT[language];const list=useRef<HTMLDivElement>(null);
  useEffect(()=>{const box=list.current;const option=box?.querySelector<HTMLElement>('[aria-selected="true"]');if(!box||!option)return;const top=option.offsetTop;const bottom=top+option.offsetHeight;if(top<box.scrollTop)box.scrollTop=top;else if(bottom>box.scrollTop+box.clientHeight)box.scrollTop=bottom-box.clientHeight},[refs.choice,refs.items]);
  if(!refs.open)return null;
  return <div ref={list} className="suggestions ref-suggestions" role="listbox" id="ref-suggestions" aria-label={t.list}>
    <small className="ref-hint">{t.hint}</small>
    {refs.items.map((entry,i)=><div key={entry.ref} className="ref-row"><button type="button" role="option" id={`ref-option-${i}`} aria-selected={i===refs.choice} title={entry.path} onMouseDown={e=>e.preventDefault()} onClick={()=>onPick(entry,false)}>
      {entry.kind==="dir"?<FolderIcon/>:<FileIcon/>}<span className="ref-name">{entry.name}{entry.kind==="dir"?"/":""}</span>{entry.ref.replace(/[\/]+$/,"")!==entry.name&&<small className="ref-path">{entry.ref}</small>}<small className="ref-origin">{originLabel(entry,language)}{entry.size!=null?` · ${sizeLabel(entry.size)}`:""}</small></button>
      {entry.kind==="dir"&&<button type="button" className="ref-open" tabIndex={-1} aria-label={`${t.open}: ${entry.name}`} title={t.open} onMouseDown={e=>e.preventDefault()} onClick={()=>onPick(entry,true)}>›</button>}</div>)}
    {!refs.items.length&&<small className="ref-empty">{refs.loading?t.loading:t.empty}</small>}
  </div>;
}

/** Below the composer: what will happen with each reference that is not a plain "content attached" (missing, path only, sensitive) and the limit. */
export function ReferenceNotes({refs,language}:{refs:References;language:Language}){
  const t=TEXT[language];
  const notes=refs.draftRefs.map(ref=>{const info=refs.info(ref);if(!info)return null;
    const text=info.status==="missing"?t.missing:info.status==="outside"?t.outside:info.status==="invalid"?t.invalid:info.sensitive?t.sensitive:info.pathOnly?t.pathOnly:null;
    return text?{ref,text,warn:info.status!=="file"&&info.status!=="dir"}:null}).filter((x):x is {ref:string;text:string;warn:boolean}=>x!==null);
  const tooMany=refs.draftRefs.length>MAX_REFERENCES;
  if(!notes.length&&!tooMany)return null;
  return <ul className="ref-notes" aria-label={t.notesLabel} aria-live="polite">{tooMany&&<li className="ref-note is-warn">{t.tooMany}</li>}{notes.map(note=><li key={note.ref} className={`ref-note${note.warn?" is-warn":""}`}><code>#{note.ref}</code> {note.text}</li>)}</ul>;
}

/** A reference inside a sent message: a small chip (icon + name) with the path as tooltip, when it exists; otherwise the text as written. */
export function ReferenceChip({piece,refs,language}:{piece:Segment;refs:References;language:Language}){
  const t=TEXT[language];const info=piece.ref?refs.info(piece.ref):undefined;
  if(!info||(info.status!=="file"&&info.status!=="dir"))return <>{piece.text}</>;
  const name=piece.ref!.replace(/\\/g,"/").replace(/\/+$/,"").split("/").pop()||piece.ref!;
  const detail=info.status==="dir"?t.folderRef:info.sensitive?t.sensitive:info.pathOnly?t.pathOnly:t.fileRef;
  return <span className={`ref-chip${info.pathOnly?" is-path-only":""}`} title={`${info.path}\n${detail}`} aria-label={`${t.chipLabel} ${info.status==="dir"?"📁":"📄"} ${piece.ref}`} tabIndex={0}>{info.status==="dir"?<FolderIcon/>:<FileIcon/>}<span className="ref-chip-name">{name}</span></span>;
}
