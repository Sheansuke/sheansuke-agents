import {invoke,isTauri} from "@tauri-apps/api/core";
import type {McpImportItem,McpOverview,McpRevealed,McpServerInput,McpTestResult} from "./types";

/** Engine calls for the app's MCP servers (phase C.3). Errors carry an "mcp.*" code. Same actions in both transports. */
async function action<T>(name:string,body:object):Promise<T>{
  if(isTauri())return invoke("app_mcp",{action:name,body});
  const r=await fetch("/api/mcp/"+encodeURIComponent(name),{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(body)});
  if(!r.ok)throw Error((await r.text()).trim()||"mcp.io");
  return r.json();
}
export async function mcpOverview():Promise<McpOverview>{
  if(isTauri())return invoke("app_mcp",{action:"overview",body:{}});
  const r=await fetch("/api/mcp");if(!r.ok)throw Error((await r.text()).trim()||"mcp.io");return r.json();
}
export const createMcpServer=(server:McpServerInput)=>action<McpOverview>("create",{server});
export const updateMcpServer=(id:string,server:McpServerInput)=>action<McpOverview>("update",{id,server});
export const deleteMcpServer=(id:string)=>action<McpOverview>("delete",{id});
export const setMcpServerEnabled=(id:string,enabled:boolean)=>action<McpOverview>("enabled",{id,enabled});
export const setMcpAllowAgents=(allowAgents:boolean)=>action<McpOverview>("settings",{allowAgents});
/** Secret values of a server, only for the edit form ("Show"). */
export const revealMcpSecrets=(id:string)=>action<McpRevealed>("reveal",{id});
/** Starts the server with a time limit and lists its tools, without keeping it running. */
export const testMcpServer=(id:string)=>action<McpTestResult>("test",{id});
/** Parses pasted "mcpServers" JSON. Nothing runs or is saved. */
export const previewMcpImport=(text:string)=>action<McpImportItem[]>("importPreview",{text});
export const importMcpServers=(text:string,names:string[])=>action<McpOverview>("import",{text,names});
