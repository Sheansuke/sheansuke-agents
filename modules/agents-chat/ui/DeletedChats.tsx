import {useCallback,useEffect,useState} from "react";
import type {Language} from "../../../web/types";
import {departmentDisplayName} from "../../../web/i18n";
import {deletedChats,restoreDeletedChat,type ChatRestored,type DeletedChatItem} from "../../../web/transport";
import {chatTrashErrorText} from "./chatTrash";

const copy={
  es:{title:"Chats eliminados",show:(n:number)=>`Mostrar (${n})`,hide:"Ocultar",
    hint:"Los chats eliminados se guardan aquí con todos sus mensajes hasta que los restaures; nada se borra solo. Al restaurar, el chat vuelve a su lugar. Si usaba una sesión de Codex, el siguiente mensaje empieza una sesión nueva (el historial se conserva y se le envía).",
    empty:"No hay chats eliminados.",general:"Chat general",deletedOn:"eliminado el",messages:(n:number)=>n===1?"1 mensaje":`${n} mensajes`,
    restore:"Restaurar",restoring:"Restaurando…",restored:(t:string)=>`«${t}» restaurado.`,fresh:" Su sesión de Codex empieza de nuevo en el siguiente mensaje.",away:(a:string)=>` Se mostrará cuando @${a} vuelva a su departamento.`},
  en:{title:"Deleted chats",show:(n:number)=>`Show (${n})`,hide:"Hide",
    hint:"Deleted chats are kept here with all their messages until you restore them; nothing is purged automatically. A restored chat goes back where it was. If it used a Codex session, the next message starts a fresh session (the history is kept and sent to it).",
    empty:"There are no deleted chats.",general:"General chat",deletedOn:"deleted on",messages:(n:number)=>n===1?"1 message":`${n} messages`,
    restore:"Restore",restoring:"Restoring…",restored:(t:string)=>`“${t}” restored.`,fresh:" Its Codex session starts over with the next message.",away:(a:string)=>` It will show again when @${a} returns to its department.`},
};

/** The app's trash of deleted chats, with restore. Collapsed by default; `refreshKey` reloads it (a chat was deleted or undone). */
export function DeletedChatsPanel({language,disabled,refreshKey,onRestored}:{language:Language;disabled:boolean;refreshKey:number;onRestored:(restored:ChatRestored)=>void}){
  const c=copy[language];
  const [items,setItems]=useState<DeletedChatItem[]|null>(null);
  const [open,setOpen]=useState(false);
  const [busy,setBusy]=useState<string|null>(null);
  const [note,setNote]=useState("");
  const [error,setError]=useState("");
  const load=useCallback(async()=>{try{setItems((await deletedChats()).items);setError("")}catch(e){setError(chatTrashErrorText(e,language,"restore"))}},[language]);
  useEffect(()=>{void load()},[load,refreshKey]);
  async function restore(item:DeletedChatItem){
    setBusy(item.id);setNote("");setError("");
    try{const r=await restoreDeletedChat(item.id);onRestored(r);setNote(c.restored(r.title)+(r.freshSession?c.fresh:"")+(r.agentAway?c.away(item.agentName??""):""))}catch(e){setError(chatTrashErrorText(e,language,"restore"))}
    setBusy(null);void load();
  }
  const count=items?.length??0;
  const when=(ms:number)=>new Date(ms).toLocaleString(language,{dateStyle:"medium",timeStyle:"short"});
  return <section className="deleted-agents deleted-chats" aria-labelledby="deleted-chats-title">
    <div className="deleted-agents-head">
      <h3 id="deleted-chats-title">{c.title}</h3>
      <button type="button" className="alt compact" aria-expanded={open} aria-controls="deleted-chats-body" onClick={()=>setOpen(v=>!v)}>{open?c.hide:c.show(count)}</button>
    </div>
    {note&&<small role="status">{note}</small>}
    {error&&<p className="error" role="alert">{error}</p>}
    {open&&<div id="deleted-chats-body">
      <small>{c.hint}</small>
      {items&&(items.length===0?<p className="deleted-agents-empty">{c.empty}</p>:<ul className="deleted-agents-list">{items.map(item=><li key={item.id}>
        <span className="deleted-agents-identity"><strong>{item.title}</strong><small>{item.kind==="general"?c.general:`@${item.agentName??"?"}`} · {departmentDisplayName({id:item.departmentId,name:item.departmentName},language)} · {c.messages(item.messages)} · {c.deletedOn} {when(item.deletedAt)}</small></span>
        <button type="button" className="alt compact" disabled={disabled||busy!==null} aria-label={`${c.restore} ${item.title}`} onClick={()=>void restore(item)}>{busy===item.id?c.restoring:c.restore}</button>
      </li>)}</ul>)}
    </div>}
  </section>;
}
