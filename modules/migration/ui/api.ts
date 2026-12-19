import {invoke,isTauri} from "@tauri-apps/api/core";
import type {MigrationPreview} from "./types";

/** Engine calls for migration previews (same transport as the inbound MCP actions). Errors carry an "inbound.*" code. */
async function action<T>(name:string,body:object={}):Promise<T>{
  if(isTauri())return invoke<T>("inbound_mcp",{action:name,body}).catch(e=>{throw Error(String(e))});
  const r=await fetch("/api/inbound/"+encodeURIComponent(name),{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(body)});
  if(!r.ok)throw Error((await r.text()).trim()||"inbound.io");
  return r.json();
}
export const migrationPreviews=()=>action<{previews:MigrationPreview[]}>("migrationPreviews");
export const dismissMigrationPreview=(previewId:string)=>action<{ok:boolean}>("migrationPreviewDismiss",{previewId});
