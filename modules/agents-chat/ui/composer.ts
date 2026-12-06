import type {AgentId,AgentEfforts,AgentModels} from "../../../web/types";
export type SelectedModel={agent:AgentId;id:string;effort?:string};

/**
 * Agent names are free labels ("Director visual", "el pepe 2"): 1–24 letters (accents too), numbers, single spaces, "_" or "-".
 * In chat an agent is mentioned by its handle: the name in lowercase with spaces as "_" ("@director_visual").
 * The backend applies the same rules (storage.rs clean_agent_name / valid_agent_name / agent_handle).
 */
export const cleanAgentName=(name:string)=>name.trim().split(/\s+/).filter(Boolean).join(" ");
export const validAgentName=(name:string)=>{const clean=cleanAgentName(name);const count=Array.from(clean).length;return count>=1&&count<=24&&/^[\p{L}\p{N}_-]+(?: [\p{L}\p{N}_-]+)*$/u.test(clean)};
export const agentHandle=(name:string)=>cleanAgentName(name).toLowerCase().replace(/ /g,"_");
/** Same name for uniqueness: "Director Visual", "director visual" and "director_visual" collide (they share a handle). */
export const sameAgentName=(a:string,b:string)=>agentHandle(a)===agentHandle(b);
/** A free copy name: the name itself, otherwise "name 2" (or "name_2" for names without spaces), "name 3"… */
export function freeAgentName(name:string,taken:(candidate:string)=>boolean):string{
  if(!taken(name))return name;
  const glue=name.includes(" ")?" ":"_";
  for(let n=2;n<100;n++){const suffix=`${glue}${n}`;const base=Array.from(name).slice(0,24-suffix.length).join("").trimEnd();const candidate=`${base}${suffix}`;if(!taken(candidate))return candidate}
  return "";
}
const handleOf=(names:Record<AgentId,string>,id:AgentId)=>agentHandle(names[id]??"");
export function selectedPrefix(draft:string, selected:SelectedModel|null,names:Record<AgentId,string>):string|null {
  if(!selected)return null;
  const prefix=`@${handleOf(names,selected.agent)} @${selected.id} ${selected.effort?`@${selected.effort} `:""}`;
  return draft.startsWith(prefix)?prefix:null;
}

/**
 * A mention is "@name" at the start of the text or after a blank, ending at a blank, the end of the text or punctuation.
 * So "ana@mail.com" and "x@ana" are not mentions, while "hola @ana, ¿puedes…?" is.
 */
const MENTION=/(^|\s)@([\p{L}\p{N}_-]{1,24})(?=$|[\s.,;:!?¡¿)\]}"'])/giu;

/** Ranges of quoted lines ("> …"). Mentions inside a quote are only text: quoting a message never adds a recipient. */
function quotedRanges(text:string):[number,number][]{
  const ranges:[number,number][]=[];let start=0;
  for(const line of text.split("\n")){if(/^\s*>/.test(line))ranges.push([start,start+line.length]);start+=line.length+1}
  return ranges;
}
const inQuote=(ranges:[number,number][],at:number)=>ranges.some(([a,b])=>at>=a&&at<=b);

/** Agents mentioned anywhere in the text (each once, in order of appearance) and @words that name no agent. */
export function findMentions(text:string,agents:AgentId[],names:Record<AgentId,string>):{agents:AgentId[];unknown:string[]}{
  const found:AgentId[]=[];const unknown:string[]=[];
  const quoted=quotedRanges(text);
  for(const match of text.matchAll(MENTION)){
    if(inQuote(quoted,match.index!+match[1].length))continue;
    const agent=agents.find(id=>handleOf(names,id)===match[2].toLowerCase());
    if(agent){if(!found.includes(agent))found.push(agent)}else unknown.push(match[2]);
  }
  return {agents:found,unknown};
}

/** The "@partial" being typed right before the caret (after a blank or at the start), for the agent suggestions. */
export function mentionAtCaret(draft:string,caret:number):{start:number;query:string}|null{
  const match=draft.slice(0,caret).match(/(^|\s)@([\p{L}\p{N}_-]*)$/iu);
  if(!match)return null;
  return {start:caret-match[2].length-1,query:match[2]};
}

/** Replaces the "@partial" before the caret with "@handle " (from the agent's name) and returns the new text and caret position. */
export function insertMention(draft:string,caret:number,name:string):{draft:string;caret:number}{
  const at=mentionAtCaret(draft,caret);
  const start=at?at.start:caret;
  const before=draft.slice(0,start);
  const glue=before&&!/\s$/.test(before)?" ":"";
  const rest=draft.slice(caret).replace(/^\s+/,"");
  const inserted=`${glue}@${agentHandle(name)} `;
  return {draft:before+inserted+rest,caret:before.length+inserted.length};
}

export const ERROR_MENTION="Menciona a un agente con @nombre en cualquier parte del mensaje.";
export const ERROR_MANY="Menciona a un solo agente por mensaje.";
export const ERROR_UNKNOWN="Ese agente no está en el departamento. Agrégalo antes de escribirle.";
export const ERROR_LENGTH="El mensaje debe tener entre 1 y 4000 bytes.";

/**
 * Works out who a message goes to and what text is sent.
 * - Shared chat: exactly one agent must be mentioned somewhere (repeating the same mention counts once).
 * - Private chat (`fixedAgent`): it always goes to that agent and no mention is needed; other @words stay as text.
 * - A model chosen with the picker ("@name @model [@effort] " at the start) applies to that agent.
 * A mention at the very start ("@ana hola") is removed from the text, as before; anywhere else the whole message is sent as written.
 */
export function parseChat(draft:string,selected:SelectedModel|null,defaults:AgentModels,defaultEfforts:AgentEfforts,agents:AgentId[],names:Record<AgentId,string>,fixedAgent?:AgentId):{agent:AgentId;model:string|undefined;effort:string|undefined;text:string}|{error:string}{
  const prefix=selectedPrefix(draft,selected,names);
  const body=prefix?draft.slice(prefix.length):draft;
  let agent:AgentId|undefined;
  if(fixedAgent){
    if(prefix&&selected?.agent!==fixedAgent)return {error:ERROR_UNKNOWN};
    agent=fixedAgent;
  }else{
    const {agents:mentioned,unknown}=findMentions(body,agents,names);
    const all=prefix&&selected&&!mentioned.includes(selected.agent)?[selected.agent,...mentioned]:mentioned;
    if(all.length>1)return {error:ERROR_MANY};
    if(all.length===0)return {error:unknown.length?ERROR_UNKNOWN:ERROR_MENTION};
    agent=all[0];
  }
  if(!agents.includes(agent))return {error:ERROR_UNKNOWN};
  const handle=handleOf(names,agent);
  const leading=body.trimStart().match(/^@([\p{L}\p{N}_-]{1,24})(?:\s+|$)/iu);
  const text=(leading&&leading[1].toLowerCase()===handle?body.trimStart().slice(leading[0].length):body).trim();
  if(!text||new TextEncoder().encode(text).length>4000)return {error:ERROR_LENGTH};
  const explicit=prefix&&selected?.agent===agent?selected.id:undefined;
  const model=explicit??defaults[agent];
  const effort=explicit?(selected?.effort??(model===defaults[agent]?defaultEfforts[agent]:undefined)):defaultEfforts[agent];
  return {agent,model,effort,text};
}

/**
 * Pieces of a text for highlighting, using the same mention rule as `parseChat`:
 * - "mention": the agent the message goes to (the first agent mentioned, or `initial` when it was already chosen).
 * - "invalid": an @word that names no agent of the department, or a second, different agent (only one is allowed).
 * - "ref": a #reference to a file or folder (`#resources/brief.md` or `#"ruta con espacios"`), valid or still being checked.
 * - "refMissing": a #reference that does not exist in the department (options.refs says so).
 * In a private chat (`fixedAgent`) only mentions of that agent are highlighted; other @words are plain text, as they are sent.
 */
export type Segment={text:string;kind:"plain"|"mention"|"invalid"|"ref"|"refMissing";agent?:AgentId;ref?:string};
const TOKEN=/(^|\s)(?:@([\p{L}\p{N}_-]{1,24})(?=$|[\s.,;:!?¡¿)\]}"'])|#"([^"\n]{1,300})"|#([^\s#@"]{0,299}[^\s#@".,;:!?¡¿)\]}']))/giu;
export type RefState="valid"|"missing"|"pending";
export function tokenize(text:string,agents:AgentId[],names:Record<AgentId,string>,options:{initial?:AgentId;fixedAgent?:AgentId;refs?:(ref:string)=>RefState}={}):Segment[]{
  const segments:Segment[]=[];let last=0;let target=options.fixedAgent??options.initial;
  const push=(piece:string,kind:Segment["kind"],agent?:AgentId)=>{if(!piece)return;const prev=segments[segments.length-1];if(kind==="plain"&&prev?.kind==="plain")prev.text+=piece;else segments.push(agent?{text:piece,kind,agent}:{text:piece,kind})};
  const quoted=quotedRanges(text);
  for(const match of text.matchAll(TOKEN)){
    const start=match.index!+match[1].length;
    if(inQuote(quoted,start))continue;
    const token=match[0].slice(match[1].length);
    let kind:Segment["kind"]="ref";let agent:AgentId|undefined;
    const ref=match[3]??match[4];
    if(ref!==undefined){if(options.refs?.(ref)==="missing")kind="refMissing";push(text.slice(last,start),"plain");segments.push({text:token,kind,ref});last=start+token.length;continue}
    if(match[2]!==undefined){
      agent=agents.find(id=>handleOf(names,id)===match[2].toLowerCase());
      if(options.fixedAgent){kind=agent===options.fixedAgent?"mention":"plain";if(kind==="plain")agent=undefined}
      else if(!agent)kind="invalid";
      else if(!target){target=agent;kind="mention"}
      else kind=agent===target?"mention":"invalid";
    }
    push(text.slice(last,start),"plain");push(token,kind,kind==="mention"?agent:undefined);last=start+token.length;
  }
  push(text.slice(last),"plain");
  return segments;
}

/**
 * A markdown quote of a message, with who said it ("Jean dijo:"), ready to put in the composer.
 * The author is written without "@" and every quoted line starts with ">", so nothing in it counts as a mention.
 */
export function buildQuote(text:string,attribution:string):string{
  const body=text.replace(/\r\n?/g,"\n").trim().split("\n").map(line=>line?`> ${line}`:">").join("\n");
  return `> ${attribution.replace(/@/g,"")}\n${body}\n`;
}
/** A quote waiting above the composer: who said it ("Jean"), the attribution line ("Jean dijo:") and the quoted text. */
export type Quote={author:string;attribution:string;text:string};
/** Longest quoted text that travels with a message, in characters, so the user's own words still fit in the 4000-byte limit. */
export const MAX_QUOTE_CHARS=1500;

/**
 * The text sent and stored: the quote as a markdown block ("> Jean dijo:" + "> …" lines), a blank line, then what the user wrote.
 * Only the user's own text goes through the mention parser, so a quote never adds or changes the recipient.
 */
export function withQuote(quote:Quote|null,text:string):string{
  if(!quote)return text;
  const quoted=Array.from(quote.text.trim());
  const short=quoted.length>MAX_QUOTE_CHARS?quoted.slice(0,MAX_QUOTE_CHARS).join("").trimEnd()+"…":quote.text.trim();
  return `${buildQuote(short,quote.attribution)}\n${text}`;
}

/** Splits a stored message into its leading quote (if any) and the user's text. Works for older messages typed as "> …" too. */
export function splitQuote(text:string):{attribution:string|null;quoted:string;body:string}|null{
  const lines=text.split("\n");let n=0;
  while(n<lines.length&&/^\s*>/.test(lines[n]))n++;
  if(n===0)return null;
  const strip=(line:string)=>line.replace(/^\s*> ?/,"");
  const quoted=lines.slice(0,n).map(strip);
  const attribution=n>1&&/:\s*$/.test(quoted[0])?quoted.shift()!:null;
  return {attribution,quoted:quoted.join("\n").trim(),body:lines.slice(n).join("\n").replace(/^\s*\n/,"").trim()};
}

/**
 * "#" references to files and folders of the department. A reference is a path relative to the department roots,
 * written `#resources/brief.md`, or `#"resources/mi archivo.md"` when it has spaces or ends in punctuation.
 * The same TOKEN rule is used to highlight, to send and to show chips, so what is coloured is what travels.
 */
export const MAX_REFERENCES=10;
export const ERROR_REFS_MANY=`Puedes referenciar como máximo ${MAX_REFERENCES} archivos o carpetas por mensaje.`;
/** Distinct references in the text (case-insensitive, in order), leaving quoted lines out like mentions. */
export function findReferences(text:string):string[]{
  const found:string[]=[];const quoted=quotedRanges(text);
  for(const match of text.matchAll(TOKEN)){
    const ref=match[3]??match[4];
    if(ref===undefined||inQuote(quoted,match.index!+match[1].length))continue;
    const clean=ref.trim();
    if(clean&&!found.some(x=>x.toLowerCase()===clean.toLowerCase()))found.push(clean);
  }
  return found;
}
/** True when a reference must be written between quotes so the tokenizer reads it back whole. */
export const needsQuotes=(ref:string)=>/[\s#@]/.test(ref)||/[.,;:!?¡¿)\]}']$/.test(ref);
export function formatReference(ref:string):string{return needsQuotes(ref)?`#"${ref}"`:`#${ref}`}
/** The "#partial" being typed before the caret (after a blank or at the start), also inside an open `#"…`. */
export function referenceAtCaret(draft:string,caret:number):{start:number;query:string;quoted:boolean}|null{
  const before=draft.slice(0,caret);
  if(inQuote(quotedRanges(draft),Math.max(0,before.lastIndexOf("#"))))return null;
  const quoted=before.match(/(^|\s)#"([^"\n]*)$/);
  if(quoted)return {start:caret-quoted[2].length-2,query:quoted[2],quoted:true};
  const plain=before.match(/(^|\s)#([^\s#@"]*)$/);
  if(plain)return {start:caret-plain[2].length-1,query:plain[2],quoted:false};
  return null;
}
/**
 * Replaces the "#partial" before the caret with the chosen reference.
 * open=true enters a folder: the text becomes `#carpeta/` (still being typed) so its content is listed next.
 */
export function insertReference(draft:string,caret:number,ref:string,open=false):{draft:string;caret:number}{
  const at=referenceAtCaret(draft,caret);
  const start=at?at.start:caret;
  let end=caret;
  if(at?.quoted&&draft[end]==='"')end++;
  const before=draft.slice(0,start);
  const glue=before&&!/\s$/.test(before)?" ":"";
  const inserted=open?(needsQuotes(`${ref}/`)||at?.quoted?`${glue}#"${ref}/`:`${glue}#${ref}/`):`${glue}${formatReference(ref)} `;
  const rest=open?draft.slice(end):draft.slice(end).replace(/^\s+/,"");
  return {draft:before+inserted+rest,caret:before.length+inserted.length};
}
