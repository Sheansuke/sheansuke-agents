import {invoke,isTauri} from "@tauri-apps/api/core";
import type {FileActivityEntry,FileApproval} from "./types";

/** Engine calls for the agents' file tools (phase C.1). Errors carry a "files.*" code. */
const headers={"Content-Type":"application/json","X-Sheansuke-UI":"v1"};
const department=(id:string)=>"/api/departments/"+encodeURIComponent(id);
async function fail(r:Response):Promise<Error>{return Error((await r.text()).trim()||"files.io")}

/** Operations the department's agents are waiting for the user to approve. */
export async function fileApprovals(departmentId:string):Promise<FileApproval[]>{
  if(isTauri())return invoke("file_approvals",{departmentId});
  const r=await fetch(department(departmentId)+"/file-approvals");if(!r.ok)throw await fail(r);return r.json();
}
export async function decideFileApproval(id:string,approve:boolean):Promise<void>{
  if(isTauri())return invoke("decide_file_approval",{id,approve});
  const r=await fetch("/api/file-approvals/"+encodeURIComponent(id),{method:"POST",headers,body:JSON.stringify({approve})});if(!r.ok)throw await fail(r);
}
export async function decideCommandApproval(id:string,decision:"approve"|"remember"|"project"|"department"|"reject"):Promise<void>{
  if(isTauri())return invoke("decide_command_approval",{id,decision});
  const r=await fetch("/api/command-approvals/"+encodeURIComponent(id),{method:"POST",headers,body:JSON.stringify({decision})});if(!r.ok)throw await fail(r);
}
/** The department's file activity, newest first; agent filters it to one agent. */
export async function fileActivity(departmentId:string,agent?:string):Promise<FileActivityEntry[]>{
  if(isTauri())return invoke("file_activity",{departmentId,agent:agent??null});
  const r=await fetch(department(departmentId)+"/file-activity"+(agent?"?agent="+encodeURIComponent(agent):""));if(!r.ok)throw await fail(r);return r.json();
}
/** Puts back what an entry sent to the trash (a deleted item or a previous version). */
export async function restoreFile(departmentId:string,entryId:string):Promise<FileActivityEntry>{
  if(isTauri())return invoke("restore_file",{departmentId,entryId});
  const r=await fetch(department(departmentId)+"/file-activity/"+encodeURIComponent(entryId)+"/restore",{method:"POST",headers,body:"{}"});if(!r.ok)throw await fail(r);return r.json();
}
