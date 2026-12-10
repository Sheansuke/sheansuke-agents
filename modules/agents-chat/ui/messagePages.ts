/** Paged chat history: only the newest messages of a chat are loaded, older ones on demand. Pure helpers, so the merge rules are testable. */
export type PagedMessage={thread:string;role:string;text:string;/** The engine's cursor for this message; local messages that were not reloaded yet have none. */seq?:number;usage?:unknown;elapsedMs?:number;/** Run details: the engine's copy wins, else the one received with the reply in this session. */run?:unknown};
export type Page<T>={messages:T[];hasMore:boolean};
/** Most messages the engine returns per request. */
export const FETCH_ALL_PAGE=500;

export const oldestSeq=<T extends PagedMessage>(list:T[],conversation:string):number|undefined=>{
  let oldest:number|undefined;
  for(const m of list)if(m.thread===conversation&&m.seq!==undefined&&(oldest===undefined||m.seq<oldest))oldest=m.seq;
  return oldest;
};

/**
 * Merges the engine's newest page of a chat into what is loaded (a poll, or a reload after a flow wrote messages):
 * older pages already loaded are kept, messages that are in the page replace their copies (keeping the usage and timing of
 * replies shown in this session), and loaded messages the engine no longer has (an agent was deleted) disappear.
 * `added` counts page messages that were not loaded before. If so many arrived that the page no longer reaches the loaded
 * range, the older part is dropped (it would leave a hole) and can be loaded again with the cursor.
 */
export function mergeNewest<T extends PagedMessage>(current:T[],conversation:string,page:Page<T>,knownHasMore:boolean|undefined):{messages:T[];added:number;hasMore:boolean}{
  const others=current.filter(m=>m.thread!==conversation),mine=current.filter(m=>m.thread===conversation);
  const first=page.messages[0]?.seq;
  const pageStart=page.hasMore&&first!==undefined?first:-Infinity;
  const loadedSeqs=mine.map(m=>m.seq).filter((n):n is number=>n!==undefined);
  const reaches=loadedSeqs.length===0||loadedSeqs.some(n=>n>=pageStart);
  const older=reaches?mine.filter(m=>m.seq!==undefined&&m.seq<pageStart):[];
  const bySeq=new Map<number,T>(),spare:T[]=[];
  for(const m of mine){if(m.seq!==undefined)bySeq.set(m.seq,m);else spare.push(m)}
  let added=0;
  const fresh=page.messages.map(m=>{
    const same=m.seq!==undefined?bySeq.get(m.seq):undefined;
    const index=same?-1:spare.findIndex(l=>l.role===m.role&&l.text===m.text);
    const old=same??(index>=0?spare.splice(index,1)[0]:undefined);
    if(!old){added++;return m}
    const run=m.run??old.run;
    return old.usage!==undefined||old.elapsedMs!==undefined||run!==undefined?{...m,usage:old.usage,elapsedMs:old.elapsedMs,...(run!==undefined?{run}:{})}:m;
  });
  const hasMore=reaches&&older.length>0?(knownHasMore??page.hasMore):page.hasMore;
  return {messages:[...others,...older,...fresh],added,hasMore};
}

/** Puts a page older than everything loaded in front of the chat's messages (without repeating any). */
export function prependOlder<T extends PagedMessage>(current:T[],conversation:string,page:Page<T>):{messages:T[];added:number}{
  const have=new Set(current.filter(m=>m.thread===conversation&&m.seq!==undefined).map(m=>m.seq));
  const older=page.messages.filter(m=>m.seq===undefined||!have.has(m.seq));
  if(older.length===0)return {messages:current,added:0};
  const at=current.findIndex(m=>m.thread===conversation);
  const insertAt=at<0?current.length:at;
  return {messages:[...current.slice(0,insertAt),...older,...current.slice(insertAt)],added:older.length};
}

/** Every message of a chat, oldest first, read page by page (copy / download the whole chat). Stops when the engine says there are no older ones. */
export async function fetchWholeChat<T extends PagedMessage>(fetchPage:(before:number|undefined,limit:number)=>Promise<Page<T>>):Promise<T[]>{
  let all:T[]=[],before:number|undefined;
  for(;;){
    const page=await fetchPage(before,FETCH_ALL_PAGE);
    all=[...page.messages,...all];
    const next=page.messages[0]?.seq;
    if(!page.hasMore)return all;
    // A page that does not move the cursor would loop for ever; the engine never sends one, but fail loudly if it does.
    if(next===undefined||(before!==undefined&&next>=before))throw new Error("history.cursor");
    before=next;
  }
}
