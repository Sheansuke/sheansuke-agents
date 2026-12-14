import {useCallback,useEffect,useRef,useState} from "react";
import type {Provider,UsageWindow} from "../../../web/types";
import {providerUsage} from "../../../web/transport";

/**
 * What the app knows about one provider's plan limits. `windows` is the last successful reading (kept while a new one
 * loads or fails, so a failed check never turns known limits into "nothing"); `okAt` is when it was read and `checkedAt`
 * the latest attempt; `error` says the latest attempt failed.
 */
export type UsageSnapshot={windows:UsageWindow[];loading:boolean;checkedAt:number|null;okAt:number|null;error:boolean};
/** How often the limits of the providers in use are read again. */
export const USAGE_REFRESH_MINUTES=5;
/** A reading this recent is reused when more consumers (the office, the dashboard) ask for the same provider. */
const FRESH_MS=60*1000;
const EMPTY:UsageSnapshot={windows:[],loading:false,checkedAt:null,okAt:null,error:false};

/**
 * The single owner of provider plan-limit readings. The office indicators and the dashboard read the same snapshots, so
 * they cannot disagree and a provider is never asked twice at once: `agents` are the providers to keep up to date.
 */
export function useProviderUsage(agents:Provider[]){
  const [usage,setUsage]=useState<Partial<Record<Provider,UsageSnapshot>>>({});
  const latest=useRef<Partial<Record<Provider,UsageSnapshot>>>({});
  const pending=useRef(new Set<Provider>());
  const mounted=useRef(false);
  const agentKey=agents.join(",");
  const commit=useCallback((agent:Provider,change:(previous:UsageSnapshot)=>UsageSnapshot)=>{
    const next=change(latest.current[agent]??EMPTY);
    latest.current={...latest.current,[agent]:next};
    if(mounted.current)setUsage(latest.current);
  },[]);
  const refreshUsage=useCallback(async (agent:Provider)=>{
    if(pending.current.has(agent))return;
    pending.current.add(agent);
    commit(agent,previous=>({...previous,loading:true}));
    try {
      const windows=await providerUsage(agent);
      const now=Date.now();
      commit(agent,()=>({windows,loading:false,checkedAt:now,okAt:now,error:false}));
    } catch {
      commit(agent,previous=>({...previous,loading:false,checkedAt:Date.now(),error:true}));
    } finally { pending.current.delete(agent); }
  },[commit]);
  useEffect(()=>{mounted.current=true;return()=>{mounted.current=false}},[]);
  useEffect(()=>{
    const active=agentKey ? agentKey.split(",") as Provider[] : [];
    // A provider just added to the list (the dashboard opened) is read only when its last reading is not recent.
    active.forEach(agent=>{const checked=latest.current[agent]?.checkedAt;if(checked===null||checked===undefined||Date.now()-checked>FRESH_MS)void refreshUsage(agent)});
    const timer=window.setInterval(()=>active.forEach(agent=>void refreshUsage(agent)),USAGE_REFRESH_MINUTES*60*1000);
    return()=>window.clearInterval(timer);
  },[agentKey,refreshUsage]);
  return {usage,refreshUsage};
}
