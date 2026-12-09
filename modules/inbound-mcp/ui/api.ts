import {invoke,isTauri} from "@tauri-apps/api/core";
import type {InboundScope,InboundItem,InboundMode,InboundOverview,InboundSecret} from "./types";
import type {Language} from "../../../web/types";

/** Engine calls for the inbound coordinator MCP. Errors carry an "inbound.*" code (or the planning's "plan.*" code). Same actions in both transports. */
async function action<T>(name:string,body:object={}):Promise<T>{
  if(isTauri())return invoke<T>("inbound_mcp",{action:name,body}).catch(e=>{throw Error(String(e))});
  const r=await fetch("/api/inbound/"+encodeURIComponent(name),{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(body)});
  if(!r.ok)throw Error((await r.text()).trim()||"inbound.io");
  return r.json();
}
export async function inboundOverview():Promise<InboundOverview>{
  if(isTauri())return invoke<InboundOverview>("inbound_mcp",{action:"overview",body:{}}).catch(e=>{throw Error(String(e))});
  const r=await fetch("/api/inbound");if(!r.ok)throw Error((await r.text()).trim()||"inbound.io");return r.json();
}
export const setInboundEnabled=(enabled:boolean)=>action<InboundOverview>("setEnabled",{enabled});
export const setInboundPort=(port:number)=>action<InboundOverview>("setPort",{port});
export const createInboundToken=(scope:InboundScope,departmentId:string,name:string)=>action<InboundSecret>("createToken",scope==="all"?{scope,name}:{scope,departmentId,name});
export const rotateInboundToken=(tokenId:string)=>action<InboundSecret>("rotateToken",{tokenId});
export const testInbound=()=>action<{listening:boolean;ms:number}>("test");
export const revokeInboundToken=(tokenId:string)=>action<InboundOverview>("revokeToken",{tokenId});
export const inboundItems=(departmentId:string)=>action<{items:InboundItem[]}>("inbox",{departmentId}).then(r=>r.items);
export const acceptInboundItem=(itemId:string,mode:InboundMode,language:Language)=>action<{item:InboundItem}>("accept",{itemId,mode,language});
export const rejectInboundItem=(itemId:string)=>action<{item:InboundItem}>("reject",{itemId});
