import type {FileActivityEntry} from "../../agent-files/ui/types";

/** A file or folder an agent changed recently. */
export type Change={agent:string;time:number};
/** Marks last this long after the agent's change. */
export const RECENT_MS=24*60*60*1000;

/** Same text for the same path whatever the separators, case (Windows) or `\\?\` prefix. */
export function normalizePath(path:string):string{
  return path.replace(/^\\\\\?\\/,"").replace(/\\/g,"/").replace(/\/+$/,"").toLowerCase();
}

/** Paths agents wrote, edited, created or moved to within RECENT_MS (newest change wins). Reads, restores done by the user, rejected and failed operations do not count. */
export function recentChanges(entries:FileActivityEntry[],now:number):Map<string,Change>{
  const out=new Map<string,Change>();
  for(const e of entries){
    if(e.agentId==="user"||e.outcome!=="done"||now-e.time>RECENT_MS)continue;
    const path=e.op==="write"||e.op==="edit"||e.op==="createFolder"?e.path:e.op==="move"?e.to:undefined;
    if(!path)continue;
    const key=normalizePath(path);
    const known=out.get(key);
    if(!known||known.time<e.time)out.set(key,{agent:e.agentName,time:e.time});
  }
  return out;
}

/** The change for a file, or for a folder that contains changed files (newest inside). */
export function changeFor(changes:Map<string,Change>,path:string,isDir:boolean):Change|undefined{
  const key=normalizePath(path);
  const own=changes.get(key);
  if(!isDir)return own;
  let best=own;
  const prefix=key+"/";
  for(const [k,c] of changes)if(k.startsWith(prefix)&&(!best||c.time>best.time))best=c;
  return best;
}
