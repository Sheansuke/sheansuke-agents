import type {AgentId} from "../../../web/types";
import type {Conversation} from "../../../web/transport";

export type Category="general"|AgentId;
/** One line of the Conversations menu: the shared chat or one agent, with its chats newest first. */
export type Entry={category:Category;label:string;chats:Conversation[];latest:string};

const plain=(s:string)=>s.normalize("NFD").replace(/[̀-ͯ]/g,"").toLowerCase();

/** The database stores UTC as "YYYY-MM-DD HH:MM:SS". */
export function parseStored(at:string):number{const t=Date.parse(at.includes("T")?at:`${at.replace(" ","T")}Z`);return Number.isNaN(t)?0:t}

/** Short age of a chat's last activity: "now", "12m", "3h", a weekday within the week, otherwise the date. */
export function relativeTime(at:string,now:number,language:"en"|"es"):string{
  const t=parseStored(at);if(!t)return"";
  const minutes=Math.max(0,Math.floor((now-t)/60000));
  if(minutes<1)return language==="es"?"ahora":"now";
  if(minutes<60)return `${minutes}m`;
  if(minutes<1440)return `${Math.floor(minutes/60)}h`;
  if(minutes<10080)return new Date(t).toLocaleDateString(language,{weekday:"short"});
  return new Date(t).toLocaleDateString(language,{day:"numeric",month:"short"});
}

/** One-line preview of a message: markdown marks and extra whitespace removed. */
export function previewText(text:string|null|undefined):string{
  return (text??"").replace(/```[\s\S]*?```/g," ").replace(/[`*_>#~|]/g,"").replace(/!?\[([^\]]*)\]\([^)]*\)/g,"$1").replace(/\s+/g," ").trim().slice(0,140);
}

/** The menu's entries: the shared chat first, then agents by latest activity. A query keeps the entries
 * (and, inside them, the chats) whose name, title or preview contain it, ignoring case and accents. */
export function buildEntries(categories:Category[],conversations:Conversation[],label:(c:Category)=>string,query:string):Entry[]{
  const q=plain(query.trim());
  const entries:Entry[]=[];
  for(const category of categories){
    const name=label(category);
    let chats=conversations.filter(c=>category==="general"?c.kind==="general":c.kind==="private"&&c.agent_id===category).sort((a,b)=>parseStored(b.last_at)-parseStored(a.last_at));
    if(q&&!plain(name).includes(q)){chats=chats.filter(c=>plain(c.title).includes(q)||plain(previewText(c.preview)).includes(q));if(!chats.length)continue}
    entries.push({category,label:name,chats,latest:chats[0]?.last_at??""});
  }
  const rank=(e:Entry)=>e.category==="general"?Infinity:parseStored(e.latest);
  return entries.sort((a,b)=>rank(b)-rank(a));
}

/** "artista 2d" → "A2", "diseñador de juegos" → "DD": a short badge for a row. */
export function initials(name:string):string{
  const words=name.replace(/^@-\s*/,"").split(/\s+/).filter(Boolean);
  return ((words[0]?.[0]??"")+(words.length>1?words[1][0]:words[0]?.[1]??"")).toUpperCase();
}
