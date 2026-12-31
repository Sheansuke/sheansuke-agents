import {invoke, isTauri} from "@tauri-apps/api/core";
import type {RunRecord} from "../modules/run-details";
import type {Run,AgentId,Provider,DepartmentAgent,DepartmentInfo,DepartmentFolder,AddedDepartmentFolder,ChatMode,ChatTurn,ModelChoice,AgentModels,Language,ChatReply,UsageWindow,Runtime} from "./types";
import {isProvider} from "./types";
import {webTokenQuery} from "./session";
const endpoint="/api/runs";
export async function list():Promise<Run[]> {
  if(isTauri()) return invoke("list_runs");
  const r=await fetch(endpoint); if(!r.ok) throw Error("No pude leer el historial."); return r.json();
}
/** Runs of the old Codex -> Claude pipeline are read only since phase D.1 (ordered flows: modules/agent-flow). */
export function watch(id:string, update:(run:Run)=>void, report:(message:string)=>void):()=>void {
  if(isTauri()) {
    let stopped=false;
    const poll=async()=>{try{const found=(await list()).find(r=>r.id===id);if(found&&!stopped)update(found)}catch(e){if(!stopped)report(String(e))}};
    void poll(); const timer=setInterval(()=>void poll(),500); return ()=>{stopped=true;clearInterval(timer)};
  }
  const s=new EventSource(endpoint+"/"+encodeURIComponent(id)+"/events"+webTokenQuery());
  s.onmessage=e=>update(JSON.parse(e.data) as Run); return ()=>s.close();
}

/** references: "#" references of the last message; the engine resolves them inside the agent's department and attaches them. */
export async function chat(agent:AgentId, mode:ChatMode, turns:ChatTurn[], model:string|undefined, effort:string|undefined, language:Language, references:string[]=[], conversation?:string):Promise<ChatReply>{
  // conversation: the chat the message was saved in; Codex agents continue their session of that chat.
  const body={agent,mode,turns,model,effort,language,references,conversation};
  if(isTauri()) return invoke("chat_agent",{body});
  const r=await fetch("/api/chat",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(body)});
  if(!r.ok)throw new Error(await r.text());
  return (await r.json()).reply;
}

/** What happened to a message sent while the agent was answering: "steered" went into the running turn (and is saved),
 *  "unsupported" and "idle" mean it must wait for a turn of its own ("saved": the engine already stored it). */
export type SteerReply={status:"steered"|"unsupported"|"idle";saved:boolean};
export async function steerChat(conversation:string,agent:AgentId,message:StoredChatMessage):Promise<SteerReply>{
  const body={conversation,agent,message};
  if(isTauri()) return invoke<SteerReply>("chat_steer",{body}).catch(e=>{throw Error(String(e))});
  const r=await fetch("/api/chat/steer",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(body)});
  if(!r.ok)throw new Error(await r.text());
  return r.json();
}
/** Stops the answer being written in this chat; false when none was running any more. */
export async function stopChat(conversation:string,agent:AgentId):Promise<boolean>{
  const body={conversation,agent};
  if(isTauri()) return (await invoke<{stopped:boolean}>("chat_stop",{body}).catch(e=>{throw Error(String(e))})).stopped;
  const r=await fetch("/api/chat/stop",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(body)});
  if(!r.ok)throw new Error(await r.text());
  return (await r.json()).stopped;
}

/** Local Ollama models: the installed ones, or `error` (`ollama.notRunning`…) saying why there are none. */
export type OllamaModels={models:{id:string;label:string;size?:number}[];error:string|null;platforms:Provider[];enabled:boolean;platform:Provider};
export async function ollamaModels():Promise<OllamaModels>{
  if(isTauri())return invoke("ollama_models");
  const r=await fetch("/api/ollama/models");if(!r.ok)throw new Error(await r.text());return r.json();
}
/** Whether one installed Ollama model can call tools (`tools` is null, with an error code, when Ollama cannot say). */
export type OllamaModelTools={tools:boolean|null;error:string|null};
export async function ollamaModelTools(model:string):Promise<OllamaModelTools>{
  if(isTauri())return invoke("ollama_model_tools",{model});
  const r=await fetch(`/api/ollama/tools?model=${encodeURIComponent(model)}`);if(!r.ok)throw new Error(await r.text());return r.json();
}
/** Settings > Providers > Ollama: offer local models in the agent forms, and the platform new local agents start with. */
export async function saveOllamaSettings(enabled:boolean,platform:Provider):Promise<void>{
  if(isTauri())return invoke("set_ollama_settings",{enabled,platform});
  const r=await fetch("/api/ollama/settings",{method:"PUT",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify({enabled,platform})});if(!r.ok)throw new Error(await r.text());
}
export async function models(agent:Provider):Promise<ModelChoice[]>{
  if(isTauri()) return invoke("models_for_agent",{agent});
  const r=await fetch(`/api/models/${agent}`);if(!r.ok)throw new Error(await r.text());return r.json();
}

export async function providerUsage(agent:Provider):Promise<UsageWindow[]> {
  if(isTauri()) return invoke("usage_for_agent",{agent});
  const r=await fetch(`/api/usage/${agent}`,{method:"POST",headers:{"X-Sheansuke-UI":"v1"}});
  if(!r.ok)throw new Error("Usage unavailable");return r.json();
}

export type StoredChatMessage={agent:AgentId;agentName:string;thread:string;mode:ChatMode;role:"user"|"assistant";text:string;model?:string;effort?:string;
  /** The agent turn that wrote this reply (set from the reply received), so its file changes can be undone from the message. */
  turnId?:string;
  /** Set by the engine on ordered-flow messages (phase D.1); never sent by the UI. */
  flowId?:string;flowStep?:number;
  /** A message the user sent while the agent was answering, delivered into that same turn (private chats). */
  steer?:boolean;
  /** When the engine saved it (UTC "YYYY-MM-DD HH:MM:SS"); ignored when the UI saves a message. */
  createdAt?:string;
  /** The message's position in its chat's history (the engine's cursor); set when read, never sent. */
  seq?:number;
  /** Run details of an agent reply (its own or its flow step's); set by the engine when read, never sent. */
  run?:RunRecord};
/** One page of a chat's history: oldest message first, `hasMore` when older messages exist before the first one. */
export type MessagePage={messages:StoredChatMessage[];hasMore:boolean};
/** Renames a chat (1-80 characters); throws "conversation.invalidTitle" / "conversation.notFound". */
export async function renameConversation(id:string,title:string):Promise<Conversation> {
  if(isTauri())return invoke<Conversation>("rename_chat_conversation",{id,title}).catch(e=>{throw Error(String(e))});
  const r=await fetch("/api/chat/conversations/"+encodeURIComponent(id),{method:"PUT",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify({title})});
  if(!r.ok)throw Error((await r.text()).trim()||"conversation.renameFailed");return r.json();
}
/** The newest messages of a chat (or the ones before the cursor `before`, a `seq` from an earlier page). Throws "conversation.notFound" for a chat that is gone. */
export async function chatMessages(conversation:string,before?:number,limit?:number):Promise<MessagePage> {
  if(isTauri()) return invoke<MessagePage>("chat_messages",{conversation,before:before??null,limit:limit??null}).catch(e=>{throw Error(String(e))});
  const query=new URLSearchParams({conversation});if(before!==undefined)query.set("before",String(before));if(limit!==undefined)query.set("limit",String(limit));
  const r=await fetch("/api/chat/messages?"+query);
  if(!r.ok)throw Error(r.status===404?"conversation.notFound":"No se pudo recuperar el historial.");return r.json();
}
export async function saveChatMessage(body:StoredChatMessage):Promise<void> {
  if(isTauri()) return invoke("save_chat_message",{body});
  const r=await fetch("/api/chat/history",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(body)});
  if(!r.ok)throw Error("No se pudo guardar el mensaje.");
}

export type Conversation={id:string;kind:"general"|"private";agent_id:AgentId|null;title:string;/** UTC "YYYY-MM-DD HH:MM:SS" of the newest message (the chat's creation when it has none). */last_at:string;/** Start of the newest message, null while the chat is empty. */preview:string|null;/** UTC creation time, to number chats that share a title. */created_at:string};
export async function conversations():Promise<Conversation[]> {
 if(isTauri())return invoke("chat_conversations");
 const r=await fetch("/api/chat/conversations");if(!r.ok)throw Error("Cannot load conversations");return r.json();
}
export async function createConversation(kind:"general"|"private",agent:AgentId|null,title:string):Promise<Conversation> {
 if(isTauri())return invoke("create_chat_conversation",{kind,agent,title});
 const r=await fetch("/api/chat/conversations",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify({kind,agent,title})});if(!r.ok)throw Error("Cannot create conversation");return r.json();
}

// Chat trash: deleting a chat moves it to the trash; it can be restored from "Deleted chats". Errors carry a
// "chatDelete.*" code (turn, planning, flow, approvals, notFound, agentGone, failed).
export type DeletedChatItem={id:string;title:string;kind:"general"|"private";agentId:AgentId|null;agentName:string|null;departmentId:string;departmentName:string;messages:number;deletedAt:number;agentAway:boolean};
export type ChatDeleted={id:string;title:string;departmentId:string;deletedAt:number};
export type ChatRestored={id:string;title:string;departmentId:string;agentAway:boolean;freshSession:boolean};
async function chatTrashCall<T>(action:string,id:string,request:()=>Promise<Response>):Promise<T>{
 if(isTauri())return invoke<T>("chat_trash",{action,id}).catch(e=>{throw Error(String(e))});
 const r=await request();if(!r.ok)throw Error((await r.text()).trim()||"chatDelete.failed");return r.json();
}
export function deleteConversation(id:string):Promise<ChatDeleted>{return chatTrashCall("delete",id,()=>fetch("/api/chat/conversations/"+encodeURIComponent(id),{method:"DELETE",headers:{"X-Sheansuke-UI":"v1"}}))}
export function deletedChats():Promise<{items:DeletedChatItem[]}>{return chatTrashCall("list","",()=>fetch("/api/deleted-chats"))}
export function restoreDeletedChat(id:string):Promise<ChatRestored>{return chatTrashCall("restore",id,()=>fetch("/api/deleted-chats/"+encodeURIComponent(id)+"/restore",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:"{}"}))}

export async function listDepartmentAgents():Promise<DepartmentAgent[]> {
 if(isTauri())return invoke("department_agents");
 const r=await fetch("/api/agents");if(!r.ok)throw Error("Cannot load agents");return r.json();
}
export async function addDepartmentAgent(name:string,provider:Provider,departmentId:string|null,runtime?:Runtime,model?:string):Promise<DepartmentAgent> {
 if(isTauri())return invoke("add_department_agent",{name,provider,departmentId,runtime:runtime??null,model:model??null});
 const r=await fetch("/api/agents",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify({name,provider,departmentId,runtime:runtime??null,model:model??null})});if(!r.ok)throw Error(await r.text());return r.json();
}
/** Moves an agent to a department, or to the lobby with null. */
export async function moveDepartmentAgent(id:AgentId,departmentId:string|null):Promise<DepartmentAgent> {
 if(isTauri())return invoke("move_department_agent",{id,departmentId});
 const r=await fetch("/api/agents/"+encodeURIComponent(id)+"/move",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify({departmentId})});if(!r.ok)throw Error(await r.text());return r.json();
}
/** Copies an agent into a department (or the lobby with null). name renames the copy, which is required inside the same department. */
export async function duplicateDepartmentAgent(id:AgentId,departmentId:string|null,name?:string):Promise<DepartmentAgent> {
 if(isTauri())return invoke("duplicate_department_agent",{id,departmentId,name:name??null});
 const r=await fetch("/api/agents/"+encodeURIComponent(id)+"/duplicate",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify({departmentId,name:name??null})});if(!r.ok)throw Error(await r.text());return r.json();
}
/** Saves an agent's instructions. Errors carry an "instructions.*" code (tooLong, invalid, agentNotFound). */
export async function setAgentInstructions(id:AgentId,instructions:string):Promise<DepartmentAgent> {
 if(isTauri())return invoke("set_agent_instructions",{id,instructions});
 const r=await fetch("/api/agents/"+encodeURIComponent(id)+"/instructions",{method:"PUT",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify({instructions})});if(!r.ok)throw Error(await r.text());return r.json();
}
export async function listDepartments():Promise<DepartmentInfo[]> {
 if(isTauri())return invoke("departments");
 const r=await fetch("/api/departments");if(!r.ok)throw Error("Cannot load departments");return r.json();
}
export async function createDepartment(name:string):Promise<DepartmentInfo> {
 if(isTauri())return invoke("create_department",{name});
 const r=await fetch("/api/departments",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify({name})});if(!r.ok)throw Error(await r.text());return r.json();
}
export type DepartmentDeletePreview={id:string;name:string;agents:number;conversations:number;lastDepartment:boolean;busy:boolean;lobbyConflicts:string[]};
export async function departmentDeletePreview(id:string):Promise<DepartmentDeletePreview> {
 if(isTauri())return invoke("department_delete_preview",{id});
 const r=await fetch("/api/departments/"+encodeURIComponent(id)+"/delete-preview");if(!r.ok)throw Error(await r.text());return r.json();
}
export async function deleteDepartment(id:string,mode:"lobby"|"delete"):Promise<string> {
 if(isTauri())return invoke("delete_department",{id,mode});
 const r=await fetch("/api/departments/"+encodeURIComponent(id),{method:"DELETE",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify({mode})});if(!r.ok)throw Error(await r.text());return (await r.json()).fallback;
}
export async function renameDepartment(id:string,name:string):Promise<DepartmentInfo> {
 if(isTauri())return invoke("rename_department",{id,name});
 const r=await fetch("/api/departments/"+encodeURIComponent(id),{method:"PUT",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify({name})});if(!r.ok)throw Error(await r.text());return r.json();
}
/** Opens the department folder in the system file explorer. */
export async function openAgentFolder(id:string):Promise<void> {
 if(isTauri())return invoke("open_agent_folder",{id});
 const r=await fetch("/api/agents/"+encodeURIComponent(id)+"/open-folder",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:"{}"});if(!r.ok)throw Error(await r.text());
}
export async function openDepartmentFolder(id:string):Promise<void> {
 if(isTauri())return invoke("open_department_folder",{id});
 const r=await fetch("/api/departments/"+encodeURIComponent(id)+"/open-folder",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:"{}"});if(!r.ok)throw Error(await r.text());
}
/** Folder errors arrive as stable codes ("folder.notFound", "folder.coveredBy:<path>"…) from both transports. */
async function folderError(r:Response):Promise<Error>{return Error((await r.text())||"folder.unknown")}
/** Extra folders of a department; its own folder is DepartmentInfo.folder. */
export async function listDepartmentFolders(departmentId:string):Promise<DepartmentFolder[]> {
 if(isTauri())return invoke("department_folders",{departmentId});
 const r=await fetch("/api/departments/"+encodeURIComponent(departmentId)+"/folders");if(!r.ok)throw await folderError(r);return r.json();
}
/** Assigns a folder. Broad folders are refused with "folder.broadNeedsConfirmation" unless confirmBroad is true. */
export async function addDepartmentFolder(departmentId:string,path:string,confirmBroad:boolean):Promise<AddedDepartmentFolder> {
 if(isTauri())return invoke("add_department_folder",{departmentId,path,confirmBroad});
 const r=await fetch("/api/departments/"+encodeURIComponent(departmentId)+"/folders",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify({path,confirmBroad})});if(!r.ok)throw await folderError(r);return r.json();
}
/** Forgets an assigned folder. Nothing on disk is deleted. */
export async function removeDepartmentFolder(departmentId:string,folderId:string):Promise<void> {
 if(isTauri())return invoke("remove_department_folder",{departmentId,folderId});
 const r=await fetch("/api/departments/"+encodeURIComponent(departmentId)+"/folders/"+encodeURIComponent(folderId),{method:"DELETE",headers:{"X-Sheansuke-UI":"v1"}});if(!r.ok)throw await folderError(r);
}
/** Opens the system folder picker: the desktop app uses the Tauri dialog plugin; local web mode asks the local engine,
 * which runs on the same machine, to open it. Resolves null when the user cancels; rejects with a "folder.*" code. */
export async function pickFolder(title:string):Promise<string|null> {
 if(isTauri()){const picked=await invoke<string|string[]|null>("plugin:dialog|open",{options:{directory:true,multiple:false,title}});return Array.isArray(picked)?picked[0]??null:picked}
 const r=await fetch("/api/folders/pick",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify({title})});
 if(!r.ok)throw await folderError(r);
 return (await r.json() as {path:string|null}).path;
}
/** The department the engine shows in the scene and uses for chat. */
export async function activeDepartment():Promise<string> {
 if(isTauri())return invoke("active_department");
 const r=await fetch("/api/departments/active");if(!r.ok)throw Error("Cannot load the active department");return (await r.json()).departmentId;
}
export async function setActiveDepartment(departmentId:string):Promise<string> {
 if(isTauri())return invoke("set_active_department",{departmentId});
 const r=await fetch("/api/departments/active",{method:"PUT",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify({departmentId})});if(!r.ok)throw Error(await r.text());return (await r.json()).departmentId;
}
export async function updateDepartmentAgent(agent:DepartmentAgent):Promise<DepartmentAgent> {
 const body={name:agent.name,enabled:agent.enabled,defaultModel:agent.defaultModel,defaultEffort:agent.defaultEffort};
 if(isTauri())return invoke("update_department_agent",{id:agent.id,body});
 const r=await fetch("/api/agents/"+encodeURIComponent(agent.id),{method:"PUT",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(body)});if(!r.ok)throw Error(await r.text());return r.json();
}

export type ProviderSettings={id:Provider;enabled:boolean;selectedModels:string[]|null;
  /** Codex and Antigravity: app agents use the user's personal config (Codex: global AGENTS.md, personal skills; Antigravity: ~/.gemini). Default false. */
  personalConfig?:boolean;
  /** Codex/Claude: full path of the program set by the user; "" = found automatically. Omitted = unchanged. */
  executable?:string};
export async function providerSettings():Promise<ProviderSettings[]> {
 const all:ProviderSettings[]=isTauri()?await invoke("provider_settings"):await (async()=>{const r=await fetch("/api/providers");if(!r.ok)throw Error("Cannot load providers");return r.json()})();
 return all.filter(p=>isProvider(p.id));
}
/** The app's own Codex login: the only login mode (used while "personal config" is off). */
export type CodexLogin={loggedIn:boolean;home:string;loginRunning:boolean;loginUrl:string|null;loginError:string|null;legacyFiles?:string[]};
export async function codexLogin(action:"status"|"login"|"cleanup"):Promise<CodexLogin>{
 if(isTauri())return invoke("codex_login",{action});
 const r=await fetch(`/api/codex-login/${action}`,{method:"POST",headers:{"X-Sheansuke-UI":"v1"}});if(!r.ok)throw Error(await r.text());return r.json();
}
/** Copies a file the user attached to a chat message into the department's resources folder (never over another file),
 *  8 MB at a time so no file is ever held whole in memory, whatever its size. `onProgress` gets the fraction copied; aborting
 *  `signal` stops the copy and deletes the partial file. `ref` is what a "#" reference needs; `name` is the name it was
 *  saved under. */
export type SavedAttachment={ref:string;name:string;size:number};
const ATTACHMENT_CHUNK=8*1024*1024;
export async function saveChatAttachment(departmentId:string,file:File,onProgress?:(fraction:number)=>void,signal?:AbortSignal):Promise<SavedAttachment>{
 const upload=(globalThis.crypto?.randomUUID?.()??`${Date.now().toString(16)}-${Math.random().toString(16).slice(2)}`).replace(/[^A-Za-z0-9-]/g,"");
 const cancel=()=>{try{if(isTauri())void invoke("cancel_chat_attachment",{upload}).catch(()=>{});else void fetch(`/api/chat-attachments/${upload}/cancel`,{method:"POST",headers:{"X-Sheansuke-UI":"v1"}}).catch(()=>{})}catch{/* best effort */}};
 const chunks=Math.max(1,Math.ceil(file.size/ATTACHMENT_CHUNK));
 try{
  for(let index=0;index<chunks;index++){
   if(signal?.aborted)throw new Error("attachment.cancelled");
   const body=new Uint8Array(await file.slice(index*ATTACHMENT_CHUNK,(index+1)*ATTACHMENT_CHUNK).arrayBuffer());
   const last=index===chunks-1;
   let answer:SavedAttachment|{more:boolean};
   if(isTauri()){
    answer=await invoke<SavedAttachment|{more:boolean}>("save_chat_attachment",body,{headers:{"department-id":departmentId,"upload-id":upload,"file-name":encodeURIComponent(file.name),"chunk-index":String(index),"last-chunk":last?"1":"0"}}).catch(e=>{throw Error(String(e))});
   }else{
    const r=await fetch(`/api/departments/${encodeURIComponent(departmentId)}/chat-attachments/${upload}?name=${encodeURIComponent(file.name)}&index=${index}&last=${last}`,{method:"POST",headers:{"X-Sheansuke-UI":"v1"},body,signal});
    if(!r.ok)throw new Error((await r.text()).trim()||(r.status===413?"attachment.tooLarge":"attachment.disk"));
    answer=await r.json();
   }
   onProgress?.((index+1)/chunks);
   if(last){if("ref" in answer)return answer;throw new Error("attachment.disk")}
  }
  throw new Error("attachment.disk");
 }catch(e){cancel();if(signal?.aborted)throw new Error("attachment.cancelled");throw e}
}

/** Antigravity sign-in run by the app (`agy acp --login`): the link agy prints, then the code the user pastes. The code is only
 *  passed to agy; the engine keeps no copy. */
export type AgyLogin={running:boolean;url:string|null;error:string|null};
export async function agyLogin(action:"status"|"start"|"code"|"cancel",code?:string):Promise<AgyLogin>{
 const body=code===undefined?{}:{code};
 if(isTauri())return invoke<AgyLogin>("agy_login",{action,body}).catch(e=>{throw Error(String(e))});
 const r=await fetch(`/api/agy-login/${action}`,{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(body)});if(!r.ok)throw Error(await r.text());return r.json();
}
export async function updateProviderSettings(body:ProviderSettings):Promise<void> {
 if(isTauri())return invoke("update_provider_settings",{body});
 const r=await fetch("/api/providers",{method:"PUT",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(body)});if(!r.ok)throw Error(await r.text()||"Cannot save provider");
}

/** A suggestion while typing after "#": ref is the path to write, relative to the department roots. */
export type ReferenceEntry={ref:string;name:string;kind:"file"|"dir";origin:string;root:string;path:string;size:number|null};
/** Whether a reference exists inside the department folders right now. pathOnly: the agent would only get the path. */
export type ReferenceCheck={ref:string;status:"file"|"dir"|"missing"|"outside"|"invalid";path:string;origin:string;size:number|null;sensitive:boolean;pathOnly:boolean};
/** Files and folders of the department matching what is typed after "#" (errors carry a "refs.*" code). */
export async function departmentReferences(departmentId:string,query:string):Promise<ReferenceEntry[]> {
 if(isTauri())return invoke("department_references",{departmentId,query});
 const r=await fetch("/api/departments/"+encodeURIComponent(departmentId)+"/references?q="+encodeURIComponent(query));if(!r.ok)throw Error(await r.text());return r.json();
}
export async function checkReferences(departmentId:string,refs:string[]):Promise<ReferenceCheck[]> {
 if(isTauri())return invoke("check_department_references",{departmentId,refs});
 const r=await fetch("/api/departments/"+encodeURIComponent(departmentId)+"/references/check",{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify({refs})});if(!r.ok)throw Error(await r.text());return r.json();
}
// Permanent deletion of agents (phase E). Errors carry an "agentDelete.*" code (chatting, inFlow, approvals,
// notFound, trashFailed, failed, trashNotFound, alreadyExists, nameTaken).
export type AgentDeletePreview={id:AgentId;name:string;provider:string;departmentId:string|null;departmentName:string|null;enabled:boolean;hasInstructions:boolean;ownSkills:number;privateChats:number;privateMessages:number;sharedMessages:number;flowPosition:number|null;busy:"chatting"|"inFlow"|"approvals"|null;folder:string;trashFolder:string};
export type DeletedAgent={trashId:string;id:AgentId;name:string;provider:string;departmentId:string|null;departmentName:string|null;deletedAt:number;hasInstructions:boolean;ownSkills:number;bytes:number};
export type DeletedAgents={folder:string;totalBytes:number;items:DeletedAgent[]};
async function deletionCall<T>(action:string,id:string,request:()=>Promise<Response>):Promise<T>{
 if(isTauri())return invoke("agent_deletion",{action,id});
 const r=await request();if(!r.ok)throw Error(await r.text());return r.json();
}
const uiWrite={"Content-Type":"application/json","X-Sheansuke-UI":"v1"};
export function agentDeletePreview(id:AgentId):Promise<AgentDeletePreview>{return deletionCall("preview",id,()=>fetch("/api/agents/"+encodeURIComponent(id)+"/delete-preview"))}
export function deleteAgent(id:AgentId):Promise<{id:string;name:string;trashId:string;trashFolder:string}>{return deletionCall("delete",id,()=>fetch("/api/agents/"+encodeURIComponent(id),{method:"DELETE",headers:uiWrite}))}
export function deletedAgents():Promise<DeletedAgents>{return deletionCall("list","",()=>fetch("/api/deleted-agents"))}
export function restoreDeletedAgent(trashId:string):Promise<DepartmentAgent>{return deletionCall("restore",trashId,()=>fetch("/api/deleted-agents/"+encodeURIComponent(trashId)+"/restore",{method:"POST",headers:uiWrite,body:"{}"}))}
export function openDeletedAgentsFolder():Promise<{opened:boolean}>{return deletionCall("openTrash","",()=>fetch("/api/deleted-agents/open-folder",{method:"POST",headers:uiWrite,body:"{}"}))}

/** Undo of agent file changes (see modules/agent-files/undo.rs): the three actions of one endpoint family. */
export async function undoAction<T>(departmentId:string,action:"preview"|"apply"|"summary",body:object):Promise<T>{
 if(isTauri())return invoke<T>(`undo_${action}`,{departmentId,body}).catch(e=>{throw Error(String(e))});
 const r=await fetch(`/api/departments/${encodeURIComponent(departmentId)}/undo/${action}`,{method:"POST",headers:{"Content-Type":"application/json","X-Sheansuke-UI":"v1"},body:JSON.stringify(body)});
 if(!r.ok)throw new Error((await r.text()).trim()||"undo.failed");
 return r.json();
}

export type ClaudeLogin={signedIn:boolean;available:boolean;running:boolean;url:string|null;error:string|null};
export async function claudeLogin(action:"status"|"login"):Promise<ClaudeLogin>{
 if(isTauri())return invoke("claude_login",{action});
 const r=await fetch(`/api/claude-login/${action}`,{method:"POST",headers:{"X-Sheansuke-UI":"v1"}});if(!r.ok)throw Error(await r.text());return r.json();
}
