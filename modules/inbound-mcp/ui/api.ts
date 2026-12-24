import {invoke,isTauri} from "@tauri-apps/api/core";
import type {InboundConfig,InboundCreated,InboundLimits,InboundScope,InboundItem,InboundMode,InboundOverview,InboundProposal,InboundSecret} from "./types";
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
export const createInboundToken=(scope:InboundScope,departmentId:string,name:string,access?:{config:InboundConfig}&Partial<InboundLimits>)=>action<InboundSecret>("createToken",{...(scope==="all"?{scope,name}:{scope,departmentId,name}),...(access??{})});
export const setInboundTokenConfig=(tokenId:string,config:InboundConfig,limits:InboundLimits)=>action<InboundOverview>("setTokenConfig",{tokenId,config,...limits});
export const setInboundTokenAuto=(tokenId:string,enabled:boolean,mode:InboundMode,language:Language)=>action<InboundOverview>("setTokenAuto",{tokenId,enabled,mode,language});
export const setInboundTokenBacklog=(tokenId:string,level:string,mode:InboundMode,language:Language)=>action<InboundOverview>("setTokenBacklog",{tokenId,level,mode,language});
export const inboundProposals=(departmentId:string)=>action<{proposals:InboundProposal[];created:InboundCreated[];folders:string[];autoIds?:string[]}>("proposals",{departmentId});
export const applyInboundProposal=(proposalId:string,reviewHash?:string,noticesAck?:string)=>action<{proposal:InboundProposal}>("applyProposal",{proposalId,...(reviewHash?{reviewHash}:{}),...(noticesAck?{noticesAck}:{})});
export const rejectInboundProposal=(proposalId:string)=>action<{proposal:InboundProposal}>("rejectProposal",{proposalId});
export const rotateInboundToken=(tokenId:string)=>action<InboundSecret>("rotateToken",{tokenId});
export type InboundCheck={result:"ok"|"unauthorized"|"stopped"|"refused"|"badAnswer"|"unreachable";tools?:number};
/** Without a token: does anything listen on the port. With the token just created or rotated: also initialize + tools/list, like a client. The token is not stored or logged. */
export const testInbound=(token?:string)=>action<{listening:boolean;ms:number;port:number;check?:InboundCheck}>("test",token?{token}:{});
export const revokeInboundToken=(tokenId:string)=>action<InboundOverview>("revokeToken",{tokenId});
export const inboundItems=(departmentId:string)=>action<{items:InboundItem[];autoIds?:string[]}>("inbox",{departmentId});
export const acceptInboundItem=(itemId:string,mode:InboundMode,language:Language)=>action<{item:InboundItem}>("accept",{itemId,mode,language});
export const rejectInboundItem=(itemId:string)=>action<{item:InboundItem}>("reject",{itemId});
