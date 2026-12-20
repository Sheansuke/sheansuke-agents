import React,{useEffect,useLayoutEffect,useRef,useState} from "react";
import {catalogKey,modelDisplay,providerKey,providerLabel,viaPlatform} from "../../../web/types";
import type {AgentId,Provider,CatalogKey,DepartmentAgent,ModelChoice,ChatMode,ChatTurn,Language,TokenUsage} from "../../../web/types";
import type {UIStrings} from "../../../web/i18n";
import {localizeMessage} from "../../../web/i18n";
import {simulationAvailable} from "../../../web/simulation";
import * as transport from "../../../web/transport";
import {RunDetails,type RunRecord} from "../../run-details";
import {AgentReply} from "./AgentReply";
import {parseChat,findMentions,mentionAtCaret,insertMention,agentHandle,tokenize,withQuote,splitQuote,ERROR_LENGTH,findReferences,formatReference,MAX_REFERENCES,ERROR_REFS_MANY,type Quote,type Segment} from "./composer";
import {useReferences,ReferenceList,ReferenceNotes,ReferenceChip,referenceError} from "./References";
import {AttachButton,AttachmentCards,type PendingAttachment} from "./Attachments";
import {useFileDrop} from "../../../web/useFileDrop";
import {ChatMenu} from "./ChatMenu";
import {chatMarkdown,chatFileName} from "./chatExport";
import {ConversationDrawer} from "./ConversationDrawer";
import {chatTrashErrorText} from "./chatTrash";
import {mergeNewest,prependOlder,oldestSeq,fetchWholeChat,type Page} from "./messagePages";

const MESSAGES_KEY="chat-messages-height",MIN_MESSAGES=160,MAX_MESSAGES=1400;
const clampMessages=(h:number)=>Math.max(MIN_MESSAGES,Math.min(MAX_MESSAGES,Math.round(h)));
type ChatMessage={agent:AgentId;agentName:string;thread:string;mode:ChatMode;model?:string;effort?:string;role:"user"|"assistant";text:string;failed?:boolean;
  /** A message sent while the agent was answering, delivered into that same turn. */
  steer?:boolean;usage?:TokenUsage|null;elapsedMs?:number;
  /** The agent turn that wrote this reply (its file changes can be undone from the message). */
  turnId?:string;
  /** Messages of an ordered flow (phase D.1): the user's request (no step) and each agent's result (its step). */
  flowId?:string;flowStep?:number;
  /** When it was saved (engine: UTC "YYYY-MM-DD HH:MM:SS"; sent in this session: ISO). */
  createdAt?:string;
  /** The engine's cursor for a message read from its history (see messagePages.ts). */
  seq?:number;
  /** Run details of an agent reply (modules/run-details). */
  run?:RunRecord};
/** Where a chat's paged history stands: its newest page arrived (`loaded`), older ones exist (`hasMore`), one is being read (`loading`) or could not be (`failed`). */
type PageState={loaded:boolean;hasMore:boolean;loading:boolean;failed:boolean};
/** A direct reply that arrived (or failed), in whichever department it was asked. */
export type DirectChatEvent={seq:number;departmentId:string;agentName:string;ok:boolean;text:string};
/** Sends a message without @mention in the general chat to the department's ordered flow (phase D.1); throws the engine's error. */
export type FlowStarter=(body:{conversationId:string;text:string;references:string[];mode:ChatMode;language:Language})=>Promise<unknown>;
/** For each chat category (general and each agent with a private chat) keeps the remembered conversation if it still exists, otherwise the newest one. */
export function pickChats(list:transport.Conversation[],saved:Partial<Record<string,string>>):Partial<Record<"general"|AgentId,string>>{const selected:Partial<Record<"general"|AgentId,string>>={};for(const category of ["general",...list.filter(c=>c.kind==="private"&&c.agent_id).map(c=>c.agent_id!)]){const candidates=list.filter(c=>category==="general"?c.kind==="general":c.kind==="private"&&c.agent_id===category);selected[category]=candidates.find(c=>c.id===saved[category])?.id??candidates[0]?.id}return selected}
const PROVIDER_NAMES:Record<string,string>={codex:"Codex",claude:"Claude",antigravity:"Antigravity",grok:"Grok",cursor:"Cursor",ollama:"Ollama"};
function elapsedLabel(ms:number){const seconds=Math.floor(ms/1000);return `${Math.floor(seconds/60)}:${String(seconds%60).padStart(2,"0")}`;}
/** Longest earlier message sent as context, in characters (the backend cuts it further to fit its budget). */
const MAX_CONTEXT_MESSAGE_CHARS=32000;
const clipContext=(text:string)=>text.length>MAX_CONTEXT_MESSAGE_CHARS?text.slice(0,MAX_CONTEXT_MESSAGE_CHARS).replace(/[\ud800-\udbff]$/,""):text;
export function useAgentChat({departmentId,agents:departmentAgents,catalog:providerCatalog,language,setProblem,setMenu,startFlow,flowError}:{departmentId:string;agents:DepartmentAgent[];catalog:Record<CatalogKey,ModelChoice[]>;language:Language;setProblem:(message:string)=>void;setMenu:(agent:AgentId|null)=>void;
  /** Ordered flow of the department (phase D.1): a message without @mention in the general chat goes there. */
  startFlow?:FlowStarter;flowError?:(error:string)=>string}){
  const agents=departmentAgents.map(agent=>agent.id);
  const agentNames=Object.fromEntries(departmentAgents.map(agent=>[agent.id,agent.name]));
  const defaultModels=Object.fromEntries(departmentAgents.filter(agent=>agent.defaultModel).map(agent=>[agent.id,agent.defaultModel!]));
  const defaultEfforts=Object.fromEntries(departmentAgents.filter(agent=>agent.defaultEffort && providerCatalog[catalogKey(agent)].some(model=>model.id===agent.defaultModel&&model.efforts.includes(agent.defaultEffort!))).map(agent=>[agent.id,agent.defaultEffort!]));
  const catalog=Object.fromEntries(departmentAgents.map(agent=>[agent.id,providerCatalog[catalogKey(agent)]]));
  const [selectedModel,setSelectedModel]=useState<{agent:AgentId;id:string;effort?:string}|null>(null);
  const [effortPicker,setEffortPicker]=useState(false);
  const [modelPicker,setModelPicker]=useState(false);
  const [draft,setDraft]=useState("");
  // Caret position in the message box, so "@" suggestions work anywhere in the text.
  const [caret,setCaret]=useState(0);
  const [chatMode,setChatMode]=useState<ChatMode>(simulationAvailable?"simulated":"live");
  // Only the newest page of each shown chat is loaded; older messages come on demand (messagePages.ts). `messagesRef` is the source of
  // truth (every change goes through commitMessages), so a page that arrives never overwrites a message appended meanwhile.
  const [messages,setMessages]=useState<ChatMessage[]>([]);
  const messagesRef=useRef<ChatMessage[]>([]);
  function commitMessages(change:(current:ChatMessage[])=>ChatMessage[]){messagesRef.current=change(messagesRef.current);setMessages(messagesRef.current)}
  const [pages,setPages]=useState<Record<string,PageState>>({});
  const pagesRef=useRef<Record<string,PageState>>({});
  function setPage(id:string,patch:Partial<PageState>){pagesRef.current={...pagesRef.current,[id]:{...({loaded:false,hasMore:false,loading:false,failed:false} as PageState),...pagesRef.current[id],...patch}};setPages(pagesRef.current)}
  /** Messages that arrived (sent here, or written by a flow) since the department was opened; loading older pages never changes it. Drives the "new messages" badge. */
  const [arrivals,setArrivals]=useState(0);
  const [historyReady,setHistoryReady]=useState(false);
  const [conversations,setConversations]=useState<transport.Conversation[]>([]);
  const [activeChats,setActiveChats]=useState<Partial<Record<"general"|AgentId,string>>>({});
  const [chatListOpen,setChatListOpen]=useState(false);
  const chatKey=departmentId==="default"?"department-active-chats":`department-active-chats:${departmentId}`;
  // Department the loaded conversations belong to (null while loading), so a late reload never mixes departments.
  const loadedDepartment=useRef<string|null>(null);
  // History and conversations belong to the active department; reload them whenever it changes.
  useEffect(()=>{if(!departmentId)return;let mounted=true;loadedDepartment.current=null;setHistoryReady(false);messagesRef.current=[];setMessages([]);pagesRef.current={};setPages({});setArrivals(0);transport.conversations().then(list=>{if(mounted){setConversations(list);setActiveChats(pickChats(list,JSON.parse(localStorage.getItem(chatKey)??"{}")));loadedDepartment.current=departmentId;setHistoryReady(true)}}).catch(error=>{if(mounted)setProblem(error instanceof Error?error.message:String(error))});return()=>{mounted=false}},[setProblem,departmentId]);
  useEffect(()=>{if(historyReady)localStorage.setItem(chatKey,JSON.stringify(activeChats))},[activeChats,historyReady]);
  /** Newest page of a chat from the engine, merged into what is loaded (the first load of a shown chat, or a refresh). */
  async function loadNewest(id:string){
    const origin=departmentId,known=pagesRef.current[id];
    if(!known)setPage(id,{});
    try{
      const page=await transport.chatMessages(id);
      if(loadedDepartment.current!==origin)return;
      const merged=mergeNewest(messagesRef.current,id,page,known?.hasMore);
      commitMessages(()=>merged.messages);
      setPage(id,{loaded:true,hasMore:merged.hasMore});
      if(known?.loaded&&merged.added>0)setArrivals(n=>n+merged.added);
    }catch(error){
      if(loadedDepartment.current!==origin)return;
      const text=error instanceof Error?error.message:String(error);
      // A chat that is gone (trashed elsewhere) just disappears; any other failure keeps what is shown and is retried on the next reload.
      if(text==="conversation.notFound"){commitMessages(current=>current.filter(m=>m.thread!==id));const {[id]:_,...rest}=pagesRef.current;pagesRef.current=rest;setPages(rest)}
      else if(!known?.loaded){const {[id]:_,...rest}=pagesRef.current;pagesRef.current=rest;setPages(rest);setProblem(text)}
    }
  }
  /** Reloads the loaded chats from the engine (a flow posts the agents' results there), keeping older pages already loaded and the timing and usage shown for this session's replies. */
  async function reloadHistory(){if(!departmentId||loadedDepartment.current!==departmentId)return;await Promise.all(Object.keys(pagesRef.current).filter(id=>pagesRef.current[id].loaded).map(id=>loadNewest(id)))}
  // The chats shown (the general chat and each agent's chosen chat) load their newest page as they become active.
  useEffect(()=>{if(!historyReady||!departmentId||loadedDepartment.current!==departmentId)return;for(const id of Object.values(activeChats))if(id&&!pagesRef.current[id])void loadNewest(id)},[historyReady,activeChats,departmentId]);
  /** Reads the page of messages before the oldest loaded one of a chat; true when something was added. */
  async function loadOlder(id:string):Promise<boolean>{
    const origin=departmentId,state=pagesRef.current[id],before=oldestSeq(messagesRef.current,id);
    if(!state?.hasMore||state.loading||before===undefined)return false;
    setPage(id,{loading:true,failed:false});
    try{
      const page=await transport.chatMessages(id,before);
      if(loadedDepartment.current!==origin)return false;
      const merged=prependOlder(messagesRef.current,id,page);
      commitMessages(()=>merged.messages);
      setPage(id,{loading:false,hasMore:page.hasMore});
      return merged.added>0;
    }catch{if(loadedDepartment.current===origin)setPage(id,{loading:false,failed:true});return false}
  }
  /** The whole chat, read from the engine page by page (copy / download); null (and an error shown) when it could not be read. */
  async function loadWholeChat(id:string):Promise<ChatMessage[]|null>{
    try{return await fetchWholeChat<ChatMessage>((before,limit)=>transport.chatMessages(id,before,limit) as Promise<Page<ChatMessage>>)}
    catch{setProblem(language==="es"?"No se pudo leer el chat completo.":"Could not read the whole chat.");return null}
  }
  // Agents added, duplicated or moved into this department get their private chat in the backend; reload the list so it is there and selected.
  const agentKey=departmentAgents.map(agent=>agent.id).join(",");
  useEffect(()=>{if(!departmentId||loadedDepartment.current!==departmentId)return;let mounted=true;transport.conversations().then(list=>{if(mounted&&loadedDepartment.current===departmentId){setConversations(list);setActiveChats(current=>pickChats(list,current))}}).catch(error=>{if(mounted)setProblem(error instanceof Error?error.message:String(error))});return()=>{mounted=false}},[agentKey]);
  // The menu shows each chat's last message and time: reload them whenever it opens (a reply may have arrived since the list was loaded).
  useEffect(()=>{if(!chatListOpen||!departmentId||loadedDepartment.current!==departmentId)return;let mounted=true;transport.conversations().then(list=>{if(mounted&&loadedDepartment.current===departmentId)setConversations(list)}).catch(error=>{if(mounted)setProblem(error instanceof Error?error.message:String(error))});return()=>{mounted=false}},[chatListOpen]);
  async function newConversation(category:"general"|AgentId){try{const title=language==="es"?"Nueva conversación":"New conversation";const created=await transport.createConversation(category==="general"?"general":"private",category==="general"?null:category,title);setConversations(current=>[created,...current]);setActiveChats(current=>({...current,[category]:created.id}));switchThread(category);setChatListOpen(false)}catch(error){setProblem(error instanceof Error?error.message:String(error))}}
  /** Returns the error to show, or null when the chat was renamed. */
  async function renameConversation(id:string,title:string):Promise<string|null>{
    try{const renamed=await transport.renameConversation(id,title);setConversations(current=>current.map(c=>c.id===id?{...c,title:renamed.title}:c));return null}
    catch(error){const code=error instanceof Error?error.message:String(error);return code.includes("invalidTitle")?(language==="es"?"Escribe de 1 a 80 caracteres, sin caracteres de control.":"Type 1 to 80 characters without control characters."):code.includes("notFound")?(language==="es"?"Esa conversación ya no existe.":"That conversation no longer exists."):(language==="es"?"No se pudo renombrar.":"It could not be renamed.")}
  }
  function chooseConversation(category:"general"|AgentId,id:string){setActiveChats(current=>({...current,[category]:id}));switchThread(category);setChatListOpen(false)}

  const [thread,setThread]=useState<"general"|AgentId>("general");
  useEffect(()=>{if(thread!=="general"&&!departmentAgents.some(agent=>agent.id===thread)){setThread("general");setDraft("");setSelectedModel(null);setModelPicker(false);setEffortPicker(false)}},[thread,departmentAgents]);
  // Requests waiting for an answer, by department (a direct reply keeps going if the user opens another department;
  // "" = a flow being started). Only the active department's request locks its composer.
  const [pendingIn,setPendingIn]=useState<Record<string,AgentId|"">>({});
  const chatPending=departmentId in pendingIn;
  const chatAgent=pendingIn[departmentId]||null;
  const beginPending=(department:string,agent:AgentId|"")=>setPendingIn(current=>({...current,[department]:agent}));
  const endPending=(department:string)=>setPendingIn(current=>{const next={...current};delete next[department];return next});
  // Last direct reply (or failure), in any department, for desktop notifications.
  const [directEvent,setDirectEvent]=useState<DirectChatEvent|null>(null);
  const directSeq=useRef(0);
  const [choice,setChoice]=useState(0);
  const input=useRef<HTMLTextAreaElement>(null);
  const mirror=useRef<HTMLDivElement>(null);
  const picker=useRef<HTMLDivElement>(null);
  useEffect(()=>{const list=picker.current;const option=list?.querySelector<HTMLElement>('[aria-selected="true"]');if(!list||!option)return;const top=option.offsetTop;const bottom=top+option.offsetHeight;if(top<list.scrollTop)list.scrollTop=top;else if(bottom>list.scrollTop+list.clientHeight)list.scrollTop=bottom-list.clientHeight;},[choice,modelPicker,effortPicker]);
  function switchThread(next:"general"|AgentId){setThread(next);setDraft("");setQuote(null);setSelectedModel(null);setEffortPicker(false);setModelPicker(false);setChoice(0);setProblem("")}
  function openPrivate(agent:AgentId){switchThread(agent);setMenu(null);input.current?.focus()}
  // Caret to restore right after the next render (a controlled textarea otherwise jumps to the end when its value changes).
  const pendingCaret=useRef<number|null>(null);
  useLayoutEffect(()=>{const box=input.current;const position=pendingCaret.current;if(box&&position!==null){pendingCaret.current=null;box.focus();box.setSelectionRange(position,position)}},[draft]);
  function placeCaret(position:number){setCaret(position);pendingCaret.current=position}
  // The quote shown above the composer (one at a time: quoting again replaces it). It is sent before the user's text, never parsed for mentions.
  const [quote,setQuote]=useState<Quote|null>(null);
  function quoteMessage(next:Quote){setQuote(next);input.current?.focus()}
  // Inserts "@name " where the "@" being typed is (or at the caret); on an empty box it also offers the model picker, as before.
  function address(agent:AgentId){const next=insertMention(draft,Math.min(caret,draft.length),agentNames[agent]);setDraft(next.draft);setSelectedModel(null);setEffortPicker(false);setModelPicker(next.draft===`@${agentHandle(agentNames[agent])} `);setChoice(0);setMenu(null);placeCaret(next.caret)}
  function selectModel(agent:AgentId,model:string){setSelectedModel({agent,id:model});setModelPicker(false);setEffortPicker((catalog[agent].find(m=>m.id===model)?.efforts??[]).length>0);setChoice(0);input.current?.focus()}
  function selectEffort(agent:AgentId,model:string,effort:string){setSelectedModel({agent,id:model,effort});setEffortPicker(false);input.current?.focus()}
  // "#" references: suggestions at the caret and existence checks (draft + visible history of this chat).
  const refs=useReferences(departmentId,draft,caret,messages.filter(m=>m.thread===activeChats[thread]&&m.role==="user"&&!m.failed).map(m=>splitQuote(m.text)?.body??m.text));
  function pickReference(entry:transport.ReferenceEntry,open:boolean){const next=refs.choose(entry,open);setDraft(next.draft);refs.setChoice(0);placeCaret(next.caret)}
  const mention=mentionAtCaret(draft,Math.min(caret,draft.length));
  const suggestions=thread==="general"&&mention?agents.filter(x=>agentHandle(agentNames[x]).startsWith(mention.query.toLowerCase())||agentNames[x].toLowerCase().startsWith(mention.query.toLowerCase())):[];
  // Who the message goes to: the private chat's agent, or the single real agent mentioned anywhere in the text. Model/thinking pickers follow it.
  const mentionedAgents=thread==="general"?findMentions(draft,agents,agentNames).agents:[];
  const targeted:AgentId|undefined=thread==="general"?(mentionedAgents.length===1?mentionedAgents[0]:undefined):thread;
  const activeModels=modelPicker&&targeted&&agents.includes(targeted)?catalog[targeted]:[];
  const activeEfforts=effortPicker&&selectedModel?(catalog[selectedModel.agent].find(m=>m.id===selectedModel.id)?.efforts??[]):[];
  useEffect(()=>{if(selectedModel&&selectedModel.agent!==targeted)setSelectedModel(null);if(!targeted||!agents.includes(targeted)){setModelPicker(false);setEffortPicker(false)}},[targeted,selectedModel,agents]);
  // A message in the general chat without any @mention goes to the department's ordered flow (phase D.1).
  const flowBound=thread==="general"&&!!startFlow&&draft.trim()!==""&&(()=>{const found=findMentions(draft,agents,agentNames);return found.agents.length===0&&found.unknown.length===0})();
  // Files attached to the message being written: copied into the department's resources folder only when it is sent, then
  // added to the text as "#" references (the same path as references typed by hand).
  const [attachments,setAttachments]=useState<PendingAttachment[]>([]);
  const nextAttachment=useRef(0);
  const attachable=!!departmentId;
  function addFiles(files:File[]){if(!attachable||!files.length)return;setAttachments(current=>[...current,...files.map(file=>({id:++nextAttachment.current,file}))])}
  // Copy progress per card (0..1) while a message is being sent; removing a card that is being copied stops the copy and the send.
  const [copying,setCopying]=useState<Record<number,number>>({});
  const copiers=useRef(new Map<number,AbortController>());
  const sending=useRef(false);
  function removeAttachment(id:number){copiers.current.get(id)?.abort();setAttachments(current=>current.filter(item=>item.id!==id))}
  /** The draft followed by one reference per attached file (saving the ones not saved yet); null, with the problem shown, when a copy fails. */
  async function draftWithAttachments():Promise<string|null>{
    if(!attachments.length)return draft;
    if(sending.current)return null;
    sending.current=true;
    const saved=new Map<number,string>();
    try{
      for(const item of attachments){
        if(item.ref){saved.set(item.id,item.ref);continue}
        const controller=new AbortController();copiers.current.set(item.id,controller);
        try{const result=await transport.saveChatAttachment(departmentId,item.file,fraction=>setCopying(current=>({...current,[item.id]:fraction})),controller.signal);saved.set(item.id,result.ref)}
        finally{copiers.current.delete(item.id);setCopying(current=>{const next={...current};delete next[item.id];return next})}
      }
    }catch(e){
      setAttachments(current=>current.map(item=>saved.has(item.id)?{...item,ref:saved.get(item.id)}:item));
      const message=e instanceof Error?e.message:String(e);
      if(message!=="attachment.cancelled")setProblem(referenceError(message,language));
      return null;
    }finally{sending.current=false}
    setAttachments(current=>current.map(item=>saved.has(item.id)?{...item,ref:saved.get(item.id)}:item));
    return [draft.trimEnd(),...attachments.map(item=>formatReference(saved.get(item.id)!))].filter(Boolean).join(" ");
  }
  async function sendToFlow(){
    const body=await draftWithAttachments();if(body===null)return;
    const text=withQuote(quote,body.trim());
    const references=findReferences(body);
    if(references.length>MAX_REFERENCES){setProblem(referenceError(ERROR_REFS_MANY,language));return}
    if(new TextEncoder().encode(text).length>4000){setProblem(ERROR_LENGTH);return}
    const conversationId=activeChats.general;
    if(!conversationId||!startFlow){setProblem(language==="es"?"Crea una conversación primero.":"Create a conversation first.");return}
    const origin=departmentId;
    setProblem("");beginPending(origin,"");
    try{await startFlow({conversationId,text,references,mode:chatMode,language});setDraft("");setQuote(null);setCaret(0);setAttachments([]);await reloadHistory()}
    catch(e){const error=e instanceof Error?e.message:String(e);setProblem(error.startsWith("flow.")&&flowError?flowError(error):referenceError(error,language))}
    finally{endPending(origin)}
  }
  /** One message ready to go to an agent as a turn of its own (a fresh send, or one that was queued while the agent was busy). */
  type SendJob={agent:AgentId;agentName:string;general:boolean;conversationId:string;mode:ChatMode;model?:string;effort?:string;text:string;references:string[];origin:string;
    /** The engine already saved it (a mid-turn message that arrived after the turn ended). */
    saved?:boolean;
    /** Runs once the message is saved: clears the composer (only for a message typed just now). */
    onSaved?:()=>void};
  /** Messages sent while the agent was busy and could not enter its turn (the provider cannot take them, or it had just finished): sent one by one after its reply. */
  type QueuedMessage=Omit<SendJob,"onSaved">&{id:number};
  const [queued,setQueued]=useState<QueuedMessage[]>([]);
  const queueSeq=useRef(0);
  // Set when the queue may go on (a reply arrived, or a message was queued); a failure or a stop clears it, so a stopped agent never gets the queue by surprise.
  const [flush,setFlush]=useState<{department:string;seq:number}|null>(null);
  const flushSeq=useRef(0);
  const pendingConversation=useRef<Record<string,string>>({});
  const [stopping,setStopping]=useState(false);
  /** A private chat's agent is answering: the composer stays open and a new message goes into that turn (or waits in the queue). */
  const canSteer=chatPending&&thread!=="general"&&chatAgent===thread;
  async function deliver(job:SendJob){
    const {agent,agentName,conversationId,model,effort,text,references,origin,mode}=job;
    const turn:ChatTurn={role:"user",text};
    // Earlier messages travel as context; the backend fits them to its budget (newest kept, long ones cut with a mark),
    // so an old long reply never blocks a send. Each is capped here only to keep the request small.
    const previous=messages.filter(m=>m.thread===conversationId&&m.mode===mode&&!m.failed).slice(-18).map(m=>({role:m.role,text:clipContext(job.general?(m.role==="user"?`You → @${m.agentName}: ${m.text}`:`@${m.agentName}: ${m.text}`):m.text)}));
    const context=[...previous,turn];
    // The department the request belongs to: the reply is saved in its chat even if the user opens another department meanwhile.
    const here=()=>loadedDepartment.current===origin;
    setProblem("");beginPending(origin,agent);pendingConversation.current[origin]=conversationId;
    const started=performance.now();
    let ok=false;
    try{
      const userMessage={agent,agentName,thread:conversationId,mode,model,effort,...turn,createdAt:new Date().toISOString(),...(job.saved?{steer:true}:{})};
      if(!job.saved)await transport.saveChatMessage(userMessage);
      if(here()){commitMessages(current=>[...current,userMessage]);setArrivals(n=>n+1)}
      job.onSaved?.();
      const reply=await transport.chat(agent,mode,context,model,effort,language,references,conversationId);
      const elapsedMs=performance.now()-started;
      const response={agent,agentName,thread:conversationId,mode,model,effort,role:"assistant" as const,text:reply.text,turnId:reply.turnId,createdAt:new Date().toISOString()};
      await transport.saveChatMessage(response);
      // Shown only if its department is still on screen; otherwise it appears when that department is opened again.
      if(here()){commitMessages(current=>[...current,{...response,usage:reply.usage,elapsedMs,run:reply.run}]);setArrivals(n=>n+1)}
      setDirectEvent({seq:++directSeq.current,departmentId:origin,agentName,ok:true,text:reply.text});
      ok=true;
    }catch(e){
      const error=e instanceof Error?e.message:String(e);
      // A turn the user stopped is not a failure: nothing is shown, and the queue waits for the user's decision.
      if(!error.includes("chat.stopped")){if(here())setProblem(referenceError(error,language));setDirectEvent({seq:++directSeq.current,departmentId:origin,agentName,ok:false,text:referenceError(error,language)})}
    }finally{endPending(origin);delete pendingConversation.current[origin];setStopping(false);setFlush(ok?{department:origin,seq:++flushSeq.current}:null)}
  }
  // After a reply, the next queued message of this department goes as a turn of its own.
  useEffect(()=>{
    if(!flush||flush.department in pendingIn)return;
    setFlush(null);
    const next=flush.department===departmentId?queued.find(item=>item.origin===flush.department):undefined;
    if(next){setQueued(current=>current.filter(item=>item.id!==next.id));void deliver(next)}
  },[flush,pendingIn,queued,departmentId]);
  function enqueue(job:SendJob){const {onSaved:_,...item}=job;setQueued(current=>[...current,{...item,id:++queueSeq.current}]);setFlush({department:job.origin,seq:++flushSeq.current})}
  function cancelQueued(id:number){setQueued(current=>current.filter(item=>item.id!==id))}
  function sendQueuedNow(id:number){const item=queued.find(x=>x.id===id);if(!item||departmentId in pendingIn)return;setQueued(current=>current.filter(x=>x.id!==id));void deliver(item)}
  // Chat trash: deleting a chat moves it to the trash on the engine (chat_trash.rs); "Undo" is offered for 12 seconds and later it is restored from Settings > Deleted chats.
  const [trashVersion,setTrashVersion]=useState(0);
  const [deletedNotice,setDeletedNotice]=useState<{id:string;title:string;category:"general"|AgentId}|null>(null);
  useEffect(()=>{if(!deletedNotice)return;const timer=window.setTimeout(()=>setDeletedNotice(null),12000);return()=>window.clearTimeout(timer)},[deletedNotice]);
  async function reloadConversations(select?:{category:"general"|AgentId;id:string}){
    const list=await transport.conversations();
    if(loadedDepartment.current!==departmentId)return;
    setConversations(list);setActiveChats(current=>pickChats(list,select?{...current,[select.category]:select.id}:current));
  }
  /** Returns the error to show, or null when the chat went to the trash. Messages queued for the chat (UI only) refuse it; the engine refuses a running turn, planning, an unfinished flow and a waiting file approval. */
  async function deleteConversation(id:string):Promise<string|null>{
    const chat=conversations.find(c=>c.id===id);
    if(!chat)return chatTrashErrorText("chatDelete.notFound",language);
    if(queued.some(item=>item.conversationId===id))return chatTrashErrorText("queued",language);
    try{
      const done=await transport.deleteConversation(id);
      const category:"general"|AgentId=chat.kind==="general"?"general":chat.agent_id!;
      if(activeChats[category]===id){setDraft("");setQuote(null)}
      commitMessages(current=>current.filter(m=>m.thread!==id));{const {[id]:_,...rest}=pagesRef.current;pagesRef.current=rest;setPages(rest)}
      await reloadConversations().catch(()=>{setConversations(current=>current.filter(c=>c.id!==id))});
      setTrashVersion(v=>v+1);setDeletedNotice({id,title:done.title,category});
      return null;
    }catch(error){return chatTrashErrorText(error,language)}
  }
  async function undoDelete(){
    const notice=deletedNotice;if(!notice)return;
    setDeletedNotice(null);
    try{await transport.restoreDeletedChat(notice.id);await reloadConversations({category:notice.category,id:notice.id});await reloadHistory();setTrashVersion(v=>v+1);switchThread(notice.category)}
    catch(error){setProblem(chatTrashErrorText(error,language,"restore"));setTrashVersion(v=>v+1)}
  }
  /** A chat was restored from Settings: show it again (the list and history reload). */
  async function chatRestored(restored:transport.ChatRestored){
    setDeletedNotice(current=>current?.id===restored.id?null:current);
    setTrashVersion(v=>v+1);
    if(restored.departmentId!==departmentId)return;
    try{await reloadConversations();await reloadHistory()}catch(error){setProblem(error instanceof Error?error.message:String(error))}
  }
  /** The agent is busy: the message goes into its running turn when the provider takes it, otherwise it waits in the queue. */
  async function steerOrQueue(job:SendJob){
    // "#" references are resolved by the engine when a turn starts, so a message with references always waits for its own turn.
    if(job.references.length>0){enqueue(job);job.onSaved?.();return}
    const message={agent:job.agent,agentName:job.agentName,thread:job.conversationId,mode:job.mode,model:job.model,effort:job.effort,role:"user" as const,text:job.text,createdAt:new Date().toISOString()};
    try{
      const reply=await transport.steerChat(job.conversationId,job.agent,message);
      if(reply.status==="steered"){if(loadedDepartment.current===job.origin){commitMessages(current=>[...current,{...message,steer:true}]);setArrivals(n=>n+1)}job.onSaved?.();return}
      enqueue({...job,saved:reply.status==="idle"&&reply.saved});job.onSaved?.();
    }catch(e){setProblem(referenceError(e instanceof Error?e.message:String(e),language))}
  }
  /** Stops the answer that is being written (the agent's process is ended; nothing of it is kept). */
  function stop(){
    const agent=pendingIn[departmentId],conversation=pendingConversation.current[departmentId];
    if(!agent||!conversation||stopping)return;
    setStopping(true);
    transport.stopChat(conversation,agent).then(found=>{if(!found)setStopping(false)}).catch(e=>{setStopping(false);setProblem(referenceError(e instanceof Error?e.message:String(e),language))});
  }
  async function send(){
    if(flowBound){await sendToFlow();return}
    const privateAgent=thread==="general"?undefined:thread;
    // The earlier messages travel as context: wait for the chat's newest page (it arrives in a moment) instead of sending without them.
    if(activeChats[thread]&&!pagesRef.current[activeChats[thread]!]?.loaded){setProblem(language==="es"?"Cargando el chat; inténtalo de nuevo en un momento.":"Loading the chat; try again in a moment.");return}
    const body=await draftWithAttachments();if(body===null)return;
    const parsed=parseChat(body,selectedModel,defaultModels,defaultEfforts,agents,agentNames,privateAgent);
    if("error" in parsed){setProblem(parsed.error);return}
    const {agent,model,effort}=parsed;
    // Only the user's own text carries references (a quote never adds any), like mentions.
    const references=findReferences(parsed.text);
    if(references.length>MAX_REFERENCES){setProblem(referenceError(ERROR_REFS_MANY,language));return}
    const text=withQuote(quote,parsed.text);
    if(new TextEncoder().encode(text).length>4000){setProblem(ERROR_LENGTH);return}
    const conversationId=activeChats[thread];
    if(!conversationId){setProblem(language==="es"?"Crea una conversación primero.":"Create a conversation first.");return}
    const clean=()=>{setDraft("");setAttachments([]);setQuote(null);setCaret(0);setSelectedModel(null);setModelPicker(false);setEffortPicker(false)};
    const job:SendJob={agent,agentName:agentNames[agent],general:thread==="general",conversationId,mode:chatMode,model,effort,text,references,origin:departmentId,onSaved:clean};
    // Busy: only a private chat with its own agent reaches here (the composer is read-only otherwise).
    if(chatPending){if(canSteer&&agent===chatAgent)await steerOrQueue(job);return}
    await deliver(job);
  }
  /** The chat being answered right now (shown as "Running…" in the Conversations menu). */
  const runningConversation=chatPending?pendingConversation.current[departmentId]:undefined;
  return {runningConversation,departmentId_:departmentId,queued,cancelQueued,sendQueuedNow,stop,stopping,canSteer,defaultModels,defaultEfforts,placeCaret,directEvent,flowBound,reloadHistory,pages,arrivals,loadOlder,loadWholeChat,refs,pickReference,quote,setQuote,quoteMessage,departmentAgents,conversations,activeChats,chatListOpen,setChatListOpen,newConversation,chooseConversation,renameConversation,deleteConversation,deletedNotice,setDeletedNotice,undoDelete,chatRestored,trashVersion,historyReady,chatPending,chatAgent,chatMode,setChatMode,messages,thread,switchThread,openPrivate,draft,setDraft,setCaret,selectedModel,setSelectedModel,effortPicker,setEffortPicker,modelPicker,setModelPicker,choice,setChoice,input,mirror,picker,agentNames,suggestions,targeted,activeModels,activeEfforts,address,selectModel,selectEffort,send,attachments,copying,addFiles,removeAttachment,attachable};
}
export function AgentsChat({headerAction,isDeletedAgent,agentProvider,composerHint,composerTabs,messageFooter,notices,pendingTail,t,language,chat,catalog:providerCatalog,catalogError:providerErrors,agents:departmentAgents,active,problem,showNerdMetrics}:{showNerdMetrics:boolean;t:UIStrings;language:Language;chat:ReturnType<typeof useAgentChat>;catalog:Record<CatalogKey,ModelChoice[]>;catalogError:Partial<Record<CatalogKey,string>>;agents:DepartmentAgent[];active:boolean;problem:string;
  /** Phase E: messages of agents deleted for good keep their name and are labelled "deleted agent". */
  isDeletedAgent?:(id:AgentId)=>boolean;
  /** Provider of an agent that is no longer in this department (moved or in the lobby); the id is shown otherwise. */
  agentProvider?:(id:AgentId)=>string|undefined;
  /** Button at the end of the header (expand the chat to the whole window). */
  headerAction?:React.ReactNode;
  /** Notices shown above the composer (file approvals). */
  notices?:React.ReactNode;
  /** The last item of the general chat's messages while something answers outside this chat's own turn (the coordinator).
   * `key` changes when it appears or goes away, so the list scrolls to it. */
  pendingTail?:{key:string;node:React.ReactNode}|null;
  /** Discreet line under the composer (who a message without @mention goes to, phase D.1). */
  composerHint?:React.ReactNode;
  /** Shown right above the composer in the general chat (flow mode tabs). */
  composerTabs?:React.ReactNode;
  /** Extra content under a message (e.g. buttons to open the files an agent referenced). */
  messageFooter?:(m:ChatMessage)=>React.ReactNode}){
  const agents=departmentAgents.map(agent=>agent.id);
  const catalog=Object.fromEntries(departmentAgents.map(agent=>[agent.id,providerCatalog[catalogKey(agent)]]));
  const catalogError=Object.fromEntries(departmentAgents.map(agent=>[agent.id,providerErrors[catalogKey(agent)]]));
  const {queued,cancelQueued,sendQueuedNow,stop,stopping,canSteer,defaultModels,defaultEfforts,conversations,activeChats,chatListOpen,setChatListOpen,newConversation,chooseConversation,historyReady,chatPending,chatMode,setChatMode,messages,thread,switchThread,openPrivate,draft,setDraft,setCaret,selectedModel,setSelectedModel,effortPicker,setEffortPicker,modelPicker,setModelPicker,choice,setChoice,input,mirror,picker,agentNames,suggestions,targeted,activeModels,activeEfforts,address,selectModel,selectEffort,send,attachments,copying,addFiles,removeAttachment,attachable,pages,loadOlder,loadWholeChat}=chat;
  const drop=useFileDrop({enabled:attachable&&historyReady&&!!activeChats[thread]&&!active&&!(chatPending&&!canSteer),onFiles:addFiles});
  const messagesViewport=useRef<HTMLDivElement>(null);
  // Per-message actions: copy the original text (markdown, not the rendered HTML) and quote it in the composer.
  const [copied,setCopied]=useState<number|null>(null);
  /** Writes to the clipboard (with the old textarea way when the async API is not allowed); false if both fail. */
  async function toClipboard(text:string){
    let ok=false;
    try{if(navigator.clipboard&&window.isSecureContext){await navigator.clipboard.writeText(text);ok=true}}catch{ok=false}
    if(!ok){const area=document.createElement("textarea");area.value=text;area.setAttribute("readonly","");area.style.position="fixed";area.style.opacity="0";document.body.appendChild(area);area.select();try{ok=document.execCommand("copy")}catch{ok=false}area.remove()}
    return ok;
  }
  async function copyText(text:string,index:number){
    let ok=false;
    try{if(navigator.clipboard&&window.isSecureContext){await navigator.clipboard.writeText(text);ok=true}}catch{ok=false}
    if(!ok){const area=document.createElement("textarea");area.value=text;area.setAttribute("readonly","");area.style.position="fixed";area.style.opacity="0";document.body.appendChild(area);area.select();try{ok=document.execCommand("copy")}catch{ok=false}area.remove()}
    if(ok){setCopied(index);window.setTimeout(()=>setCopied(current=>current===index?null:current),1500)}
    else window.prompt(language==="es"?"Copia el texto:":"Copy the text:",text);
  }
  function quote(m:{role:string;agentName:string;text:string},card:HTMLElement|null){
    const selection=window.getSelection();
    const picked=selection&&!selection.isCollapsed&&card&&selection.anchorNode&&card.contains(selection.anchorNode)&&card.contains(selection.focusNode)?selection.toString().trim():"";
    const name=m.role==="user"?(language==="es"?"Tú":"You"):m.agentName.charAt(0).toUpperCase()+m.agentName.slice(1);
    const attribution=m.role==="user"?(language==="es"?"Tú escribiste:":"You wrote:"):`${name} ${language==="es"?"dijo:":"said:"}`;
    chat.quoteMessage({author:name,attribution,text:picked||(splitQuote(m.text)?.body||m.text)});
  }
  // Highlighting uses the same mention rule as sending (composer.ts), so what is coloured is who receives the message.
  const privateAgent=thread==="general"?undefined:thread;
  const providerOf=(agent:AgentId)=>{const found=departmentAgents.find(x=>x.id===agent);return found?providerKey(found):""};
  const highlight=(segments:Segment[])=>segments.map((piece,i)=>piece.kind==="plain"?piece.text:<span key={i} className={piece.kind==="mention"?`command-agent provider-${providerOf(piece.agent!)}`:piece.kind==="invalid"||piece.kind==="refMissing"?"command-invalid":"command-ref"} title={piece.kind==="invalid"?(language==="es"?"No es un agente de este departamento o ya hay otro destinatario":"Not an agent of this department, or another agent is already the recipient"):piece.kind==="refMissing"?(language==="es"?"No existe en las carpetas del departamento":"Not found in the department folders"):undefined}>{piece.text}</span>);
  // Sent messages: existing references become chips (icon + name, path in the tooltip); the rest is highlighted as before.
  const refs=chat.refs;
  const historyHighlight=(segments:Segment[])=>segments.map((piece,i)=>piece.kind==="ref"||piece.kind==="refMissing"?<ReferenceChip key={i} piece={piece} refs={refs} language={language}/>:<React.Fragment key={i}>{highlight([piece])}</React.Fragment>);
  // "Jean - Codex is responding…": who is answering right now (one reply at a time).
  const responder=departmentAgents.find(agent=>agent.id===chat.chatAgent);
  const respondingLabel=t.responding.replace("{agent}",responder?responder.name.charAt(0).toUpperCase()+responder.name.slice(1):"?").replace("{provider}",responder?providerLabel(responder):"");
  const visibleMessages=messages.filter(message=>message.thread===activeChats[thread]);
  // ArrowUp / ArrowDown recall what was sent in this chat (shell / Slack style): newest first, the unsent draft comes back past the newest.
  const recall=useRef<{index:number;draft:string}>({index:-1,draft:""});
  const sentHistory=visibleMessages.filter(m=>m.role==="user"&&!m.failed).map(m=>splitQuote(m.text)?.body??m.text);
  useEffect(()=>{recall.current={index:-1,draft:""}},[thread,activeChats[thread]]);
  function recallMessage(e:React.KeyboardEvent<HTMLTextAreaElement>){
    const box=e.currentTarget;
    if(e.shiftKey||e.altKey||e.ctrlKey||e.metaKey||box.selectionStart!==box.selectionEnd)return false;
    const caret=box.selectionStart,state=recall.current;
    const onFirst=!draft.slice(0,caret).includes("\n"),onLast=!draft.slice(caret).includes("\n");
    let next:number|null=null;
    if(e.key==="ArrowUp"&&sentHistory.length&&onFirst){
      if(state.index+1<sentHistory.length){next=state.index+1;if(state.index<0)state.draft=draft}else return true;
    }else if(e.key==="ArrowDown"&&state.index>=0&&onLast){next=state.index-1}
    else return false;
    e.preventDefault();
    state.index=next;
    const value=next<0?state.draft:sentHistory[sentHistory.length-1-next];
    setDraft(value);setSelectedModel(null);setModelPicker(false);setEffortPicker(false);setChoice(0);
    chat.placeCaret(value.length);
    return true;
  }
  // "⋯" menu > Copy whole chat: this conversation as Markdown (author, time, full text including handoff instructions).
  const currentConversation=chat.conversations.find(c=>c.id===activeChats[thread]);
  const chatTitle=thread==="general"?t.generalChat:`${t.privateChatWith} ${agentNames[thread]}`;
  const exportTitle=()=>currentConversation&&currentConversation.title.toLowerCase()!==chatTitle.toLowerCase()?`${chatTitle} · ${currentConversation.title}`:chatTitle;
  /** Messages for copy / download: the whole chat from the engine, not just the pages loaded here. null when it could not be read. */
  const exportMessages=async()=>{const id=activeChats[thread];const all=id?await loadWholeChat(id):[];return all&&all.map(m=>({role:m.role,agentName:m.agentName,text:m.failed?localizeMessage(m.text,language):m.text,createdAt:m.createdAt,failed:m.failed,flowId:m.flowId,flowStep:m.flowStep,provider:m.role==="assistant"?PROVIDER_NAMES[providerOf(m.agent)]:undefined}))};
  async function copyWholeChat(){
    const exported=await exportMessages();if(!exported)return false;
    const text=chatMarkdown({title:exportTitle(),es:language==="es",now:Date.now(),messages:exported});
    const ok=await toClipboard(text);
    if(!ok)window.prompt(language==="es"?"Copia el texto:":"Copy the text:",text);
    return ok;
  }
  async function downloadWholeChat(){
    const exported=await exportMessages();if(!exported)return false;
    const now=Date.now(),title=exportTitle();
    const text=chatMarkdown({title,es,now,messages:exported});
    const url=URL.createObjectURL(new Blob([text],{type:"text/markdown;charset=utf-8"}));
    const link=document.createElement("a");link.href=url;link.download=chatFileName(title,now);document.body.append(link);link.click();link.remove();
    window.setTimeout(()=>URL.revokeObjectURL(url),10_000);
    return true;
  }
  const es=language==="es";
  const [infoOpen,setInfoOpen]=useState(false);
  // Height of the messages area chosen by dragging the handle under it (remembered); null = the stylesheet's size.
  const [messagesHeight,setMessagesHeight]=useState<number|null>(()=>{try{const v=Number(localStorage.getItem(MESSAGES_KEY));return v>=MIN_MESSAGES&&v<=MAX_MESSAGES?v:null}catch{return null}});
  useEffect(()=>{try{if(messagesHeight===null)localStorage.removeItem(MESSAGES_KEY);else localStorage.setItem(MESSAGES_KEY,String(Math.round(messagesHeight)))}catch{/* storage unavailable */}},[messagesHeight]);
  const resizing=useRef<{y:number;height:number}|null>(null);
  // New messages scroll to the bottom; older ones loaded above keep what is being read where it is.
  const keepScroll=useRef<{height:number;top:number}|null>(null);
  useLayoutEffect(()=>{
    const viewport=messagesViewport.current;if(!viewport)return;
    const keep=keepScroll.current;keepScroll.current=null;
    viewport.scrollTop=keep?keep.top+(viewport.scrollHeight-keep.height):viewport.scrollHeight;
  },[messages,chatPending,thread,pendingTail?.key]);
  const activeConversation=activeChats[thread];
  const pageState=activeConversation?pages[activeConversation]:undefined;
  async function showEarlier(){
    const viewport=messagesViewport.current;if(!activeConversation||!pageState?.hasMore||pageState.loading)return;
    keepScroll.current=viewport?{height:viewport.scrollHeight,top:viewport.scrollTop}:null;
    if(!await loadOlder(activeConversation))keepScroll.current=null;
  }
  return <section className={"chat-panel"+(messagesHeight?" messages-sized":"")+(drop.over?" is-drop":"")} aria-label={chatTitle} {...drop.props}><div className="chat-header chat-header-compact">
          <div className="chat-header-top">
            <h2>{chatTitle}</h2>
            <span className={"chat-mode-pill mode-"+chatMode} title={chatMode==="live"?t.realUsage:t.simulationNoUsage}>{chatMode==="live"?(es?"Real":"Live"):(es?"Simulado":"Simulated")}</span>
            <button type="button" className="chat-info-button" aria-expanded={infoOpen} aria-controls="chat-info" title={es?"Cómo funciona este chat":"How this chat works"} aria-label={es?"Cómo funciona este chat":"How this chat works"} onClick={()=>setInfoOpen(!infoOpen)}>i</button>
            <div className="chat-header-tools">
              <ConversationDrawer language={language} categories={["general",...agents]} categoryLabel={c=>c==="general"?t.generalChat:`@- ${agentNames[c]}`} conversations={conversations} isActive={(c,id)=>activeChats[c]===id&&thread===c} runningId={chat.runningConversation} disabled={chatPending||active} open={chatListOpen} setOpen={setChatListOpen} onNew={c=>void newConversation(c)} onChoose={chooseConversation} onRename={chat.renameConversation} onDelete={chat.deleteConversation}/>
              <ChatMenu label={es?"Más opciones del chat":"More chat options"} footer={<small>{t.chatDisclaimer}</small>} items={[
                ...(simulationAvailable?[
                  {id:"mode-simulated",group:t.mode,label:t.simulationNoUsage,checked:chatMode==="simulated",disabled:chatPending,run:()=>{setChatMode("simulated");return false}},
                  {id:"mode-live",group:t.mode,label:t.realUsage,checked:chatMode==="live",disabled:chatPending,run:()=>{setChatMode("live");return false}},
                ]:[]),
                {id:"copy-all",label:es?"Copiar chat completo":"Copy whole chat",disabled:visibleMessages.length===0&&!pageState?.hasMore,done:es?"Chat copiado":"Chat copied",run:copyWholeChat},
                {id:"download-all",label:es?"Descargar historial (.md)":"Download history (.md)",disabled:visibleMessages.length===0&&!pageState?.hasMore,done:es?"Historial descargado":"History downloaded",run:downloadWholeChat}]}/>
              {headerAction}
            </div>
          </div>
          {infoOpen&&<div id="chat-info" className="chat-info"><p>{thread==="general"?t.chatHint:t.privateChatHint}</p><p>{t.chatDisclaimer}</p></div>}
          <div data-tour="chats" className="chat-conversation-switch" role="group" aria-label={t.chatConversations}><button type="button" className="compact" aria-pressed={thread==="general"} disabled={chatPending||active} onClick={()=>switchThread("general")}>{t.generalChat}</button>{agents.map(agent=><button type="button" className="compact" key={agent} aria-pressed={thread===agent} disabled={chatPending||active} onClick={()=>switchThread(agent)}>@{agentNames[agent]}</button>)}</div>
        </div>
        <div ref={messagesViewport} className="chat-messages" aria-live="polite" style={messagesHeight?{height:messagesHeight,maxHeight:"none"}:undefined} onScroll={e=>{if(e.currentTarget.scrollTop<48&&pageState?.hasMore&&!pageState.loading&&!pageState.failed)void showEarlier()}}>{pageState?.hasMore&&<button type="button" className={"load-earlier"+(pageState.failed?" is-error":"")} disabled={pageState.loading} onClick={()=>void showEarlier()}>{pageState.loading?t.loadingEarlier:pageState.failed?t.loadEarlierFailed:t.loadEarlier}</button>}{visibleMessages.length===0?(pageState?.loaded&&<p className="empty-chat">{thread==="general"?t.emptyChat:t.privateChatEmpty}</p>):visibleMessages.map((m,i)=><div key={i} data-flow={m.flowId} className={"chat-message "+(m.role==="user"?"from-user":"from-agent")+(m.steer?" is-steer":"")}><strong>{m.role==="user"?(m.flowId?`${t.you} → ${language==="es"?"Flujo":"Flow"}`:`${t.you} → @${m.agentName}`):`@${m.agentName}`}{m.flowStep!=null&&<span className="flow-message-step"> · {language==="es"?"paso":"step"} {m.flowStep}</span>}{m.steer&&<span className="steer-tag" title={es?"Enviado mientras el agente respondía; lo leyó dentro del mismo turno":"Sent while the agent was answering; it read it within the same turn"}>↪ {es?"indicación durante el turno":"mid-turn indication"}</span>} <small>{m.flowId&&m.role==="user"?null:<>· {(()=>{const found=departmentAgents.find(agent=>agent.id===m.agent);return found?<>{providerLabel(found)}{viaPlatform(found,language)&&<span className="provider-via"> ({viaPlatform(found,language)})</span>}</>:null})()??(isDeletedAgent?.(m.agent)?<span className="deleted-agent-tag">{language==="es"?"agente eliminado":"deleted agent"}</span>:agentProvider?.(m.agent)??m.agent)} </>}· {m.mode==="live"?t.live:t.simulated} · {t.requestedModel}: {modelDisplay(m.model)??t.clientDefaultUnknown} {agentProvider?.(m.agent)!=="antigravity"&&providerOf(m.agent)!=="ollama"&&<> · {t.thinkingLevel}: {m.effort??t.clientDefaultUnknown}</>}</small></strong>{m.role==="assistant"&&!m.failed?<AgentReply text={m.text} language={language}/>:(m.failed?<p className="error">{localizeMessage(m.text,language)}</p>:(()=>{const parts=splitQuote(m.text);return <>{parts&&<blockquote className="message-quote">{parts.attribution&&<span className="message-quote-author">{parts.attribution}</span>}<span className="message-quote-text">{parts.quoted}</span></blockquote>}<p>{historyHighlight(tokenize(parts?parts.body:m.text,agents,agentNames,{fixedAgent:privateAgent,refs:refs.status}))}</p></>})())}{showNerdMetrics&&m.role==="assistant"&&!m.failed&&(m.run||m.mode==="simulated")?<RunDetails run={m.run} simulated={m.mode==="simulated"} language={language}/>:showNerdMetrics&&m.role==="assistant"&&!m.failed&&m.elapsedMs!==undefined&&<div className="chat-metrics"><span>{t.responseTime}: {elapsedLabel(m.elapsedMs)}</span><span>{t.tokensIn}: {m.usage?.input_tokens??t.usageUnavailable}</span><span>{t.tokensOut}: {m.usage?.output_tokens??t.usageUnavailable}</span>{m.usage?.cached_input_tokens!=null&&<span>{t.tokensCached}: {m.usage.cached_input_tokens}</span>}{m.usage?.cache_creation_input_tokens!=null&&<span>{t.tokensCacheWrite}: {m.usage.cache_creation_input_tokens}</span>}</div>}{m.role==="assistant"&&!m.failed&&messageFooter?.(m)}{!m.failed&&<div className="message-actions" role="group" aria-label={language==="es"?"Acciones del mensaje":"Message actions"}><button type="button" className="message-action" title={copied===i?(language==="es"?"Copiado":"Copied"):(language==="es"?"Copiar":"Copy")} aria-label={copied===i?(language==="es"?"Copiado":"Copied"):(language==="es"?"Copiar mensaje":"Copy message")} onClick={()=>void copyText(m.text,i)}>{copied===i?<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>:<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/></svg>}{copied===i&&<span className="message-action-note">{language==="es"?"Copiado":"Copied"}</span>}</button><button type="button" className="message-action" title={language==="es"?"Citar (o solo lo seleccionado)":"Quote (or just the selection)"} aria-label={language==="es"?"Citar mensaje":"Quote message"} disabled={chatPending||active} onMouseDown={e=>e.preventDefault()} onClick={e=>quote(m,e.currentTarget.closest(".chat-message"))}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M10 11H6a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1v5c0 3-1.5 5-4 6"/><path d="M19 11h-4a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h3a1 1 0 0 1 1 1v5c0 3-1.5 5-4 6"/></svg></button></div>}</div>)}{chatPending&&<p>{respondingLabel}</p>}{thread==="general"&&pendingTail?.node}</div>
        <div className="chat-resize" role="separator" aria-orientation="horizontal" tabIndex={0} aria-label={es?"Cambiar el alto de los mensajes":"Resize the messages area"} aria-valuemin={MIN_MESSAGES} aria-valuemax={MAX_MESSAGES} aria-valuenow={messagesHeight??undefined}
          title={es?"Arrastra para cambiar el alto (doble clic: tamaño normal)":"Drag to resize (double-click: normal size)"}
          onPointerDown={e=>{e.currentTarget.setPointerCapture(e.pointerId);resizing.current={y:e.clientY,height:messagesViewport.current?.getBoundingClientRect().height??300}}}
          onPointerMove={e=>{if(!resizing.current||!e.currentTarget.hasPointerCapture(e.pointerId))return;setMessagesHeight(clampMessages(resizing.current.height+e.clientY-resizing.current.y))}}
          onPointerUp={()=>{resizing.current=null}} onDoubleClick={()=>setMessagesHeight(null)}
          onKeyDown={e=>{if(e.key!=="ArrowUp"&&e.key!=="ArrowDown")return;e.preventDefault();const now=messagesViewport.current?.getBoundingClientRect().height??messagesHeight??300;setMessagesHeight(clampMessages(now+(e.key==="ArrowDown"?40:-40)))}}/>
        {notices}
        {problem&&<p role="alert" className="error">{localizeMessage(problem,language)}</p>}
        {chat.quote&&<div className="quote-bar" role="group" aria-label={language==="es"?`Citando a ${chat.quote.author}`:`Quoting ${chat.quote.author}`} onKeyDown={e=>{if(e.key==="Escape"){e.preventDefault();chat.setQuote(null);input.current?.focus()}}}><svg className="quote-bar-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M9 14L4 9l5-5"/><path d="M4 9h10a6 6 0 0 1 6 6v5"/></svg><strong>{chat.quote.author}</strong><span className="quote-bar-text" title={chat.quote.text}>{chat.quote.text.replace(/\s+/g," ")}</span><button type="button" className="quote-bar-close" aria-label={language==="es"?"Quitar cita":"Remove quote"} title={language==="es"?"Quitar cita (Esc)":"Remove quote (Esc)"} onClick={()=>{chat.setQuote(null);input.current?.focus()}}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18"/></svg></button></div>}
        {chat.deletedNotice&&<p className="chat-toast" role="status"><span>{es?`«${chat.deletedNotice.title}» se movió a la papelera.`:`“${chat.deletedNotice.title}” was moved to the trash.`}</span><button type="button" className="chat-toast-undo" onClick={()=>void chat.undoDelete()}>{es?"Deshacer":"Undo"}</button><button type="button" className="chat-toast-close" aria-label={es?"Cerrar aviso":"Dismiss"} onClick={()=>chat.setDeletedNotice(null)}>×</button></p>}
        {thread==="general"&&composerTabs}
        {(()=>{const waiting=queued.filter(item=>item.origin===chat.departmentId_&&item.conversationId===activeChats[thread]);return waiting.length>0&&<ul className="queued-list" aria-label={es?"Mensajes en cola":"Queued messages"}>{waiting.map(item=><li key={item.id}><span className="queued-tag">{es?"En cola":"Queued"}</span><span className="queued-text" title={item.text}>{item.text.replace(/\s+/g," ")}</span>{!chatPending&&<button type="button" className="compact" onClick={()=>sendQueuedNow(item.id)}>{es?"Enviar ahora":"Send now"}</button>}<button type="button" className="quote-bar-close" aria-label={es?"Quitar de la cola":"Remove from queue"} title={es?"Quitar de la cola":"Remove from queue"} onClick={()=>cancelQueued(item.id)}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18"/></svg></button></li>)}{chatPending&&<li className="queued-note">{es?"Se enviarán cuando el agente termine.":"They will be sent when the agent finishes."}</li>}</ul>})()}
        <div className="composer"><ReferenceList refs={refs} language={language} onPick={chat.pickReference}/>{suggestions.length>0&&<div className="suggestions" role="listbox" aria-label={t.availableList}>{suggestions.map((agent,i)=><button type="button" role="option" aria-selected={i===choice%suggestions.length} key={agent} onMouseDown={e=>e.preventDefault()} onClick={()=>address(agent)}><span className="suggestion-name">@{agentNames[agent]}</span>{(()=>{const info=departmentAgents.find(x=>x.id===agent);return info&&<small className={`suggestion-provider provider-${providerKey(info)}`}>{providerLabel(info)}{info.defaultModel&&<span className="suggestion-model"> · {modelDisplay(info.defaultModel)}</span>}</small>})()}</button>)}</div>}
        {modelPicker&&targeted&&<div ref={picker} className="model-suggestions" role="listbox" aria-label={`${t.modelSetting}: ${agentNames[targeted]}`}><small>{t.messageModelHint}</small>{activeModels.map((model,i)=><button type="button" role="option" aria-selected={i===choice%Math.max(activeModels.length,1)} key={model.id} onMouseDown={e=>e.preventDefault()} onClick={()=>selectModel(targeted,model.id)}>{model.label} <small>{model.id}</small></button>)}{!activeModels.length&&<small>{catalogError[targeted]?localizeMessage(catalogError[targeted]!,language):t.loadingModels}</small>}</div>}
        {effortPicker&&selectedModel&&activeEfforts.length>0&&<div ref={picker} className="model-suggestions" role="listbox" aria-label={t.thinkingLevel}><small>{t.effortHint}</small>{activeEfforts.map((level,i)=><button type="button" role="option" aria-selected={i===choice%activeEfforts.length} key={level} onMouseDown={e=>e.preventDefault()} onClick={()=>selectEffort(selectedModel.agent,selectedModel.id,level)}>@{level}</button>)}</div>}
        {targeted&&agents.includes(targeted)&&(()=>{const es=language==="es";const model=selectedModel?.id??defaultModels[targeted];const level=selectedModel?(selectedModel.effort??(selectedModel.id===defaultModels[targeted]?defaultEfforts[targeted]:undefined)):defaultEfforts[targeted];const prevent=(e:React.MouseEvent)=>e.preventDefault();const known=selectedModel?undefined:(model?catalog[targeted].find(m=>m.id===model):catalog[targeted].find(m=>m.isDefault));const shown=model??known?.label??t.clientDefaultUnknown;return <div className="model-bar" role="group" aria-label={`${t.modelSetting}: ${agentNames[targeted]}`}><span className={`command-agent provider-${providerOf(targeted)}`}>@{agentNames[targeted]}</span><button type="button" className={"model-chip"+(selectedModel?" is-set":"")} aria-haspopup="listbox" aria-expanded={modelPicker} title={`${t.modelSetting}: ${shown}`} aria-label={`${t.modelSetting}: ${shown}`} onMouseDown={prevent} onClick={()=>{setEffortPicker(false);setModelPicker(v=>!v);setChoice(0)}}>{selectedModel?selectedModel.id:(known?known.label:(es?"Modelo":"Model"))} ▾</button>{providerOf(targeted)!=="antigravity"&&<button type="button" className={"model-chip"+(selectedModel?.effort?" is-set":"")} aria-haspopup="listbox" aria-expanded={effortPicker} disabled={!model} aria-label={`${t.thinkingLevel}: ${level??t.clientDefaultUnknown}`} title={model?`${t.thinkingLevel}: ${level??t.clientDefaultUnknown}`:(es?"Elige primero un modelo":"Choose a model first")} onMouseDown={prevent} onClick={()=>{if(!selectedModel&&model)setSelectedModel({agent:targeted,id:model});setModelPicker(false);setEffortPicker(v=>!v);setChoice(0)}}>{selectedModel?.effort??(es?"Pensamiento":"Thinking")} ▾</button>}{selectedModel&&<button type="button" className="model-chip" title={es?"Usar el modelo y nivel por defecto":"Use default model and level"} aria-label={es?"Restablecer modelo y nivel":"Reset model and level"} onMouseDown={prevent} onClick={()=>{setSelectedModel(null);setModelPicker(false);setEffortPicker(false)}}>✕</button>}</div>})()}
        <AttachmentCards items={attachments} progress={copying} language={language} onRemove={removeAttachment}/><div className={"composer-input has-attach"}><AttachButton language={language} disabled={!attachable||!historyReady||!activeChats[thread]||active||(chatPending&&!canSteer)} onFiles={addFiles}/><div className="composer-mirror" aria-hidden="true" ref={mirror}>{highlight(tokenize(draft,agents,agentNames,{fixedAgent:privateAgent,refs:refs.status}))}{"\n"}</div><textarea ref={input} value={draft} disabled={!historyReady||!activeChats[thread]} readOnly={(chatPending&&!canSteer)||active} aria-busy={chatPending||active} maxLength={4010} placeholder={canSteer?(es?`Escribe una indicación para ${agentNames[thread]} mientras trabaja…`:`Type an indication for ${agentNames[thread]} while it works…`):thread==="general"?t.messagePlaceholder:t.privateChatPlaceholder.replace("{agent}",agentNames[thread])} aria-autocomplete="list" aria-expanded={refs.open} aria-controls={refs.open?"ref-suggestions":undefined} aria-activedescendant={refs.open&&refs.items.length?`ref-option-${refs.choice}`:undefined} aria-label={t.messageLabel} onScroll={e=>{if(mirror.current){mirror.current.scrollTop=e.currentTarget.scrollTop;mirror.current.scrollLeft=e.currentTarget.scrollLeft}}} onSelect={e=>setCaret(e.currentTarget.selectionStart)} onChange={e=>{const value=e.target.value;recall.current={index:-1,draft:""};setDraft(value);setCaret(e.target.selectionStart);setChoice(0);setModelPicker(false);setEffortPicker(false);}} onKeyDown={e=>{if(refs.open){const items=refs.items;const current=items[refs.choice];if(items.length&&e.key==="ArrowDown"){e.preventDefault();refs.setChoice(i=>(i+1)%items.length);return}if(items.length&&e.key==="ArrowUp"){e.preventDefault();refs.setChoice(i=>(i+items.length-1)%items.length);return}if(current&&(e.key==="Enter"||e.key==="Tab")&&!e.shiftKey){e.preventDefault();chat.pickReference(current,false);return}if(current?.kind==="dir"&&e.key==="ArrowRight"&&e.currentTarget.selectionStart===e.currentTarget.selectionEnd){e.preventDefault();chat.pickReference(current,true);return}if(e.key==="Escape"){e.preventDefault();refs.dismiss();return}}const n=suggestions.length||activeModels.length||activeEfforts.length;if(n&&e.key==="ArrowDown"){e.preventDefault();setChoice(i=>(i+1)%n)}else if(n&&e.key==="ArrowUp"){e.preventDefault();setChoice(i=>(i+n-1)%n)}else if(suggestions.length&&(e.key==="Tab"||e.key==="Enter")){e.preventDefault();address(suggestions[choice%suggestions.length])}else if(modelPicker&&targeted&&activeModels.length&&(e.key==="Tab"||e.key==="Enter")){e.preventDefault();selectModel(targeted,activeModels[choice%activeModels.length].id)}else if(effortPicker&&selectedModel&&activeEfforts.length&&(e.key==="Tab"||e.key==="Enter")){e.preventDefault();selectEffort(selectedModel.agent,selectedModel.id,activeEfforts[choice%activeEfforts.length])}else if(e.key==="Escape"){if(!modelPicker&&!effortPicker&&chat.quote)chat.setQuote(null);setModelPicker(false);setEffortPicker(false)}else if((e.key==="ArrowUp"||e.key==="ArrowDown")&&recallMessage(e)){/* handled */}else if(e.key==="Enter"&&!e.shiftKey){e.preventDefault();if((!chatPending||canSteer)&&!active){recall.current={index:-1,draft:""};void send()}}}}/></div>{chatPending&&!active&&chat.chatAgent?<>{canSteer&&draft.trim()!==""&&<button type="button" className="composer-send" aria-label={es?"Enviar indicación":"Send indication"} title={es?"Enviar indicación (Enter)":"Send indication (Enter)"} onMouseDown={e=>e.preventDefault()} onClick={()=>{recall.current={index:-1,draft:""};void send();input.current?.focus()}}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 19V5"/><path d="M5 12l7-7 7 7"/></svg></button>}<button type="button" className="composer-send is-busy is-stop" disabled={stopping} aria-label={stopping?(es?"Deteniendo…":"Stopping…"):(es?"Detener respuesta":"Stop reply")} title={es?"Detener la respuesta del agente":"Stop the agent's reply"} onClick={stop}><svg viewBox="0 0 24 24" aria-hidden="true"><rect x="7" y="7" width="10" height="10" rx="2"/></svg></button></>:chatPending||active?<button type="button" className="composer-send is-busy" disabled aria-label={es?"Trabajando…":"Working…"} title={es?"Un flujo está trabajando":"A flow is working"}><svg viewBox="0 0 24 24" aria-hidden="true"><rect x="7" y="7" width="10" height="10" rx="2"/></svg></button>:<button type="button" className="composer-send" disabled={!historyReady||!activeChats[thread]||(!draft.trim()&&attachments.length===0)} aria-label={t.send} title={t.send} onMouseDown={e=>e.preventDefault()} onClick={()=>{recall.current={index:-1,draft:""};void send();input.current?.focus()}}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 19V5"/><path d="M5 12l7-7 7 7"/></svg></button>}</div>
        <ReferenceNotes refs={refs} language={language}/>
        {thread==="general"&&<div className="flow-hint-slot">{chat.flowBound&&composerHint}</div>}
      </section>;
}
