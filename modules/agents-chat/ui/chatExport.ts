/** "Copy whole chat": one conversation as Markdown, with author and time per message (pure, unit-tested). */
export type ExportMessage={role:"user"|"assistant";agentName:string;text:string;createdAt?:string;failed?:boolean;flowId?:string;flowStep?:number;provider?:string};

const pad=(n:number)=>String(n).padStart(2,"0");
/** The engine saves "YYYY-MM-DD HH:MM:SS" in UTC; messages sent in this session may carry an ISO time instead. */
export function parseTime(value?:string):number|null{
  if(!value)return null;
  const iso=/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}(:\d{2})?$/.test(value)?value.replace(" ","T")+"Z":value;
  const ms=Date.parse(iso);return Number.isNaN(ms)?null:ms;
}
const local=(ms:number)=>{const d=new Date(ms);return `${d.getFullYear()}-${pad(d.getMonth()+1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`};

export function chatMarkdown({title,department,messages,es,now}:{title:string;department?:string;messages:ExportMessage[];es:boolean;now:number}):string{
  const you=es?"Tú":"You",flow=es?"Flujo":"Flow",step=es?"paso":"step",failed=es?"falló":"failed";
  const count=messages.length,noun=es?(count===1?"mensaje":"mensajes"):(count===1?"message":"messages");
  const out=[`# ${title}${department?` — ${department}`:""}`,"",`_${es?"Copiado el":"Copied on"} ${local(now)} · ${count} ${noun}_`];
  for(const m of messages){
    const time=parseTime(m.createdAt);
    const who=m.role==="user"?`${you} → ${m.flowId?flow:`@${m.agentName}`}`:`@${m.agentName}${m.provider?` (${m.provider})`:""}`;
    const bits=[`**${who}**`];
    if(m.flowStep!=null)bits.push(`${step} ${m.flowStep}`);
    if(time!==null)bits.push(local(time));
    if(m.failed)bits.push(`_${failed}_`);
    out.push("","---","",bits.join(" · "),"",m.text.replace(/\r\n/g,"\n").trimEnd());
  }
  return out.join("\n")+"\n";
}

/** chat-<title>-2026-12-06_21-30.md: title reduced to letters, digits and dashes (accents kept out for every file system). */
export function chatFileName(title:string,now:number):string{
  const d=new Date(now);
  const slug=title.normalize("NFD").replace(/[̀-ͯ]/g,"").toLowerCase().replace(/[^a-z0-9]+/g,"-").replace(/^-+|-+$/g,"").slice(0,50)||"chat";
  return `chat-${slug}-${d.getFullYear()}-${pad(d.getMonth()+1)}-${pad(d.getDate())}_${pad(d.getHours())}-${pad(d.getMinutes())}.md`;
}
