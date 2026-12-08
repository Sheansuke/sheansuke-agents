import React,{useEffect,useRef,useState,useSyncExternalStore} from "react";
import type {Language} from "../../../web/types";
import {cachedUndoCount,onUndoCounts,refreshUndoCounts,requestUndoCount,selectedCount,shortPath,undoApply,undoPreview,type UndoItem,type UndoPreview,type UndoResult,type UndoScope} from "./undo";

const TEXT={
  es:{
    title:{turn:"Deshacer los cambios de esta respuesta",flow:"Deshacer este flujo",steps:"Deshacer pasos del flujo"},
    intro:"Esto devuelve los archivos a como estaban antes. Revisa la lista: nada cambia hasta que confirmes.",
    checking:"Comprobando…",failed:"No se pudo preparar el deshacer.",nothing:"No queda nada por deshacer.",
    actions:{restorePrevious:"Recuperar la versión anterior de",restoreDeleted:"Recuperar (lo borró el agente):",removeCreated:"Quitar (lo creó el agente):",moveBack:"Devolver a su sitio:",removeFolder:"Quitar la carpeta vacía"},
    status:{ready:"",changed:"Cambiado después por ti",expired:"Caducó: la versión guardada ya no existe",blocked:"No se puede",gone:"Ya no existe: nada que hacer"},
    detail:{taken:"ya hay algo en ese lugar",missing:"el archivo ya no está",notEmpty:"la carpeta ya no está vacía"},
    includeChanged:"Deshacer igualmente (tu versión va a la papelera primero)",
    related:(steps:string)=>`También deshacer los pasos ${steps}: tocaron los mismos archivos.`,
    notUndoable:"No se pueden deshacer (llamadas a herramientas MCP):",
    limits:"No se deshacen los comandos de shell, las llamadas a servidores MCP ni los archivos que un agente cambió con sus propias herramientas (Antigravity dentro de su espacio de trabajo): no quedan en el registro.",
    undo:(n:number)=>n===1?"Deshacer 1 cambio":`Deshacer ${n} cambios`,cancel:"Cancelar",close:"Cerrar",working:"Deshaciendo…",
    result:(r:UndoResult)=>`Deshecho: ${r.done}. Omitido: ${r.skipped}. Falló: ${r.failed}.`,resultNote:"Lo que se quitó o se reemplazó está en la papelera de archivos del departamento.",
    button:{turn:"Deshacer cambios",flow:"Deshacer flujo",steps:"Deshacer paso"},buttonCount:(label:string,n:number)=>`${label} (${n} ${n===1?"archivo":"archivos"})`,
  },
  en:{
    title:{turn:"Undo this reply's changes",flow:"Undo this flow",steps:"Undo flow steps"},
    intro:"This puts the files back as they were. Check the list: nothing changes until you confirm.",
    checking:"Checking…",failed:"Undo could not be prepared.",nothing:"Nothing is left to undo.",
    actions:{restorePrevious:"Restore the previous version of",restoreDeleted:"Restore (the agent deleted it):",removeCreated:"Remove (the agent created it):",moveBack:"Move back to its place:",removeFolder:"Remove the empty folder"},
    status:{ready:"",changed:"You changed it afterwards",expired:"Expired: the kept version is gone",blocked:"Cannot be done",gone:"Already gone: nothing to do"},
    detail:{taken:"something is already at that place",missing:"the file is gone",notEmpty:"the folder is no longer empty"},
    includeChanged:"Undo anyway (your version goes to the trash first)",
    related:(steps:string)=>`Also undo steps ${steps}: they changed the same files.`,
    notUndoable:"Cannot be undone (MCP tool calls):",
    limits:"Shell commands, calls to MCP servers and files an agent changed with its own tools (Antigravity inside its workspace) are not undone: they are not in the log.",
    undo:(n:number)=>n===1?"Undo 1 change":`Undo ${n} changes`,cancel:"Cancel",close:"Close",working:"Undoing…",
    result:(r:UndoResult)=>`Undone: ${r.done}. Skipped: ${r.skipped}. Failed: ${r.failed}.`,resultNote:"Whatever was removed or replaced is in the department's file trash.",
    button:{turn:"Undo changes",flow:"Undo flow",steps:"Undo step"},buttonCount:(label:string,n:number)=>`${label} (${n} ${n===1?"file":"files"})`,
  },
};

/** The preview and confirmation of an undo. Nothing is changed until the user presses the undo button. */
export function UndoDialog({departmentId,scope,language,onClose}:{departmentId:string;scope:UndoScope;language:Language;onClose:()=>void}){
  const c=TEXT[language];
  const dialog=useRef<HTMLDialogElement>(null);
  const [current,setCurrent]=useState<UndoScope>(scope);
  const [preview,setPreview]=useState<UndoPreview|null>(null);
  const [error,setError]=useState(false);
  const [ticked,setTicked]=useState<ReadonlySet<string>>(new Set());
  const [busy,setBusy]=useState(false);
  const [result,setResult]=useState<UndoResult|null>(null);
  useEffect(()=>{dialog.current?.showModal()},[]);
  useEffect(()=>{
    let alive=true;setPreview(null);setError(false);
    undoPreview(departmentId,current).then(p=>{if(alive)setPreview(p)}).catch(()=>{if(alive)setError(true)});
    return()=>{alive=false};
  },[departmentId,current]);
  const extraSteps=scope.kind==="steps"&&current.kind==="steps"?current.steps.filter(s=>!scope.steps.includes(s)):[];
  function toggleSteps(on:boolean){
    if(scope.kind!=="steps"||!preview)return;
    setCurrent({kind:"steps",flowId:scope.flowId,steps:on?[...scope.steps,...preview.relatedSteps]:scope.steps});
  }
  async function apply(){
    setBusy(true);
    try{const r=await undoApply(departmentId,current,[...ticked]);setResult(r);refreshUndoCounts()}
    catch{setError(true)}
    finally{setBusy(false)}
  }
  const label=(i:UndoItem)=>i.action==="moveBack"?`${c.actions.moveBack} ${shortPath(i.path)}`:`${c.actions[i.action]} ${shortPath(i.path)}`;
  const count=preview?selectedCount(preview,ticked):0;
  const related=preview&&scope.kind==="steps"?preview.relatedSteps:[];
  return <dialog ref={dialog} className="undo-dialog" aria-labelledby="undo-title" onClose={onClose} onCancel={e=>{if(busy)e.preventDefault()}}>
    <h2 id="undo-title">{c.title[scope.kind]}</h2>
    {!result&&<p>{c.intro}</p>}
    {error&&<p role="alert" className="error">{c.failed}</p>}
    {!preview&&!error&&<p role="status">{c.checking}</p>}
    {preview&&!result&&(preview.items.length===0?<p>{c.nothing}</p>:<ul className="undo-list">{preview.items.map(i=><li key={i.entryId} className={`undo-item is-${i.status}`}>
      <span className="undo-line" title={i.path}>{i.flowStep!==null&&<small className="undo-step">#{i.flowStep}</small>} {label(i)}</span>
      {i.status!=="ready"&&<small className="undo-status">{c.status[i.status]}{i.detail?`: ${c.detail[i.detail]}`:""}</small>}
      {i.status==="changed"&&<label className="undo-tick"><input type="checkbox" checked={ticked.has(i.entryId)} onChange={e=>setTicked(prev=>{const next=new Set(prev);if(e.target.checked)next.add(i.entryId);else next.delete(i.entryId);return next})}/> {c.includeChanged}</label>}
    </li>)}</ul>)}
    {related.length>0&&!result&&<label className="undo-tick"><input type="checkbox" checked={extraSteps.length>0} onChange={e=>toggleSteps(e.target.checked)}/> {c.related(related.join(", "))}</label>}
    {preview&&preview.notUndoable.length>0&&!result&&<p className="undo-note">{c.notUndoable} {preview.notUndoable.slice(0,6).join(", ")}{preview.notUndoable.length>6?"…":""}</p>}
    {!result&&<p className="undo-note">{c.limits}</p>}
    {result&&<div role="status"><p><b>{c.result(result)}</b></p>{result.items.filter(i=>i.result==="failed").map(i=><p key={i.entryId} className="error">{shortPath(i.path)}: {i.error}</p>)}<p className="undo-note">{c.resultNote}</p></div>}
    <div className="undo-actions">
      {!result&&<button type="button" disabled={busy||count===0} onClick={()=>void apply()}>{busy?c.working:c.undo(count)}</button>}
      <button type="button" className="alt" disabled={busy} onClick={()=>dialog.current?.close()}>{result?c.close:c.cancel}</button>
    </div>
  </dialog>;
}

/** The "Undo changes" button of a turn or a flow: shown only when the log has changes to take back; opens the dialog. */
export function UndoButton({departmentId,scope,language,className}:{departmentId:string;scope:UndoScope;language:Language;className?:string}){
  const c=TEXT[language];
  const [open,setOpen]=useState(false);
  const kind=scope.kind==="turn"?"turn":scope.kind==="flow"?"flow":"step";
  const id=scope.kind==="turn"?scope.turnId:scope.kind==="flow"?scope.flowId:`${scope.flowId}#${scope.steps[0]}`;
  const version=useSyncExternalStore(onUndoCounts,()=>cachedUndoCount(departmentId,kind,id)??-1);
  useEffect(()=>{requestUndoCount(departmentId,kind,id)},[departmentId,kind,id,version]);
  if(version<=0&&!open)return null;
  return <>
    <button type="button" className={className??"alt compact undo-button"} onClick={()=>setOpen(true)}>{scope.kind==="steps"?c.button.steps:c.buttonCount(c.button[scope.kind],Math.max(version,0))}</button>
    {open&&<UndoDialog departmentId={departmentId} scope={scope} language={language} onClose={()=>setOpen(false)}/>}
  </>;
}
