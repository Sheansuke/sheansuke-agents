import {invoke,isTauri} from "@tauri-apps/api/core";

/** Engine calls of the file explorer sidebar. Errors carry an "explorer.*" code (see FileExplorer.tsx). */
export type ExplorerNode={ref:string;name:string;kind:"file"|"dir";origin:string;path:string;size:number|null;modified:number|null;ignored:boolean;sensitive:boolean;root:boolean};
export type ExplorerListing={reference:string;entries:ExplorerNode[];truncated:boolean};
export type ExplorerPreview={ref:string;name:string;size:number;kind:"text"|"binary"|"tooBig"|"sensitive";text:string;truncated:boolean};
export type EditorId="code"|"cursor"|"antigravity";
export type EditorInfo={id:EditorId;name:string};
export type OpenTarget="explorer"|EditorId;

const headers={"Content-Type":"application/json","X-Sheansuke-UI":"v1"};
const base=(id:string)=>"/api/departments/"+encodeURIComponent(id)+"/explorer";
async function fail(r:Response):Promise<Error>{return Error((await r.text()).trim()||"explorer.openFailed")}

/** One folder of the tree; "" is the top (department folder entries + assigned folders). */
export async function explorerList(departmentId:string,path:string):Promise<ExplorerListing>{
  if(isTauri())return invoke("explorer_list",{departmentId,path});
  const r=await fetch(base(departmentId)+"?path="+encodeURIComponent(path));if(!r.ok)throw await fail(r);return r.json();
}
export async function explorerPreview(departmentId:string,path:string):Promise<ExplorerPreview>{
  if(isTauri())return invoke("explorer_preview",{departmentId,path});
  const r=await fetch(base(departmentId)+"/preview?path="+encodeURIComponent(path));if(!r.ok)throw await fail(r);return r.json();
}
/** Opens a tree entry ("" = the department folder) in the system file explorer or an editor. */
export async function explorerOpen(departmentId:string,path:string,target:OpenTarget):Promise<void>{
  if(isTauri())return invoke("explorer_open",{departmentId,path,target});
  const r=await fetch(base(departmentId)+"/open",{method:"POST",headers,body:JSON.stringify({path,target})});if(!r.ok)throw await fail(r);
}
/** Editors installed on this computer. */
export async function explorerEditors():Promise<EditorInfo[]>{
  if(isTauri())return invoke("explorer_editors");
  const r=await fetch("/api/explorer/editors");if(!r.ok)throw await fail(r);return r.json();
}
/** Moves a file or folder of the tree to the app's trash (never permanent); the log entry can be restored. Errors: "explorer.*" or "files.*" codes. */
export async function explorerDelete(departmentId:string,path:string):Promise<{deleted:boolean;entryId:string}>{
  if(isTauri())return invoke("explorer_delete",{departmentId,path});
  const r=await fetch(base(departmentId)+"/delete",{method:"POST",headers,body:JSON.stringify({path})});if(!r.ok)throw await fail(r);return r.json();
}
