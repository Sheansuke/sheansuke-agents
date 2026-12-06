import {useEffect,useRef,useState} from "react";
import type {AgentId,Language} from "../../../web/types";
import type {Conversation} from "../../../web/transport";

type Category="general"|AgentId;
/** A chat's title; when several chats of the same category share it, a number (1 = oldest) tells them apart. */
export function conversationLabel(c:Conversation,siblings:Conversation[]){const same=siblings.filter(x=>x.title===c.title);if(same.length<2)return c.title;return `${c.title} · ${same.length-same.indexOf(c)}`}
export const MAX_TITLE=80;

/** "☰ Conversations": every chat of the department by category, new chat (+), choose, and rename (✎).
 * Closes on Escape and on a click outside it. */
export function ConversationDrawer({language,categories,categoryLabel,conversations,isActive,disabled,open,setOpen,onNew,onChoose,onRename}:{
  language:Language;categories:Category[];categoryLabel:(c:Category)=>string;conversations:Conversation[];isActive:(c:Category,id:string)=>boolean;disabled:boolean;
  open:boolean;setOpen:(open:boolean)=>void;onNew:(c:Category)=>void;onChoose:(c:Category,id:string)=>void;onRename:(id:string,title:string)=>Promise<string|null>}){
  const es=language==="es";
  const box=useRef<HTMLDivElement>(null);
  const toggle=useRef<HTMLButtonElement>(null);
  const [editing,setEditing]=useState<{id:string;title:string;error:string}|null>(null);
  useEffect(()=>{
    if(!open){setEditing(null);return}
    const away=(e:PointerEvent)=>{if(box.current&&!box.current.contains(e.target as Node))setOpen(false)};
    document.addEventListener("pointerdown",away);
    return ()=>document.removeEventListener("pointerdown",away);
  },[open,setOpen]);
  const of=(category:Category)=>conversations.filter(c=>category==="general"?c.kind==="general":c.kind==="private"&&c.agent_id===category);
  async function save(){
    if(!editing)return;
    const title=editing.title.trim().replace(/\s+/g," ");
    if(!title||title.length>MAX_TITLE){setEditing({...editing,error:es?`Escribe de 1 a ${MAX_TITLE} caracteres.`:`Type 1 to ${MAX_TITLE} characters.`});return}
    const error=await onRename(editing.id,title);
    if(error)setEditing(current=>current&&{...current,error});else setEditing(null);
  }
  return <div className="conversation-browser" ref={box} onKeyDown={e=>{if(e.key==="Escape"&&open&&!editing){e.preventDefault();setOpen(false);toggle.current?.focus()}}}>
    <button ref={toggle} type="button" className="alt compact" aria-expanded={open} onClick={()=>setOpen(!open)}>{es?"☰ Conversaciones":"☰ Conversations"}</button>
    {open&&<div className="conversation-drawer">{categories.map(category=><section key={category}>
      <div className="conversation-heading"><strong>{categoryLabel(category)}</strong><button type="button" className="compact" disabled={disabled} aria-label={es?`Nueva conversación: ${categoryLabel(category)}`:`New conversation: ${categoryLabel(category)}`} onClick={()=>onNew(category)}>+</button></div>
      {of(category).map(c=>editing?.id===c.id
        ?<form key={c.id} className="conversation-rename" onSubmit={e=>{e.preventDefault();void save()}}>
            <input autoFocus value={editing.title} maxLength={MAX_TITLE+20} aria-label={es?"Nuevo nombre de la conversación":"New conversation name"} aria-invalid={!!editing.error}
              onChange={e=>setEditing({...editing,title:e.target.value,error:""})} onKeyDown={e=>{if(e.key==="Escape"){e.preventDefault();e.stopPropagation();setEditing(null)}}}/>
            <button type="submit" className="compact">{es?"Guardar":"Save"}</button>
            <button type="button" className="compact alt" onClick={()=>setEditing(null)}>{es?"Cancelar":"Cancel"}</button>
            {editing.error&&<small role="alert" className="error">{editing.error}</small>}
          </form>
        :<div key={c.id} className="conversation-row">
            <button type="button" className="alt compact conversation-item" aria-pressed={isActive(category,c.id)} disabled={disabled} onClick={()=>onChoose(category,c.id)}>{conversationLabel(c,of(category))}</button>
            <button type="button" className="conversation-rename-button" disabled={disabled} title={es?"Renombrar":"Rename"} aria-label={es?`Renombrar ${c.title}`:`Rename ${c.title}`} onClick={()=>setEditing({id:c.id,title:c.title,error:""})}>✎</button>
          </div>)}
    </section>)}</div>}
  </div>;
}
