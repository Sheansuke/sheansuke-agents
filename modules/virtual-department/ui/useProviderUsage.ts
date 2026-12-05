import {useCallback,useEffect,useRef,useState} from "react";
import type {Provider,UsageWindow} from "../../../web/types";
import {providerUsage} from "../../../web/transport";

type Snapshot={windows:UsageWindow[];loading:boolean;checkedAt:number|null};
export function useProviderUsage(agents:Provider[]){
  const [usage,setUsage]=useState<Partial<Record<Provider,Snapshot>>>({});
  const pending=useRef(new Set<Provider>());
  const mounted=useRef(false);
  const agentKey=agents.join(",");
  const refreshUsage=useCallback(async (agent:Provider)=>{
    if(pending.current.has(agent))return;
    pending.current.add(agent);
    setUsage(current=>({...current,[agent]:{windows:[],loading:true,checkedAt:null}}));
    try {
      const windows=await providerUsage(agent);
      if(mounted.current)setUsage(current=>({...current,[agent]:{windows,loading:false,checkedAt:Date.now()}}));
    } catch {
      if(mounted.current)setUsage(current=>({...current,[agent]:{windows:[],loading:false,checkedAt:Date.now()}}));
    } finally { pending.current.delete(agent); }
  },[]);
  useEffect(()=>{mounted.current=true;return()=>{mounted.current=false}},[]);
  useEffect(()=>{
    const active=agentKey ? agentKey.split(",") as Provider[] : [];
    const refresh=()=>active.forEach(agent=>void refreshUsage(agent));
    refresh();const timer=window.setInterval(refresh,5*60*1000);
    return()=>window.clearInterval(timer);
  },[agentKey,refreshUsage]);
  return {usage,refreshUsage};
}
