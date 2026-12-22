import {useEffect,useMemo,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import type {Conversation} from "../../../web/transport";

import {buildEntries,initials,previewText,relativeTime} from "./conversationList";
import type {Category,Entry} from "./conversationList";
/** A chat's title; when several chats of the same category share it, a number (1 = oldest) tells them apart. */
export function conversationLabel(c:Conversation,siblings:Conversation[]){
  const same=siblings.filter(x=>x.title===c.title);if(same.length<2)return c.title;
  const oldestFirst=[...same].sort((a,b)=>a.created_at<b.created_at?-1:a.created_at>b.created_at?1:0);
  return `${c.title} · ${oldestFirst.indexOf(c)+1}`;
}
export const MAX_TITLE=80;

/** "☰ Conversations": the department's chats as one compact list, newest activity first (the shared chat on top).
 * An agent with a single chat is one flat row; an agent with several gets a collapsible group. Each row shows a one-line
 * preview, its age and a "running" badge. New chat (＋), rename (✎) and delete (🗑, with a confirmation; it goes to the
 * trash) appear on hover or focus, and always on touch screens. A search box filters by agent, title or preview.
 * Closes on Escape and on a click outside it. */
export function ConversationDrawer({language,categories,categoryLabel,conversations,isActive,runningId,disabled,open,setOpen,onNew,onChoose,onRename,onDelete}:{
  language:Language;categories:Category[];categoryLabel:(c:Category)=>string;conversations:Conversation[];isActive:(c:Category,id:string)=>boolean;
  /** The chat whose agent is answering right now, if any. */runningId?:string;disabled:boolean;
  open:boolean;setOpen:(open:boolean)=>void;onNew:(c:Category)=>void;onChoose:(c:Category,id:string)=>void;onRename:(id:string,title:string)=>Promise<string|null>;
  /** Moves the chat to the trash; resolves to the error to show, or null when it was deleted. */onDelete:(id:string)=>Promise<string|null>}){
  const es=language==="es";
  const box=useRef<HTMLDivElement>(null);
  const toggle=useRef<HTMLButtonElement>(null);
  const [editing,setEditing]=useState<{id:string;title:string;error:string}|null>(null);
  const [confirming,setConfirming]=useState<{id:string;error:string;working:boolean}|null>(null);
  const [query,setQuery]=useState("");
  /** Groups the user opened or closed by hand; the rest follow "contains the open chat". */
  const [toggled,setToggled]=useState<Record<string,boolean>>({});
  useEffect(()=>{
    if(!open){setEditing(null);setConfirming(null);setQuery("");setToggled({});return}
    const away=(e:PointerEvent)=>{if(box.current&&!box.current.contains(e.target as Node))setOpen(false)};
    document.addEventListener("pointerdown",away);
    return ()=>document.removeEventListener("pointerdown",away);
  },[open,setOpen]);
  const now=useMemo(()=>Date.now(),[open,conversations]);
  // The menu names an agent plainly (the "@- " prefix is how the chat addresses it, not part of its name).
  const plainLabel=useMemo(()=>(c:Category)=>categoryLabel(c).replace(/^@-\s*/,""),[categoryLabel]);
  const entries=useMemo(()=>buildEntries(categories,conversations,plainLabel,query),[categories,conversations,plainLabel,query]);
  const searching=query.trim()!=="";
  async function save(){
    if(!editing)return;
    const title=editing.title.trim().replace(/\s+/g," ");
    if(!title||title.length>MAX_TITLE){setEditing({...editing,error:es?`Escribe de 1 a ${MAX_TITLE} caracteres.`:`Type 1 to ${MAX_TITLE} characters.`});return}
    const error=await onRename(editing.id,title);
    if(error)setEditing(current=>current&&{...current,error});else setEditing(null);
  }
  async function remove(id:string){
    setConfirming({id,error:"",working:true});
    const error=await onDelete(id);
    if(error)setConfirming({id,error,working:false});else setConfirming(null);
  }
  const startRename=(c:Conversation)=>{setConfirming(null);setEditing({id:c.id,title:c.title,error:""})};
  const startDelete=(c:Conversation)=>{setEditing(null);setConfirming({id:c.id,error:"",working:false})};
  const isDefaultTitle=(c:Conversation)=>c.title==="Principal"||c.title==="General";

  /** A chat's row; `name` is what it is called here (the agent for a flat row, the chat's title inside a group). */
  function row(c:Conversation,entry:Entry,name:string,subtitle:string,flat:boolean){
    if(editing?.id===c.id)return <form key={c.id} className="conversation-rename" onSubmit={e=>{e.preventDefault();void save()}}>
      <input autoFocus value={editing.title} maxLength={MAX_TITLE+20} aria-label={es?"Nuevo nombre de la conversación":"New conversation name"} aria-invalid={!!editing.error}
        onChange={e=>setEditing({...editing,title:e.target.value,error:""})} onKeyDown={e=>{if(e.key==="Escape"){e.preventDefault();e.stopPropagation();setEditing(null)}}}/>
      <button type="submit" className="compact">{es?"Guardar":"Save"}</button>
      <button type="button" className="compact alt" onClick={()=>setEditing(null)}>{es?"Cancelar":"Cancel"}</button>
      {editing.error&&<small role="alert" className="error">{editing.error}</small>}
    </form>;
    if(confirming?.id===c.id)return <div key={c.id} className="conversation-confirm" role="group" aria-label={es?`Eliminar ${c.title}`:`Delete ${c.title}`} onKeyDown={e=>{if(e.key==="Escape"){e.preventDefault();e.stopPropagation();if(!confirming.working)setConfirming(null)}}}>
      <span>{es?`¿Eliminar «${c.title}»? Va a la papelera: podrás deshacerlo o restaurarlo desde Configuración > Agentes > Chats eliminados.`:`Delete “${c.title}”? It goes to the trash: you can undo it or restore it from Settings > Agents > Deleted chats.`}</span>
      <button type="button" className="compact danger" disabled={confirming.working} onClick={()=>void remove(c.id)}>{confirming.working?(es?"Eliminando…":"Deleting…"):(es?"Eliminar":"Delete")}</button>
      <button type="button" className="compact alt" autoFocus disabled={confirming.working} onClick={()=>setConfirming(null)}>{es?"Cancelar":"Cancel"}</button>
      {confirming.error&&<small role="alert" className="error">{confirming.error}</small>}
    </div>;
    const running=runningId===c.id;
    const preview=previewText(c.preview);
    const age=relativeTime(c.last_at,now,language);
    return <div key={c.id} className={`conversation-row${flat?"":" nested"}${isActive(entry.category,c.id)?" current":""}`}>
      <button type="button" className="conversation-item" aria-current={isActive(entry.category,c.id)?"true":undefined} disabled={disabled} onClick={()=>onChoose(entry.category,c.id)}>
        {flat&&<span className="conversation-avatar" aria-hidden="true">{entry.category==="general"?"G":initials(entry.label)}</span>}
        <span className="conversation-text">
          <span className="conversation-line"><strong>{name}</strong>{running&&<span className="conversation-running">{es?"Respondiendo…":"Running…"}</span>}<time>{age}</time></span>
          <span className="conversation-preview">{subtitle&&<em>{subtitle}</em>}{preview||(es?"Sin mensajes todavía":"No messages yet")}</span>
        </span>
      </button>
      <span className="conversation-actions">
        {flat&&<button type="button" className="conversation-icon" disabled={disabled} title={es?"Nueva conversación":"New conversation"} aria-label={es?`Nueva conversación: ${entry.label}`:`New conversation: ${entry.label}`} onClick={()=>onNew(entry.category)}>＋</button>}
        <button type="button" className="conversation-icon" disabled={disabled} title={es?"Renombrar":"Rename"} aria-label={es?`Renombrar ${c.title}`:`Rename ${c.title}`} onClick={()=>startRename(c)}>✎</button>
        <button type="button" className="conversation-icon conversation-delete-button" disabled={disabled} title={es?"Eliminar":"Delete"} aria-label={es?`Eliminar ${c.title}`:`Delete ${c.title}`} onClick={()=>startDelete(c)}>🗑</button>
      </span>
    </div>;
  }

  function entryView(entry:Entry){
    const {category,label,chats}=entry;
    if(chats.length===1){const c=chats[0];return <section key={category}>{row(c,entry,label,isDefaultTitle(c)?"":`${c.title} · `,true)}</section>}
    if(chats.length===0)return <section key={category} className="conversation-empty-agent">
      <div className="conversation-row"><span className="conversation-avatar" aria-hidden="true">{initials(label)}</span><span className="conversation-text"><span className="conversation-line"><strong>{label}</strong></span><span className="conversation-preview">{es?"Sin conversaciones":"No conversations"}</span></span>
        <span className="conversation-actions always"><button type="button" className="conversation-icon" disabled={disabled} title={es?"Nueva conversación":"New conversation"} aria-label={es?`Nueva conversación: ${label}`:`New conversation: ${label}`} onClick={()=>onNew(category)}>＋</button></span></div></section>;
    const expanded=searching||(toggled[category]??chats.some(c=>isActive(category,c.id)));
    return <section key={category} className="conversation-group">
      <div className="conversation-heading">
        <button type="button" className="conversation-group-toggle" aria-expanded={expanded} disabled={searching} onClick={()=>setToggled(t=>({...t,[category]:!expanded}))}>
          <span aria-hidden="true">{expanded?"▾":"▸"}</span><strong>{label}</strong><small>{es?`${chats.length} conversaciones`:`${chats.length} chats`}</small></button>
        <span className="conversation-actions always"><button type="button" className="conversation-icon" disabled={disabled} title={es?"Nueva conversación":"New conversation"} aria-label={es?`Nueva conversación: ${label}`:`New conversation: ${label}`} onClick={()=>onNew(category)}>＋</button></span>
      </div>
      {expanded&&chats.map(c=>row(c,entry,conversationLabel(c,chats),"",false))}
    </section>;
  }

  return <div className="conversation-browser" ref={box} onKeyDown={e=>{if(e.key==="Escape"&&open&&!editing&&!confirming){e.preventDefault();setOpen(false);toggle.current?.focus()}}}>
    <button ref={toggle} type="button" data-tour="chats" className="alt compact" aria-expanded={open} onClick={()=>setOpen(!open)}>{es?"☰ Conversaciones":"☰ Conversations"}</button>
    {open&&<div className="conversation-drawer">
      <input type="search" className="conversation-search" autoFocus value={query} onChange={e=>setQuery(e.target.value)} placeholder={es?"Buscar conversaciones…":"Search conversations…"} aria-label={es?"Buscar conversaciones":"Search conversations"}/>
      {entries.map(entryView)}
      {entries.length===0&&<p className="conversation-none" role="status">{es?"Ninguna conversación coincide.":"No conversations match."}</p>}
    </div>}
  </div>;
}
