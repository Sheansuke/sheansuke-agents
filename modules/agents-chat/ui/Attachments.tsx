import React,{useEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";

/** A file the user attached to the message being written. It is copied into the department's resources folder when the
 *  message is sent; `ref` is set once that happened (so a send that failed afterwards does not copy it again). */
export type PendingAttachment={id:number;file:File;ref?:string};
/** Above this size a note warns that sending may take a while; nothing is blocked. */
export const LARGE_ATTACHMENT_BYTES=50*1024*1024;

const TEXT={
  es:{add:"Adjuntar archivos",list:"Archivos adjuntos",remove:"Quitar (cancela la copia si está en curso)",large:"Archivo muy grande: enviarlo puede tardar.",copying:"Copiando",lobby:"Este agente no está en un departamento: no puede recibir archivos."},
  en:{add:"Attach files",list:"Attached files",remove:"Remove (cancels the copy if it is running)",large:"Very large file: sending may take a while.",copying:"Copying",lobby:"This agent is not in a department, so it cannot receive files."},
};
const sizeLabel=(size:number)=>size<1024?`${size} B`:size<1024*1024?`${(size/1024).toFixed(0)} KB`:`${(size/1024/1024).toFixed(1)} MB`;

/** The "+" button at the bottom-left of the composer: opens the system file picker. */
export function AttachButton({language,disabled,onFiles}:{language:Language;disabled:boolean;onFiles:(files:File[])=>void}){
  const t=TEXT[language];const input=useRef<HTMLInputElement>(null);
  return <>
    <input ref={input} type="file" multiple hidden tabIndex={-1} aria-hidden="true" onChange={e=>{const files=Array.from(e.target.files??[]);e.target.value="";if(files.length)onFiles(files)}}/>
    <button type="button" className="composer-attach" disabled={disabled} aria-label={t.add} title={disabled?t.lobby:t.add} onMouseDown={e=>e.preventDefault()} onClick={()=>input.current?.click()}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 5v14M5 12h14"/></svg>
    </button>
  </>;
}

/** Small cards above the text box: a thumbnail for images, an icon for other files, the name and a button to remove it. */
export function AttachmentCards({items,progress,language,onRemove}:{items:PendingAttachment[];progress:Record<number,number>;language:Language;onRemove:(id:number)=>void}){
  const t=TEXT[language];
  if(!items.length)return null;
  return <ul className="composer-attachments" aria-label={t.list}>{items.map(item=><AttachmentCard key={item.id} item={item} progress={progress[item.id]} language={language} onRemove={onRemove}/>)}</ul>;
}
function AttachmentCard({item,progress,language,onRemove}:{item:PendingAttachment;progress?:number;language:Language;onRemove:(id:number)=>void}){
  const t=TEXT[language];const isImage=item.file.type.startsWith("image/");
  const [url,setUrl]=useState<string|null>(null);
  useEffect(()=>{if(!isImage)return;const made=URL.createObjectURL(item.file);setUrl(made);return()=>URL.revokeObjectURL(made)},[item.file,isImage]);
  const large=item.file.size>LARGE_ATTACHMENT_BYTES;
  return <li className={"attachment-card"+(large?" is-large":"")} title={`${item.file.name} · ${sizeLabel(item.file.size)}${large?` · ${t.large}`:""}`}>
    {isImage&&url?<img className="attachment-thumb" src={url} alt=""/>:<svg className="attachment-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5"/></svg>}
    <span className="attachment-text"><span className="attachment-name">{item.file.name}</span>{large&&<small className="attachment-warn">{t.large}</small>}</span>
    {progress!==undefined&&<span className="attachment-progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(progress*100)} aria-label={`${t.copying}: ${item.file.name}`} style={{width:`${Math.round(progress*100)}%`}}/>}
    <button type="button" className="attachment-remove" aria-label={`${t.remove}: ${item.file.name}`} onMouseDown={e=>e.preventDefault()} onClick={()=>onRemove(item.id)}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18"/></svg>
    </button>
  </li>;
}
