import {MigrationReview} from "../modules/migration";
import React,{useCallback,useEffect,useRef,useState} from "react";
import {createRoot} from "react-dom/client";
import {invoke,isTauri} from "@tauri-apps/api/core";
import {startWebSession} from "./session";
import {AppUpdates} from "../modules/app-updates/ui/AppUpdates";
import {UndoButton} from "../modules/agent-files/ui/UndoDialog";
import {ReportBugToggle} from "../modules/settings/ui/ReportBug";
import {DEFAULT_DEPARTMENT,PROVIDERS,type CatalogKey,type Runtime,type DepartmentAgent,type DepartmentInfo,type Language,type Provider,type ModelChoice} from "./types";
import * as transport from "./transport";
import {messages as translations,departmentDisplayName} from "./i18n";
import {ollamaErrorText,useOllamaStatus} from "../modules/ollama";
import {AddAgentSlot,Department,DepartmentQuickSettings,DepartmentSwitcher,DepartmentTeam,useDepartmentMenu,useProviderUsage} from "../modules/virtual-department";
import {insertReference} from "../modules/agents-chat/ui/composer";
import {AgentsChat,useAgentChat,cleanAgentName,validAgentName,sameAgentName} from "../modules/agents-chat";
import {AgentInstructionsEditor,DeleteAgentDialog,DepartmentFolders,Settings,useSettings,type SettingsSection} from "../modules/settings";
import {AgentSkillsEditor,DepartmentSkillsEditor} from "../modules/agent-skills";
import {GuardrailsEditor} from "../modules/guardrails";
import {ApprovalBubble,ApprovalNotices,FileActivity,approvalSentence,requestOpenApproval,useFileApprovals} from "../modules/agent-files";
import {McpSceneSummary} from "../modules/app-mcps";
import {GitChanges,WorkContextSelector,WorktreesManager,gitTabLabel,useSourceKinds,worktreesTabLabel} from "../modules/git";
import {QuickInfo,TasksDrawer,TasksToggle,appendDraft} from "../modules/tasks";
import {DashboardToggle,DashboardView} from "../modules/dashboard";
import {useDesktopNotifications,notificationPrefs,onNotificationPrefs,enabledEventNames} from "../modules/notifications";
import {announceDataChanged} from "./dataChanged";
import {InboundIndicator,waitingIn,useInboundNotifications,useInboundOverview} from "../modules/inbound-mcp";
import {BottomPanel} from "../modules/terminal";
import {OutputLog,useAgentOutput,outputLogLines} from "../modules/agent-output";
import {AppTour,type AppTourStep} from "./AppTour";
import {ChatDelivery,StatusDock,DraftPlanDock,BlockerDock,CHAT_QUESTION,FlowHint,FlowOrder,FlowOrderFor,FlowSceneBanner,FlowSceneDelivery,FlowSceneFailure,ReplyReferences,SceneBubbleStack,SceneTurnBadge,SceneTurnMenuItem,flowErrorText,isDeliveryMessage,scrollChatToEnd,turnNote,useDelivery,failedStepAgents,useFlow,useSceneTurns,useDepartmentsStatus,DepartmentSignalBadge,DepartmentAttentionDot,OtherDepartmentsSign,FlowModeTabs,CoordinatorBadge,CoordinatorBubble,CoordinatorTyping,CoordinatorMenuItem,CoordinatorSlot,PlanCard,CHAT_PLAN_CARD,coordinatorNote,messageRoute,needsAttention} from "../modules/agent-flow";
import {usePanelFocus,PanelFocusButton,HiddenPanelTab} from "./panelFocus";
import "./style.css";
import "./resizable-drawers.css";
import "./hybrid.css";
import "./design-tokens.css";
import "./panels.css";
import {ExplorerToggle,FileExplorer} from "../modules/file-explorer";

function App(){
  const {language,setLanguage,theme,themePref,setThemePref,showNerdMetrics,setShowNerdMetrics,uiScale,setUiScale,fontChoice,setFontChoice}=useSettings();
  const t=translations[language];
  // The tray and the toasts of the background run (desktop) use the language of the window.
  useEffect(()=>{if(isTauri())void invoke("set_background_language",{language}).catch(()=>{})},[language]);
  // The notifications switch of the settings also gates the engine's start notice while the window is hidden.
  useEffect(()=>{if(!isTauri())return;const send=()=>{void invoke("set_background_notify",{enabled:notificationPrefs().enabled}).catch(()=>{})};send();return onNotificationPrefs(send)},[]);
  // Same for the sound: the engine plays it with the toast it sends while the window is in the tray.
  useEffect(()=>{if(!isTauri())return;const send=()=>{void invoke("set_background_sound",{enabled:notificationPrefs().sound}).catch(()=>{})};send();return onNotificationPrefs(send)},[]);
  // The kinds of notice the user left on: the engine's toasts follow the same switches as the page.
  useEffect(()=>{if(!isTauri())return;const send=()=>{void invoke("set_background_events",{events:enabledEventNames(notificationPrefs())}).catch(()=>{})};send();return onNotificationPrefs(send)},[]);
  // While the document is hidden the page stands down for every notice (notify.ts); the engine reads the same fact and takes over.
  useEffect(()=>{if(!isTauri())return;const send=()=>{void invoke("set_background_page_hidden",{hidden:document.visibilityState==="hidden"}).catch(()=>{})};send();document.addEventListener("visibilitychange",send);return()=>document.removeEventListener("visibilitychange",send)},[]);
  const [problem,setProblem]=useState("");
  const settingsDialog=useRef<HTMLDialogElement>(null);
  const settingsToggle=useRef<HTMLButtonElement>(null);
  const explorerToggle=useRef<HTMLButtonElement>(null);
  const [explorerOpen,setExplorerOpen]=useState(false);
  // The department's Tasks (a read-only history of its plans and flows). It shares the left edge with the explorer: one is open at a time.
  const tasksToggle=useRef<HTMLButtonElement>(null);
  const [tasksOpen,setTasksOpen]=useState(false);
  // The dashboard is a layer over the office: the office stays mounted (and inert) underneath, so nothing running is touched.
  const dashboardToggle=useRef<HTMLButtonElement>(null);
  const [dashboardOpen,setDashboardOpen]=useState(false);
  function goHome(){setDashboardOpen(false);setTasksOpen(false);setExplorerOpen(false);setMenu(null);setFocus("split")}
  // A one-off view for the Tasks drawer of the department switched to from the board (its Inbox lives in the list view).
  /** What the Tasks drawer of the NEXT department opens on: its list (the Inbox), or one task's detail (a plan to review). */
  const [tasksIntent,setTasksIntent]=useState<"list"|"queue"|{task:string}|null>(null);
  const [tasksNavigation,setTasksNavigation]=useState(0);
  const [allAgents,setAllAgents]=useState<DepartmentAgent[]>([]);
  const [agentsLoading,setAgentsLoading]=useState(true);
  const [agentError,setAgentError]=useState("");
  const [savingAgent,setSavingAgent]=useState(false);
  const savingRef=useRef(false);
  useEffect(()=>{let alive=true;transport.listDepartmentAgents().then(items=>{if(alive){setAllAgents(items);setAgentError("")}}).catch(error=>{if(alive)setAgentError(error instanceof Error?error.message:String(error))}).finally(()=>{if(alive)setAgentsLoading(false)});return()=>{alive=false}},[]);
  const [departments,setDepartments]=useState<DepartmentInfo[]>([]);
  useEffect(()=>{let alive=true;transport.listDepartments().then(items=>{if(alive)setDepartments(items)}).catch(error=>{if(alive)setAgentError(error instanceof Error?error.message:String(error))});return()=>{alive=false}},[]);
  // The engine owns which department is active; the scene and chat show only its present agents.
  const [activeDepartment,setActiveDepartment]=useState("");
  useEffect(()=>{let alive=true;transport.activeDepartment().then(id=>{if(alive)setActiveDepartment(id)}).catch(error=>{if(alive){setActiveDepartment(DEFAULT_DEPARTMENT);setAgentError(error instanceof Error?error.message:String(error))}});return()=>{alive=false}},[]);
  const agents=allAgents.filter(agent=>agent.enabled&&agent.departmentId===activeDepartment);
  const [settingsSection,setSettingsSection]=useState<SettingsSection>("general");
  function openSettings(section?:SettingsSection){if(section)setSettingsSection(section);settingsDialog.current?.showModal()}
  const nameTaken=(departmentId:string|null,name:string,except?:string)=>allAgents.some(agent=>agent.id!==except&&agent.departmentId===departmentId&&sameAgentName(agent.name,name));
  const {menu,setMenu}=useDepartmentMenu();
  const [providers,setProviders]=useState<transport.ProviderSettings[]>([]);
  useEffect(()=>{void transport.providerSettings().then(setProviders).catch(e=>setAgentError(String(e)))},[]);
  const enabledProviders=providers.filter(p=>p.enabled).map(p=>p.id);
  // One owner of the readings: the office needs its department's providers; the open dashboard adds every enabled one, without asking twice.
  const {usage,refreshUsage}=useProviderUsage(Array.from(new Set([...agents.map(agent=>agent.provider),...(dashboardOpen?enabledProviders:[])].filter(provider=>enabledProviders.includes(provider)))));
  const [catalog,setCatalog]=useState<Record<CatalogKey,ModelChoice[]>>({codex:[],claude:[],antigravity:[],ollama:[]});
  const [catalogLoading,setCatalogLoading]=useState<Partial<Record<CatalogKey,boolean>>>({});
  const [catalogError,setCatalogError]=useState<Partial<Record<CatalogKey,string>>>({});
  async function refreshModels(provider:CatalogKey){setCatalogLoading(c=>({...c,[provider]:true}));try{const models=provider==="ollama"?await localModels():await transport.models(provider);setCatalog(c=>({...c,[provider]:models}));setCatalogError(c=>({...c,[provider]:undefined}))}catch(e){setCatalogError(c=>({...c,[provider]:e instanceof Error?e.message:String(e)}))}finally{setCatalogLoading(c=>({...c,[provider]:false}))}}
  /** Installed local Ollama models as picker choices; a failure carries the sentence that says what to do (not running, none installed). */
  async function localModels():Promise<ModelChoice[]>{
    const result=await transport.ollamaModels();
    if(result.error)throw new Error(ollamaErrorText(result.error,language)??result.error);
    if(!result.models.length)throw new Error(ollamaErrorText("ollama.noModels",language)??"");
    return result.models.map(m=>({id:m.id,label:m.label,efforts:[]}));
  }
  const ollama=useOllamaStatus();
  useEffect(()=>{if(dashboardOpen)void ollama.refresh()},[dashboardOpen,ollama.refresh]);
  const hasLocalAgents=allAgents.some(agent=>agent.runtime==="ollama");
  useEffect(()=>{if(hasLocalAgents)void refreshModels("ollama")},[hasLocalAgents]);
  const loadedProviders=useRef(new Set<Provider>());
  useEffect(()=>{for(const provider of enabledProviders){if(!loadedProviders.current.has(provider)){loadedProviders.current.add(provider);void refreshModels(provider)}}for(const provider of Array.from(loadedProviders.current)){if(!enabledProviders.includes(provider))loadedProviders.current.delete(provider)}},[providers]);
  async function saveProvider(settings:transport.ProviderSettings){try{await transport.updateProviderSettings(settings);setProviders(current=>current.map(p=>p.id===settings.id?settings:p));setAgentError("")}catch(e){setAgentError(String(e))}}
  const visibleCatalog=Object.fromEntries(PROVIDERS.map(id=>{const settings=providers.find(p=>p.id===id);return [id,settings?.enabled?catalog[id].filter(model=>settings.selectedModels===null||settings.selectedModels.includes(model.id)):[]]})) as Record<CatalogKey,ModelChoice[]>;
  visibleCatalog.ollama=catalog.ollama;
  async function saveAgents(action:()=>Promise<void>):Promise<boolean>{
    if(savingRef.current)return false;
    savingRef.current=true;setSavingAgent(true);
    try{await action();setAgentError("");return true}
    catch(error){setAgentError(error instanceof Error?error.message:String(error));return false}
    finally{savingRef.current=false;setSavingAgent(false)}
  }
  async function addAgent(name:string,provider:Provider,departmentId:string|null,runtime?:Runtime,model?:string){
    name=cleanAgentName(name);
    if(nameTaken(departmentId,name)){setAgentError(t.agentNameError);return false}
    return saveAgents(async()=>{const agent=await transport.addDepartmentAgent(name,provider,departmentId,runtime,model);setAllAgents(current=>[...current,agent])});
  }
  async function moveAgent(id:string,departmentId:string|null){
    const agent=allAgents.find(item=>item.id===id);
    if(!agent)return false;
    if(nameTaken(departmentId,agent.name,id)){setAgentError(t.agentNameError);return false}
    return saveAgents(async()=>{const moved=await transport.moveDepartmentAgent(id,departmentId);setAllAgents(current=>current.map(item=>item.id===id?moved:item))});
  }
  async function duplicateAgent(id:string,departmentId:string|null,name?:string){
    const agent=allAgents.find(item=>item.id===id);
    if(!agent)return false;
    if(name!==undefined)name=cleanAgentName(name);
    if(nameTaken(departmentId,name??agent.name)){setAgentError(t.agentNameError);return false}
    return saveAgents(async()=>{const copy=await transport.duplicateDepartmentAgent(id,departmentId,name);setAllAgents(current=>[...current,copy])});
  }
  const departmentNameTaken=(name:string,except?:string)=>departments.some(department=>department.id!==except&&department.name.toLowerCase()===name.trim().toLowerCase());
  const departmentNameError=language==="es"?"Ya existe un departamento con ese nombre.":"A department with that name already exists.";
  async function createDepartment(name:string):Promise<DepartmentInfo|null>{
    if(departmentNameTaken(name)){setAgentError(departmentNameError);return null}
    let created:DepartmentInfo|null=null;
    await saveAgents(async()=>{const department=await transport.createDepartment(name);created=department;setDepartments(current=>[...current,department])});
    return created;
  }
  async function renameDepartment(id:string,name:string){
    if(departmentNameTaken(name,id)){setAgentError(departmentNameError);return false}
    return saveAgents(async()=>{const department=await transport.renameDepartment(id,name);setDepartments(current=>current.map(item=>item.id===id?department:item))});
  }
  async function deleteDepartment(id:string,mode:"lobby"|"delete"){
    return saveAgents(async()=>{
      const fallback=await transport.deleteDepartment(id,mode);
      const [nextDepartments,nextAgents]=await Promise.all([transport.listDepartments(),transport.listDepartmentAgents()]);
      setDepartments(nextDepartments);setAllAgents(nextAgents);
      if(activeDepartment===id){setActiveDepartment(fallback);setMenu(null)}
    });
  }
  async function updateAgent(id:string,change:Partial<Pick<DepartmentAgent,"name"|"enabled"|"defaultModel"|"defaultEffort">>):Promise<boolean>{
    const existing=allAgents.find(agent=>agent.id===id);
    if(!existing||savingRef.current)return false;
    savingRef.current=true;setSavingAgent(true);
    try{const updated=await transport.updateDepartmentAgent({...existing,...change});setAllAgents(current=>current.map(agent=>agent.id===id?updated:agent));setAgentError("");return true}
    catch(error){setAgentError(error instanceof Error?error.message:String(error));return false}
    finally{savingRef.current=false;setSavingAgent(false)}
  }
  /** Explicit save of an agent's instructions; errors go back to the editor that asked (it shows them in place). */
  async function saveInstructions(id:string,instructions:string){const updated=await transport.setAgentInstructions(id,instructions);setAllAgents(current=>current.map(agent=>agent.id===id?updated:agent))}
  async function renameAgent(id:string,name:string){const clean=cleanAgentName(name);if(!validAgentName(clean)||nameTaken(allAgents.find(agent=>agent.id===id)?.departmentId??null,clean,id))return false;return updateAgent(id,{name:clean})}
  async function setVisible(id:string,enabled:boolean){if(await updateAgent(id,{enabled}))setMenu(null)}
  async function sendToLobby(id:string){if(await moveAgent(id,null))setMenu(null)}
  // Permanent deletion (phase E): the engine already removed the agent, its private chat and folder (to the trash).
  const [deletingAgent,setDeletingAgent]=useState<DepartmentAgent|null>(null);
  function agentDeleted(id:string){setAllAgents(current=>current.filter(agent=>agent.id!==id));setMenu(null);setAgentError("");void chat.reloadHistory();void flow.refresh()}
  function agentRestored(agent:DepartmentAgent){setAllAgents(current=>current.some(item=>item.id===agent.id)?current:[...current,agent])}
  const isDeletedAgent=(id:string)=>!allAgents.some(agent=>agent.id===id);
  async function setAgentModel(id:string,model:string){await updateAgent(id,{defaultModel:model||null,defaultEffort:null})}
  async function setAgentEffort(id:string,effort:string){await updateAgent(id,{defaultEffort:effort||null})}
  // The department's ordered flow (phase D.1): its agents' results arrive in the general chat, so it is reloaded when the flow changes.
  const reloadChat=useRef<()=>void>(()=>{});
  const flow=useFlow(activeDepartment||null,()=>reloadChat.current());
  // Planning coordinator: with planning on, a message without @ goes to it (a planning conversation) instead of starting the flow.
  const coordinatorAgent=agents.find(agent=>agent.isCoordinator);
  const planningOn=messageRoute(flow.coordinator)==="coordinator";
  const chat=useAgentChat({departmentId:activeDepartment,agents,catalog:visibleCatalog,language,setProblem,setMenu,startFlow:planningOn?flow.sendToCoordinator:flow.start,flowError:error=>flowErrorText(error,language)});
  reloadChat.current=()=>void chat.reloadHistory();
  // The coordinator's role: the agents are reloaded afterwards because it leaves (or gets back) its turn in the flow.
  async function reloadAgents(){try{setAllAgents(await transport.listDepartmentAgents())}catch(error){setAgentError(error instanceof Error?error.message:String(error))}}
  async function designateCoordinator(agentId:string|null){const ok=await flow.designateCoordinator(agentId);await reloadAgents();if(ok)setMenu(null);return ok}
  async function createCoordinator(name:string,provider:Provider){
    name=cleanAgentName(name);
    if(nameTaken(activeDepartment,name)){setAgentError(t.agentNameError);return false}
    let created:DepartmentAgent|null=null;
    const added=await saveAgents(async()=>{created=await transport.addDepartmentAgent(name,provider,activeDepartment);setAllAgents(current=>[...current,created!])});
    return added&&created!==null&&await designateCoordinator((created as DepartmentAgent).id);
  }
  async function bringCoordinator(id:string){return await moveAgent(id,activeDepartment)&&await designateCoordinator(id)}
  // The old Codex -> Claude runs were replaced by the flow; they no longer lock anything.
  const active=false,pending=false;
  // File operations the department's agents wait for the user to approve (scene bubble + chat notice).
  const fileApprovals=useFileApprovals(activeDepartment||null);
  // What every department reports (flow working, approval, failure, finished): switcher, scene sign and notifications.
  const departmentsStatus=useDepartmentsStatus(activeDepartment);
  // The agents' general activity (bottom panel, Output tab), followed while the app is open.
  const agentOutput=useAgentOutput();
  const departmentName=(id:string)=>{const found=departments.find(item=>item.id===id);return found?departmentDisplayName(found,language):""};
  // Desktop notifications while the app is not focused (reply, flow end or failure, new approvals), from every department.
  useDesktopNotifications({language,departmentName,activeDepartment,summaries:departmentsStatus.summaries,direct:chat.directEvent});
  // The inbound coordinator MCP: the "MCP on" indicator, and a notification when another tool leaves something in a department's Inbox.
  const inbound=useInboundOverview();
  useInboundNotifications({language,overview:inbound.overview,departmentName});
  const inboxHere=waitingIn(inbound.overview,activeDepartment);
  // Any change to agents or departments (an outside tool through the MCP, an Apply, another window) shows up without a manual refresh: the engine
  // reports a fingerprint with the overview this page already polls, and the lists reload when it changes.
  const dataFingerprint=useRef<string|null>(null);
  useEffect(()=>{
    const now=inbound.overview?.dataFingerprint;
    if(now===undefined)return;
    const before=dataFingerprint.current;dataFingerprint.current=now;
    if(before===null||before===now)return;
    void reloadAgents();
    transport.listDepartments().then(setDepartments).catch(()=>{});
    void flow.refresh();void departmentsStatus.refresh();
    announceDataChanged();
  },[inbound.overview?.dataFingerprint]);
  const {chatPending,chatAgent}=chat;
  // An unfinished flow or a pending reply locks moving this department's agents, not switching department: other
  // departments keep working (each reports its state in the switcher and the scene).
  const departmentLocked=chatPending||flow.unfinished;
  // The scene fits this many desks (the coordinator has its own space); beyond that the "add agent" frame is hidden (Settings still adds more).
  const MAX_SCENE_DESKS=8;
  const desksCount=agents.filter(agent=>!agent.isCoordinator).length;
  // Phase D.2: turn badges in the scene and the final delivery bubble.
  const sceneTurns=useSceneTurns(flow,agents.filter(agent=>!agent.isCoordinator).map(agent=>agent.id));
  const delivery=useDelivery(flow);
  async function switchDepartment(id:string){
    return saveAgents(async()=>{const chosen=await transport.setActiveDepartment(id);setMenu(null);setActiveDepartment(chosen)});
  }
  const [departmentShare,setDepartmentShare]=useState(()=>{
    // Older versions persisted 62 even when the divider was never moved.
    const saved=Number(localStorage.getItem("department-layout-share-v2")??localStorage.getItem("department-layout-share"));
    if(saved===62 && !localStorage.getItem("department-layout-share-v2"))return 57;
    return saved>=30&&saved<=76?saved:57;
  });
  const grid=useRef<HTMLDivElement>(null);
  // One panel can fill the window (department or chat); the other stays mounted but hidden, so terminals, flows and replies keep running.
  const menuOpen=useRef(false);menuOpen.current=menu!==null;
  const {focus,setFocus}=usePanelFocus(useRef(()=>menuOpen.current).current);
  const [tourReplaySignal,setTourReplaySignal]=useState(0);
  const [tourBoard,setTourBoard]=useState(false);
  const [tourOutput,setTourOutput]=useState(false);
  const focusBeforeTour=useRef<typeof focus|null>(null);
  const panelsBeforeTour=useRef<{tasks:boolean;explorer:boolean}|null>(null);
  const settingsSectionBeforeTour=useRef<SettingsSection|null>(null);
  const onTourActive=useCallback((active:boolean)=>{
    if(active){setDashboardOpen(false);focusBeforeTour.current=focus;panelsBeforeTour.current={tasks:tasksOpen,explorer:explorerOpen};settingsSectionBeforeTour.current=settingsSection;setFocus("split");setTasksOpen(false);setExplorerOpen(false);setTourBoard(false);return}
    setTourOutput(false);
    if(settingsDialog.current?.open)settingsDialog.current.close();
    if(settingsSectionBeforeTour.current){setSettingsSection(settingsSectionBeforeTour.current);settingsSectionBeforeTour.current=null}
    setTourBoard(false);setTasksOpen(panelsBeforeTour.current?.tasks??false);setExplorerOpen(panelsBeforeTour.current?.explorer??false);setFocus(focusBeforeTour.current??"split");focusBeforeTour.current=null;panelsBeforeTour.current=null;
  },[focus,tasksOpen,explorerOpen,settingsSection,setFocus]);
  const prepareTourStep=useCallback(async(step:AppTourStep)=>{
    setTourOutput(step==="output");
    if(step==="providers"||step==="mcp"){setTourBoard(false);setTasksOpen(false);setExplorerOpen(false);setSettingsSection(step==="providers"?"providers":"mcps");if(!settingsDialog.current?.open)settingsDialog.current?.showModal();setFocus("split")}
    else{if(settingsDialog.current?.open)settingsDialog.current.close();if(step==="chats"||step==="output"||step==="navigation"){setTourBoard(false);setExplorerOpen(false);setTasksOpen(false);setFocus("split")}else if(step==="tasks"){setExplorerOpen(false);setTasksIntent("list");setTasksOpen(true);setTourBoard(true)}else if(step==="files"){setTourBoard(false);setTasksOpen(false);setExplorerOpen(true)}}
    await new Promise<void>(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve())));
  },[setFocus]);
  // Chat messages that arrived while only the department is shown (badge on the "Show chat" tab).
  const seenMessages=useRef({key:"",count:0});
  const seenKey=`${focus}|${activeDepartment}|${chat.thread}`;
  if(seenMessages.current.key!==seenKey)seenMessages.current={key:seenKey,count:chat.arrivals};
  const unseenMessages=focus==="department"?Math.max(0,chat.arrivals-seenMessages.current.count):0;
  useEffect(()=>{localStorage.setItem("department-layout-share-v2",String(departmentShare))},[departmentShare]);
  function resizePanels(event:React.PointerEvent<HTMLDivElement>){if(!event.currentTarget.hasPointerCapture(event.pointerId))return;const bounds=grid.current?.getBoundingClientRect();if(bounds)setDepartmentShare(Math.max(30,Math.min(76,Math.round((event.clientX-bounds.left)/bounds.width*100))))}
  /** Closes the tasks and brings a card of the chat (the plan to approve, the approvals waiting) into view and focus. */
  function revealInChat(selector:string){setTasksOpen(false);if(focus==="department")setFocus("split");window.setTimeout(()=>{const el=document.querySelector<HTMLElement>(selector);if(!el)return;el.dispatchEvent(new Event("reveal-plan",{bubbles:true}));el.scrollIntoView({block:"nearest"});el.tabIndex=-1;el.focus({preventScroll:true})},80)}
  /** Every "approval waiting" indicator leads to the same dialog: close the tasks, show the chat and open the first approval. */
  function openApprovalDialog(){setTasksOpen(false);if(focus==="department")setFocus("split");window.setTimeout(requestOpenApproval,80)}
  /** "Ask for changes" from the Tasks: the drawer covers the chat, so close it and put the cursor in the message box (the card of the chat does the same). */
  /** From the Acceptance tab: the correction request goes into the message box (after what is already typed) and the user sends it. */
  function requestCorrection(text:string){setTasksOpen(false);if(focus==="department")setFocus("split");chat.setDraft(appendDraft(chat.draft,text));window.setTimeout(()=>{const box=document.querySelector<HTMLTextAreaElement>(".composer-input textarea");box?.focus();box?.scrollIntoView({block:"nearest"})},80)}
  function askPlanChanges(){setTasksOpen(false);if(focus==="department")setFocus("split");window.setTimeout(()=>{const box=document.querySelector<HTMLTextAreaElement>(".composer-input textarea");box?.focus();box?.scrollIntoView({block:"nearest"})},80)}
  /** "Answer" on the coordinator's question: only a general chat reaches the coordinator. Go to the chat that holds the question, unless that would drop a message half written in another general chat (the engine takes the answer there too). */
  function answerQuestion(blocker:{conversationId:string;agentName:string;question:string}){
    if(chat.thread!=="general"||(chat.activeChats.general!==blocker.conversationId&&!chat.draft.trim()))chat.chooseConversation("general",blocker.conversationId);
    const attribution=language==="es"?`${blocker.agentName} preguntó:`:`${blocker.agentName} asked:`;
    chat.setQuote({author:blocker.agentName,attribution,text:blocker.question});
    askPlanChanges();
  }
  /** Planning is off and the message answers the coordinator: only the coordinator can take it, so planning goes on first. */
  async function answerWithPlanning(){if(await flow.setPlanning(true))await chat.sendToFlow(flow.sendToCoordinator);else setProblem(language==="es"?"No se pudo encender la planificación. Tu mensaje sigue en el cuadro.":"Planning could not be turned on. Your message is still in the box.")}
  /** From a board card of another department: switch to it first, then show its plan, its question, its approval, its Inbox or a flow's message. */
  async function revealFromTasks(departmentId:string,target:"plan"|"question"|"approval"|"inbox"|{flowId:string}|{task:string}){
    const other=departmentId!==activeDepartment;
    if(target==="inbox")setTasksIntent("list");
    if(typeof target==="object"&&"task" in target)setTasksIntent({task:target.task});
    if(other){
      // A save of agents may be running (the switch then waits for it): try again for a few seconds before giving up.
      let switched=await switchDepartment(departmentId);
      for(let tries=0;!switched&&savingRef.current&&tries<20;tries++){await new Promise(done=>window.setTimeout(done,150));switched=await switchDepartment(departmentId)}
      if(!switched){setTasksIntent(null);return}
    }
    if(target==="inbox"||(typeof target==="object"&&"task" in target)){setTasksOpen(true);return}
    if(target==="approval"){setTasksOpen(false);if(focus==="department")setFocus("split");window.setTimeout(requestOpenApproval,other?200:80);return}
    const selector=target==="plan"?CHAT_PLAN_CARD:target==="question"?CHAT_QUESTION:`.chat-message[data-flow="${CSS.escape(target.flowId)}"]`;
    setTasksOpen(false);if(focus==="department")setFocus("split");
    // The other department's chat and cards load after the switch: wait for the card a few seconds.
    const started=Date.now();
    const find=()=>{const el=document.querySelector<HTMLElement>(selector);if(el){el.scrollIntoView({block:"nearest"});el.tabIndex=-1;el.focus({preventScroll:true});return}if(Date.now()-started<4000)window.setTimeout(find,150)};
    window.setTimeout(find,other?200:80);
  }
  // The intent is read once, when the drawer of the new department mounts.
  useEffect(()=>{if(tasksIntent)setTasksIntent(null)},[activeDepartment]);
  /** Quick info under the office: opens the same Task detail or Queue the Tasks drawer already has. */
  function openTasksFrom(intent:"queue"|{task:string}){setDashboardOpen(false);setExplorerOpen(false);setTasksIntent(intent);setTasksNavigation(n=>n+1);setTasksOpen(true)}
  /** Writes "#ref" at the end of the visible chat's draft (the chat panel is shown again if it was hidden). */
  function bringToChat(ref:string){if(focus==="department")setFocus("split");const next=insertReference(chat.draft,chat.draft.length,ref);chat.setDraft(next.draft);chat.placeCaret(next.caret)}
  const flowToolbar=activeDepartment?<FlowModeTabs state={flow} language={language} disabled={savingAgent} sceneOrder={agents.filter(agent=>!agent.isCoordinator).map(agent=>agent.id)}/>:null;
  return <MigrationReview language={language}>
    <AppUpdates language={language}/>
    <button className="sidebar-toggle home-toggle" type="button" aria-label={language==="es"?"Ir a la oficina":"Go to the office"} title={language==="es"?"Oficina":"Office"} onClick={goHome}><svg aria-hidden="true" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d="m3 10 9-7 9 7"/><path d="M5 9v12h14V9M9 21v-7h6v7"/></svg></button>
    <button ref={settingsToggle} className="sidebar-toggle settings-toggle" type="button" aria-label={t.settings} title={t.settings} aria-haspopup="dialog" onClick={()=>openSettings()}><svg aria-hidden="true" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><circle cx="12" cy="12" r="3"/><path d="M10.59 4.74 10.89 2.26h2.22l.3 2.48 2.73 1.13 1.96-1.54 1.57 1.57-1.54 1.96 1.13 2.73 2.48.3v2.22l-2.48.3-1.13 2.73 1.54 1.96-1.57 1.57-1.96-1.54-2.73 1.13-.3 2.48h-2.22l-.3-2.48-2.73-1.13-1.96 1.54-1.57-1.57 1.54-1.96-1.13-2.73-2.48-.3v-2.22l2.48-.3 1.13-2.73-1.54-1.96 1.57-1.57 1.96 1.54z"/></svg></button>
    <ReportBugToggle language={language}/>
    <DashboardToggle language={language} open={dashboardOpen} buttonRef={dashboardToggle} onClick={()=>{setTasksOpen(false);setExplorerOpen(false);setDashboardOpen(o=>!o)}}/>
    <ExplorerToggle language={language} open={explorerOpen} disabled={!activeDepartment} buttonRef={explorerToggle} onClick={()=>{setDashboardOpen(false);setTasksOpen(false);setExplorerOpen(o=>!o)}}/>
    <TasksToggle language={language} open={tasksOpen} attention={!!activeDepartment&&(needsAttention(departmentsStatus.signal(activeDepartment))||inboxHere>0)} disabled={!activeDepartment} buttonRef={tasksToggle} onClick={()=>{setDashboardOpen(false);setExplorerOpen(false);setTasksOpen(o=>!o)}}/>
    {/* Sibling keys must differ: with the same key the drawers of the old department stayed on screen after a switch. */}
    {activeDepartment&&<TasksDrawer key={"tasks-"+activeDepartment+"-"+tasksNavigation} departmentId={activeDepartment} departmentName={departmentName(activeDepartment)} language={language} open={tasksOpen} tourBoard={tourBoard} onClose={()=>{setTasksOpen(false);setTasksIntent(null)}} returnFocus={tasksToggle} onChanged={()=>{void flow.refresh();void departmentsStatus.refresh()}} onOpenPlan={()=>revealInChat(CHAT_PLAN_CARD)} onOpenQuestion={()=>revealInChat(CHAT_QUESTION)} onAskChanges={askPlanChanges} onRequestCorrection={requestCorrection} renderPlan={(planId,hooks)=>flow.coordinator?.plan?.id===planId&&flow.coordinator.plan.status==="draft"?<PlanCard state={flow} language={language} departmentId={activeDepartment} surface="tasks" onChanged={hooks.onChanged} onAskChanges={hooks.onAskChanges}/>:null} onOpenApproval={openApprovalDialog} proposalCount={inbound.overview?.proposalsPending.find(p=>p.departmentId===activeDepartment)?.count} inboxPending={inboxHere} coordinatorOn={!!flow.coordinator?.enabled} coordinatorBusy={!!flow.coordinator?.busy} departmentLabel={departmentName} onReveal={(id,target)=>void revealFromTasks(id,target)} initialView={tasksIntent==="list"||tasksIntent==="queue"?tasksIntent:undefined} initialTaskId={tasksIntent&&typeof tasksIntent==="object"?tasksIntent.task:undefined}/>}
    <InboundIndicator language={language} port={inbound.overview?.port??0} status={!inbound.overview?"unknown":inbound.overview.running?"on":inbound.overview.enabled?"unknown":"off"} auto={!!inbound.overview?.tokens.some(t=>t.autoAccept&&!t.revokedAt)||!!flow.coordinator?.autoRun} onClick={()=>openSettings("mcps")}/>
    {activeDepartment&&<FileExplorer key={"explorer-"+activeDepartment} departmentId={activeDepartment} departmentName={departmentName(activeDepartment)} language={language} open={explorerOpen} onClose={()=>setExplorerOpen(false)} returnFocus={explorerToggle} onBringToChat={bringToChat} changesTab={{label:gitTabLabel(language),render:({active,onWide})=><GitChanges departmentId={activeDepartment} language={language} active={active} onWide={onWide}/>}} worktreesTab={{label:worktreesTabLabel(language),render:({active})=><WorktreesManager departmentId={activeDepartment} language={language} active={active} locked={departmentLocked}/>}} sourcesTab={{label:sourcesTabLabel(language),render:({active})=><SourcesPanel department={departments.find(item=>item.id===activeDepartment)} language={language} active={active} locked={departmentLocked||savingAgent}/>}}/>}
    <dialog ref={settingsDialog} className="settings-dialog" aria-label={t.settings} onClose={()=>settingsToggle.current?.focus()} onClick={e=>{if(e.target===e.currentTarget)e.currentTarget.close()}}>
      <button type="button" className="settings-close" aria-label={language==="es"?"Cerrar configuración":"Close settings"} onClick={()=>settingsDialog.current?.close()}>×</button>
      <Settings permissionFlow={flow} permissionDepartment={departmentName(activeDepartment)} permissionBusy={savingAgent} ollama={ollama} t={t} language={language} onChange={setLanguage} theme={theme} themePref={themePref} onThemeChange={setThemePref} showNerdMetrics={showNerdMetrics} onNerdMetricsChange={setShowNerdMetrics} uiScale={uiScale} onUiScaleChange={setUiScale} fontChoice={fontChoice} onFontChoiceChange={setFontChoice} section={settingsSection} onSectionChange={setSettingsSection} agents={allAgents} departments={departments} activeDepartmentId={activeDepartment} onAddAgent={addAgent} onMoveAgent={moveAgent} onDuplicateAgent={duplicateAgent} onRestoreAgent={id=>updateAgent(id,{enabled:true})} onRenameAgent={renameAgent} onSaveInstructions={saveInstructions} onCreateDepartment={createDepartment} onRenameDepartment={renameDepartment} onDeleteDepartment={deleteDepartment} onActivateDepartment={switchDepartment} onAgentDeleted={agentDeleted} onAgentRestored={agentRestored} onChatRestored={chat.chatRestored} chatTrashVersion={chat.trashVersion} flowOrder={id=>id===activeDepartment?<FlowOrder state={flow} language={language} disabled={savingAgent} sceneOrder={agents.filter(agent=>!agent.isCoordinator).map(agent=>agent.id)}/>:<FlowOrderFor departmentId={id} language={language} disabled={savingAgent}/>} agentsLoading={agentsLoading||savingAgent} providers={providers} onSaveProvider={saveProvider} catalog={catalog} onRefreshModels={refreshModels} catalogLoading={catalogLoading} catalogError={catalogError} onReplayTour={()=>{settingsDialog.current?.close();setTourReplaySignal(value=>value+1)}}/>
      <div className="app-tour-portal-host" data-tour-portal/>
      {agentError&&<p role="alert" className="settings-error">{agentError}</p>}
    </dialog>
    {deletingAgent&&<DeleteAgentDialog agent={deletingAgent} language={language} onClose={()=>{const id=deletingAgent.id;setDeletingAgent(null);setTimeout(()=>document.querySelector<HTMLButtonElement>(`[data-agent="${id}"] .agent-label`)?.focus(),0)}} onDeleted={id=>{setDeletingAgent(null);agentDeleted(id);setTimeout(()=>document.querySelector<HTMLElement>(".department-scene .agent-label, .department-team-control button")?.focus(),0)}}/>}
    <DashboardView language={language} open={dashboardOpen} providers={enabledProviders} usage={usage} ollama={ollama.status} ollamaLoading={ollama.loading} onRefreshUsage={provider=>void refreshUsage(provider)} onRefreshOllama={()=>void ollama.refresh()} onClose={()=>{setDashboardOpen(false);dashboardToggle.current?.focus()}} onOpenTask={(department,target)=>{setDashboardOpen(false);setTasksNavigation(n=>n+1);void revealFromTasks(department,target)}}/>
    <main className="dashboard" inert={dashboardOpen}>
    <div ref={grid} className={"dashboard-grid"+(focus==="split"?"":" focus-"+focus)} style={{gridTemplateColumns:focus==="split"?`minmax(0,${departmentShare}fr) 12px minmax(0,${100-departmentShare}fr)`:"minmax(0,1fr)"}}>
      <div className="department-column">
        <Department addAgentSlot={activeDepartment&&desksCount<MAX_SCENE_DESKS?<AddAgentSlot ollamaEnabled={ollama.status.enabled} ollamaPlatform={ollama.status.platform} language={language} disabled={savingAgent||agentsLoading} locked={departmentLocked} validName={validAgentName} nameTaken={name=>nameTaken(activeDepartment,cleanAgentName(name))} onAdd={(name,provider,runtime,model)=>addAgent(name,provider,activeDepartment,runtime,model)} agents={allAgents} departmentId={activeDepartment} departmentName={departmentName} onMove={id=>moveAgent(id,activeDepartment)} onDuplicate={id=>duplicateAgent(id,activeDepartment)}/>:null} sceneHeightKey={focus==="department"?"department-scene-height-expanded":"department-scene-height"} quickInfo={activeDepartment?<QuickInfo key={activeDepartment} departmentId={activeDepartment} language={language} onOpenTask={task=>openTasksFrom({task})} onOpenQueue={()=>openTasksFrom("queue")}/>:null} headerAction={<PanelFocusButton panel="department" focus={focus} setFocus={setFocus} language={language}/>} agentDanger={agent=><button type="button" className="agent-menu-danger" disabled={savingAgent} aria-haspopup="dialog" onClick={()=>{setMenu(null);setDeletingAgent(agent)}}>{language==="es"?"Eliminar agente…":"Delete agent…"}</button>} agentBadge={agent=><SceneTurnBadge turns={sceneTurns} agentId={agent.id} name={agent.name} language={language} disabled={savingAgent}/>} agentFlowOff={agent=>agent.isCoordinator?!flow.coordinator?.enabled:(sceneTurns.turns[agent.id]?.position??null)===null} agentNote={agent=>agent.isCoordinator?coordinatorNote(flow,language):turnNote(sceneTurns,agent.id,language)} agentMenuExtra={agent=>agent.isCoordinator?<CoordinatorMenuItem state={flow} language={language} disabled={savingAgent} onRemove={()=>void designateCoordinator(null)}/>:<SceneTurnMenuItem turns={sceneTurns} agentId={agent.id} language={language} disabled={savingAgent}/>} coordinatorBadge={agent=><CoordinatorBadge agent={agent} language={language}/>} coordinatorSlot={activeDepartment?<CoordinatorSlot state={flow} language={language} agents={allAgents} departmentId={activeDepartment} departments={departments} disabled={savingAgent||agentsLoading} validName={validAgentName} nameTaken={name=>nameTaken(activeDepartment,name)} onCreate={createCoordinator} onChoose={designateCoordinator} onBring={bringCoordinator}/>:null} sceneOverlay={<><FlowSceneBanner state={flow} language={language}/>{activeDepartment&&<FlowModeTabs state={flow} language={language} variant="scene" disabled={savingAgent} sceneOrder={agents.filter(agent=>!agent.isCoordinator).map(agent=>agent.id)}/>}<OtherDepartmentsSign status={departmentsStatus} departments={departments.map(item=>({id:item.id,name:departmentDisplayName(item,language)}))} activeDepartment={activeDepartment} language={language} disabled={savingAgent} onOpen={id=>void switchDepartment(id)}/></>} agentNotice={agent=>{const waiting=fileApprovals.forAgent(agent.id);return <SceneBubbleStack language={language}>{[agent.isCoordinator?<CoordinatorBubble state={flow} language={language}/>:null,waiting.length?<ApprovalBubble items={waiting} language={language} onDecide={(id,approve)=>void fileApprovals.decide(id,approve)}/>:null,failedStepAgents(flow).includes(agent.id)?<FlowSceneFailure state={flow} agentId={agent.id} language={language}/>:null,delivery.visibleFor(agent.id)&&activeDepartment?<FlowSceneDelivery delivery={delivery} agentId={agent.id} departmentId={activeDepartment} language={language} onViewChat={scrollChatToEnd}/>:null]}</SceneBubbleStack>}} instructionsEditor={(agent,close,policy)=><AgentInstructionsEditor policy={policy} variant="scene" agent={agent} language={language} onSave={saveInstructions} onClose={close}/>} skillsEditor={(agent,close)=><AgentSkillsEditor variant="scene" agent={agent} agents={allAgents} departments={departments} language={language} onClose={close}/>} guardrailsEditor={(agent,close)=><GuardrailsEditor variant="scene" owner={{kind:"agent",id:agent.id}} name={agent.name} language={language} onClose={close}/>} sceneTools={<DepartmentQuickSettings onOpen={()=>setMenu(null)} language={language} department={departments.find(item=>item.id===activeDepartment)} departments={departments} disabled={savingAgent} onRename={renameDepartment} onManage={()=>openSettings("agents")} folders={activeDepartment&&departments.find(item=>item.id===activeDepartment)?<DepartmentFolders key={activeDepartment} department={departments.find(item=>item.id===activeDepartment)!} language={language} disabled={savingAgent}/>:null} skills={activeDepartment&&departments.find(item=>item.id===activeDepartment)?<DepartmentSkillsEditor key={activeDepartment} variant="scene" department={departments.find(item=>item.id===activeDepartment)!} agents={allAgents} departments={departments} language={language} disabled={savingAgent}/>:null} guardrails={activeDepartment&&departments.find(item=>item.id===activeDepartment)?<GuardrailsEditor key={`guardrails-${activeDepartment}`} variant="scene" owner={{kind:"department",id:activeDepartment}} name={departmentName(activeDepartment)} language={language} disabled={savingAgent}/>:null} activity={activeDepartment?<FileActivity key={activeDepartment} departmentId={activeDepartment} agents={agents} language={language}/>:null} mcps={<McpSceneSummary language={language} onManage={()=>openSettings("mcps")}/>} flow={activeDepartment?<FlowOrder state={flow} language={language} disabled={savingAgent} sceneOrder={agents.filter(agent=>!agent.isCoordinator).map(agent=>agent.id)}/>:null}/>} everyone={allAgents} departments={departments} activeDepartmentId={activeDepartment} locked={departmentLocked} onMove={moveAgent} onDuplicate={duplicateAgent} switcher={<div className="department-context-switchers"><DepartmentSwitcher language={language} departments={departments} agents={allAgents} activeDepartmentId={activeDepartment} locked={false} disabled={!activeDepartment} onSwitch={switchDepartment} statusOf={id=>id===activeDepartment?null:<DepartmentSignalBadge status={departmentsStatus} departmentId={id} language={language}/>} attention={<DepartmentAttentionDot status={departmentsStatus} language={language}/>} onCreate={createDepartment} onManage={()=>openSettings("agents")}/>{activeDepartment&&<WorkContextSelector departmentId={activeDepartment} language={language} locked={departmentLocked}/>}</div>} t={t} language={language} run={undefined} chatAgent={chatAgent??flow.runningAgent} workingAgents={flow.coordinator?.busy&&coordinatorAgent?[...flow.runningAgents,coordinatorAgent.id]:flow.runningAgents} agents={agents} usage={usage} onRefreshUsage={refreshUsage} onRename={renameAgent} menu={menu} catalog={visibleCatalog} catalogError={catalogError} catalogLoading={catalogLoading} onSetModel={setAgentModel} onSetEffort={setAgentEffort} onRefresh={refreshModels} setMenu={setMenu} onAddress={chat.openPrivate} onRemove={id=>void sendToLobby(id)} disabled={agentsLoading||savingAgent||active||pending||chatPending}/>
        <DepartmentTeam language={language} t={t} agents={allAgents} departments={departments} activeDepartmentId={activeDepartment} loading={agentsLoading||!activeDepartment} disabled={savingAgent||departmentLocked} error={agentError} onMove={moveAgent} onRestore={id=>updateAgent(id,{enabled:true})} onAdd={addAgent} onManage={()=>openSettings("agents")}/>
      </div>
      <div className="workspace-divider" role="separator" aria-orientation="vertical" aria-label={t.resizePanels} aria-valuemin={30} aria-valuemax={76} aria-valuenow={departmentShare} tabIndex={0} onPointerDown={e=>e.currentTarget.setPointerCapture(e.pointerId)} onPointerMove={resizePanels} onKeyDown={e=>{if(e.key==="ArrowLeft"||e.key==="ArrowDown"){e.preventDefault();setDepartmentShare(v=>Math.max(30,v-3))}else if(e.key==="ArrowRight"||e.key==="ArrowUp"){e.preventDefault();setDepartmentShare(v=>Math.min(76,v+3))}}}/>
      <AgentsChat headerAction={<PanelFocusButton panel="chat" focus={focus} setFocus={setFocus} language={language}/>} composerHint={<FlowHint state={flow} language={language} coordinatorName={coordinatorAgent?.name}/>} composerTabs={focus==="department"?null:flowToolbar} messageFooter={m=>activeDepartment?<>{isDeliveryMessage(flow,m)?<ChatDelivery state={flow} message={m} departmentId={activeDepartment} language={language}/>:<ReplyReferences text={m.text} departmentId={activeDepartment} language={language}/>}{m.role==="assistant"&&m.turnId&&<UndoButton departmentId={activeDepartment} scope={{kind:"turn",turnId:m.turnId}} language={language}/>}{m.role==="assistant"&&m.flowId&&m.flowStep!==undefined&&<UndoButton departmentId={activeDepartment} scope={{kind:"steps",flowId:m.flowId,steps:[m.flowStep]}} language={language}/>}</>:null} pendingTail={activeDepartment&&flow.coordinator?.busy&&coordinatorAgent?{key:"coordinator",node:<CoordinatorTyping state={flow} language={language} name={coordinatorAgent.name}/>}:null} notices={<>{activeDepartment&&<DraftPlanDock state={flow} language={language} departmentId={activeDepartment}/>}{activeDepartment&&<BlockerDock state={flow} language={language} onReply={answerQuestion} direct={{ready:chat.flowBound&&!chat.chatPending,onAnswer:()=>void answerWithPlanning(),onSeparate:seen=>void chat.sendToFlow(body=>flow.start({...body,separateFrom:seen}))}}/>}{activeDepartment&&<StatusDock state={flow} language={language} departmentId={activeDepartment} isDeletedAgent={isDeletedAgent} approvalCount={fileApprovals.items.length} approvalText={fileApprovals.items[0]?approvalSentence(fileApprovals.items[0],language):undefined} onReviewApproval={requestOpenApproval} approvals={<ApprovalNotices state={fileApprovals} language={language}/>}/>}</>} isDeletedAgent={isDeletedAgent} agentProvider={id=>allAgents.find(agent=>agent.id===id)?.provider} showNerdMetrics={showNerdMetrics} problem={problem} t={t} language={language} chat={chat} catalog={visibleCatalog} catalogError={catalogError} agents={agents} active={active}/>
    </div>
    <HiddenPanelTab focus={focus} setFocus={setFocus} language={language} unseen={unseenMessages}/>
  </main><BottomPanel language={language} departmentId={activeDepartment||null} dark={theme==="dark"} tourOutput={tourOutput} outputCount={agentOutput.entries.at(-1)?.seq??0} outputLog={()=>outputLogLines(agentOutput,language,departmentName,activeDepartment||null)} output={<OutputLog state={agentOutput} language={language} departmentId={activeDepartment||null} departmentName={departmentName}/>}/><AppTour language={language} ready={!!activeDepartment&&departments.some(department=>department.id===activeDepartment)&&!agentsLoading} replaySignal={tourReplaySignal} settingsDialog={settingsDialog.current} onPrepareStep={prepareTourStep} onTourActive={onTourActive}/></MigrationReview>;
}
/** Preferences saved before offices became departments keep working: copy each old "office-…" key once. */
const sourcesTabLabel=(language:Language)=>language==="es"?"Fuentes":"Sources";
/** Sources tab of the file explorer: the department-folders component of Settings plus a Git / no Git mark per folder. */
function SourcesPanel({department,language,active,locked}:{department:DepartmentInfo|undefined;language:Language;active:boolean;locked:boolean}){
  const {kindOf}=useSourceKinds(department?.id??"",active&&!!department);
  if(!department)return null;
  return <div id="gx-sources-view" className="gx-panel gx-sources">
    <div className="gx-body"><DepartmentFolders key={department.id} department={department} language={language} disabled={locked} gitKind={kindOf} idSuffix="-sources"/></div>
  </div>;
}

function migrateLegacyPreferences(){
  try{
    for(const key of Object.keys(localStorage)){
      if(!key.startsWith("office-"))continue;
      const renamed="department-"+key.slice("office-".length);
      const value=localStorage.getItem(key);
      if(localStorage.getItem(renamed)===null&&value!==null)localStorage.setItem(renamed,value);
      localStorage.removeItem(key);
    }
  }catch{/* Storage may be unavailable; defaults apply. */}
}
migrateLegacyPreferences();
if(startWebSession())createRoot(document.getElementById("root")!).render(<App/>);
