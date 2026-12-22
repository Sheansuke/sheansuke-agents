import React,{useEffect,useState} from "react";
import {departmentReferences,type ReferenceEntry} from "../../../web/transport";
import type {Language} from "../../../web/types";
import {LIMITS,splitLines} from "./backlogView";
import styles from "./Backlog.module.css";

// Keep plain text editing and a visible bullet. Convert to Markdown at the form boundary.
export function listKeys(e:React.KeyboardEvent<HTMLTextAreaElement>,change:(value:string)=>void){
  const field=e.currentTarget;
  const {selectionStart:start,selectionEnd:end,value}=field;
  if(start!==end||e.nativeEvent.isComposing||e.ctrlKey||e.metaKey||e.altKey||e.shiftKey)return;
  const line=value.slice(0,start).split("\n").pop()??"";
  let from=start,insert="";
  if(e.key===" "&&line==="*"){
    from--;
    insert="• ";
  }else if(e.key==="Enter"){
    const match=/^(•|\*|-|\d+\.) (.*)$/.exec(line);
    if(!match)return;
    if(!match[2].trim())from-=line.length;
    else insert="\n"+(match[1].endsWith(".")?(Number.parseInt(match[1])+1)+".":match[1])+" ";
  }else return;
  e.preventDefault();
  field.setRangeText(insert,from,start,"end");
  change(field.value);
}

export function ReferencePicker({departmentId,language,value,change,label,remove}:{
  departmentId:string;language:Language;value:string;change:(value:string)=>void;label:string;remove:string;
}){
  const es=language==="es";
  const [open,setOpen]=useState(false);
  const [folder,setFolder]=useState("");
  const [search,setSearch]=useState("");
  const [items,setItems]=useState<ReferenceEntry[]|null>(null);
  const [failed,setFailed]=useState(false);
  const refs=splitLines(value);
  useEffect(()=>{
    if(!open)return;
    let live=true;
    setItems(null);
    setFailed(false);
    const timer=setTimeout(()=>{
      departmentReferences(departmentId,folder+search).then(rows=>{
        if(live)setItems(rows);
      }).catch(()=>{if(live)setFailed(true)});
    },150);
    return ()=>{live=false;clearTimeout(timer)};
  },[open,folder,search,departmentId]);
  const navigate=(path:string)=>{setFolder(path);setSearch("")};
  return <fieldset className={styles.field}>
    <legend>{label} · {refs.length}/{LIMITS.refs}</legend>
    {refs.map((ref,i)=><div className={styles.file} key={i}>
      <code>{ref}</code>
      <button type="button" className={styles.link} aria-label={remove+": "+ref} onClick={()=>change(refs.filter((_,n)=>n!==i).join("\n"))}>{remove}</button>
    </div>)}
    <button type="button" className={styles.secondary} aria-expanded={open} onClick={()=>setOpen(!open)}>
      {open?(es?"Cerrar explorador":"Close browser"):(es?"Elegir archivos":"Browse files")}
    </button>
    {open&&<>
      {folder&&<button type="button" className={styles.link} onClick={()=>navigate(folder.replace(/[^/]+\/$/,""))}>← {folder}</button>}
      <input type="search" autoFocus aria-label={label} placeholder={es?"Buscar en esta carpeta":"Search this folder"} value={search}
        onChange={e=>setSearch(e.target.value)} onKeyDown={e=>{if(e.key==="Enter")e.preventDefault()}}/>
      <div className={styles.browser}>
        {failed?<p role="alert">{es?"No se pudo leer la carpeta. Cierra y vuelve a abrir.":"Could not read folder. Close and reopen to retry."}</p>
          :!items?<p role="status">{es?"Buscando…":"Searching…"}</p>
          :!items.length?<p role="status">{es?"Sin resultados en el departamento.":"No matches in department folders."}</p>
          :items.map(item=><button type="button" key={item.ref} disabled={item.kind==="file"&&(refs.includes(item.ref)||refs.length>=LIMITS.refs)}
            onClick={()=>item.kind==="dir"?navigate(item.ref.replace(/\/?$/,"/")):change([...refs,item.ref].join("\n"))}>
            {item.kind==="dir"?"▸ ":refs.includes(item.ref)?"✓ ":"+ "}{item.ref}
          </button>)}
      </div>
    </>}
  </fieldset>;
}
