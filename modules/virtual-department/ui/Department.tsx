import styles from "./Department.module.css";
import React,{useEffect,useLayoutEffect,useRef,useState} from "react";
import {createPortal} from "react-dom";
import {catalogKey} from "../../../web/types";
import {OllamaWarning} from "../../ollama";
import type {Run,AgentId,Provider,CatalogKey,DepartmentAgent,DepartmentInfo,ModelChoice,Language,UsageWindow} from "../../../web/types";
import {localizeMessage} from "../../../web/i18n";
import type {UIStrings} from "../../../web/i18n";
import {useProviderUsage} from "./useProviderUsage";
import {AgentOrganize} from "./SceneQuickSettings";
import {AgentFolder} from "../../settings/ui/AgentFolder";
import {useQuickInfoRoom} from "./useQuickInfoRoom";

// The current engine has two known roles; the layout is driven by this list.
export function useDepartmentMenu(){
  const [menu,setMenu]=useState<AgentId|null>(null);
  useEffect(()=>{if(!menu)return;function close(e:PointerEvent|FocusEvent){const target=e.target;const owner=document.querySelector(`[data-agent="${menu}"]`);const panel=document.querySelector(`[data-department-panel-for="${menu}"]`);if(target instanceof Node&&!owner?.contains(target)&&!panel?.contains(target))setMenu(null)}document.addEventListener("pointerdown",close);document.addEventListener("focusin",close);return()=>{document.removeEventListener("pointerdown",close);document.removeEventListener("focusin",close)}},[menu]);
  useEffect(()=>{function close(e:KeyboardEvent){if(e.key==="Escape"&&menu){const button=document.querySelector<HTMLButtonElement>(`[data-agent="${menu}"] .agent-label`);setMenu(null);button?.focus()}}window.addEventListener("keydown",close);return()=>window.removeEventListener("keydown",close)},[menu]);
  return {menu,setMenu};
}
// Scene height: the user drags the bar under the scene; only the floor grows (the wall keeps its size).
export const SCENE_HEIGHT_KEY="department-scene-height";
const MIN_FLOOR=200,MAX_FLOOR=1600;
const clampFloor=(h:number)=>Math.max(MIN_FLOOR,Math.min(MAX_FLOOR,Math.round(h)));
function readFloor(key:string):number|null{try{const v=Number(localStorage.getItem(key));return v>=MIN_FLOOR&&v<=MAX_FLOOR?v:null}catch{return null}}
function useSceneHeight(key:string,es:boolean){
  const [state,setState]=useState<{key:string;height:number|null}>(()=>({key,height:readFloor(key)}));
  // Another layout (split / expanded) has its own remembered height.
  const floorHeight=state.key===key?state.height:readFloor(key);
  useEffect(()=>{if(state.key!==key)setState({key,height:readFloor(key)})},[key,state.key]);
  const setFloorHeight=(height:number|null)=>{setState({key,height});try{if(height===null)localStorage.removeItem(key);else localStorage.setItem(key,String(height))}catch{/* storage unavailable */}};
  const floorRef=useRef<HTMLDivElement|null>(null);
  const drag=useRef<{y:number;height:number}|null>(null);
  const now=()=>floorRef.current?.getBoundingClientRect().height??floorHeight??260;
  const handleProps={
    "aria-label":es?"Cambiar el alto de la escena":"Resize the scene height",
    "aria-valuemin":MIN_FLOOR,"aria-valuemax":MAX_FLOOR,"aria-valuenow":floorHeight??undefined,
    title:es?"Arrastra para cambiar el alto de la escena (doble clic: tamaño normal)":"Drag to change the scene height (double-click: normal size)",
    onPointerDown:(e:React.PointerEvent<HTMLDivElement>)=>{if(e.button!==0)return;e.currentTarget.setPointerCapture(e.pointerId);drag.current={y:e.clientY,height:floorRef.current?.getBoundingClientRect().height??260}},
    onPointerMove:(e:React.PointerEvent<HTMLDivElement>)=>{if(!drag.current||!e.currentTarget.hasPointerCapture(e.pointerId))return;setFloorHeight(clampFloor(drag.current.height+e.clientY-drag.current.y))},
    onPointerUp:()=>{drag.current=null},onPointerCancel:()=>{drag.current=null},
    onDoubleClick:()=>setFloorHeight(null),
    onKeyDown:(e:React.KeyboardEvent<HTMLDivElement>)=>{if(e.key==="Home"){e.preventDefault();setFloorHeight(null);return}if(e.key!=="ArrowUp"&&e.key!=="ArrowDown")return;e.preventDefault();setFloorHeight(clampFloor(now()+(e.key==="ArrowDown"?40:-40)))},
  };
  return {floorHeight,setFloorHeight,floorRef,handleProps};
}
/** Avatar colours by provider: Codex and Claude have their own; Antigravity (blue) reuses Claude's shade slots. */
const AGY_TONES:Record<string,string>={"#995c4c":"#4c6a99","#633b36":"#36405f","#d68265":"#6f8fd6","#bd6e58":"#5873bd"};
/** Local-model (Ollama) agents are violet, so they never read as the Claude or Codex platform that runs them. */
const OLLAMA_TONES:Record<string,string>={"#995c4c":"#6a4c99","#633b36":"#45366b","#d68265":"#a07fd6","#bd6e58":"#8a5fbd","#d18a5f":"#b08ad1","#f2bd8c":"#e3c9f5","#f3c69a":"#e8d3f7","#ffe2b5":"#f3e6fb"};
const tone=(provider:string,codex:string,claude:string)=>provider==="codex"?codex:provider==="antigravity"?(AGY_TONES[claude]??"#5b78c9"):provider==="ollama"?(OLLAMA_TONES[claude]??"#8a6bc4"):claude;
export const departmentAgents = [
  {id:"codex", name:"Codex", color:"#4f998b"},
  {id:"claude", name:"Claude", color:"#d68265"},
] as const;
function UsageDisplay({t,language,name,snapshot,onRefresh,onOpen,scene}:{t:UIStrings;language:Language;name:string;snapshot:ReturnType<typeof useProviderUsage>["usage"][Provider];onRefresh:()=>void;onOpen:()=>void;scene:HTMLDivElement|null}){
  const [open,setOpen]=useState(false);
  const root=useRef<HTMLDivElement>(null);
  const panel=useRef<HTMLDivElement>(null);
  const toggle=useRef<HTMLButtonElement>(null);
  useEffect(()=>{
    if(!open)return;
    function closeOutside(e:PointerEvent|FocusEvent){if(e.target instanceof Node&&!root.current?.contains(e.target)&&!panel.current?.contains(e.target))setOpen(false)}
    function closeEscape(e:KeyboardEvent){if(e.key==="Escape"){setOpen(false);toggle.current?.focus()}}
    document.addEventListener("pointerdown",closeOutside);document.addEventListener("focusin",closeOutside);document.addEventListener("keydown",closeEscape);
    return()=>{document.removeEventListener("pointerdown",closeOutside);document.removeEventListener("focusin",closeOutside);document.removeEventListener("keydown",closeEscape)};
  },[open]);
  function label(window:UsageWindow){const n=window.window_minutes;return n?n%1440===0?`${n/1440}d`:n%60===0?`${n/60}h`:`${n}m`:window.kind==="primary"?t.usageShort:t.usageLong}
  function reset(window:UsageWindow){const raw=window.resets_at;const time=raw?(/^\d+$/.test(raw)?Number(raw)*1000:Date.parse(raw)):NaN;return Number.isFinite(time)?new Date(time).toLocaleString(language):null}
  return <div className="usage-control" ref={root}>
    <button ref={toggle} type="button" className="usage-toggle" aria-label={`${t.planUsage}: ${name}`} aria-expanded={open} onClick={()=>{if(!open)onOpen();setOpen(value=>!value)}}>
      {snapshot?.windows.length?snapshot.windows.map(window=>{const remaining=Math.max(0,Math.min(100,100-window.used_percent));return <span className="battery-item" key={window.kind}><span className="battery-label">{label(window)}</span><span className="battery-body" aria-hidden="true"><span className={`battery-fill${remaining<20?" is-critical":remaining<50?" is-low":""}`} style={{height:`${remaining}%`}}/></span></span>}):<span className="battery-item"><span className="battery-label">{snapshot?.loading?"…":"?"}</span><span className="battery-body" aria-hidden="true"/></span>}
    </button>
    {open&&scene&&createPortal(<div ref={panel} className="usage-popover" role="group" aria-label={`${t.planUsage}: ${name}`}>
      <strong>{t.planUsage} · {name}</strong><small>{t.usageShared}</small>
      {snapshot?.loading?<p>{t.usageLoading}</p>:snapshot?.windows.length?snapshot.windows.map(window=><div className="usage-detail" key={window.kind}><strong>{label(window)} · {Math.round(Math.max(0,Math.min(100,100-window.used_percent)))}% {t.usageRemaining}</strong>{reset(window)&&<small>{t.usageReset}: {reset(window)}</small>}</div>):<p>{t.usageNotAvailable}</p>}
      {snapshot?.okAt&&<small>{t.usageChecked}: {new Date(snapshot.okAt).toLocaleTimeString(language,{hour:"2-digit",minute:"2-digit"})}</small>}
      <button type="button" className="alt compact" disabled={snapshot?.loading} onClick={onRefresh}>{t.usageCheck}</button>
    </div>,scene)}
  </div>;
}
export function Department({coordinatorBadge,coordinatorSlot,addAgentSlot,headerAction,sceneHeightKey,workingAgents,agentDanger,agentBadge,agentFlowOff,agentNote,agentMenuExtra,sceneOverlay,agentNotice,instructionsEditor,skillsEditor,guardrailsEditor,switcher,sceneTools,everyone,departments,activeDepartmentId,locked,onMove,onDuplicate,t,language,run,chatAgent,agents,usage,onRefreshUsage,onRename,menu,setMenu,onAddress,onRemove,disabled,catalog,catalogError,catalogLoading,onSetModel,onSetEffort,onRefresh,quickInfo}:{t:UIStrings;language:Language;run:Run|undefined;chatAgent:AgentId|null;
  /** Agents working now in the department's flow (several in a parallel stage). */
  workingAgents?:AgentId[];agents:DepartmentAgent[];usage:ReturnType<typeof useProviderUsage>["usage"];onRefreshUsage:(provider:Provider)=>void;onRename:(agent:AgentId,name:string)=>Promise<boolean>;menu:AgentId|null;catalog:Record<CatalogKey,ModelChoice[]>;catalogError:Partial<Record<CatalogKey,string>>;catalogLoading:Partial<Record<CatalogKey,boolean>>;onRefresh:(provider:CatalogKey)=>void;onSetModel:(agent:AgentId,model:string)=>Promise<void>;onSetEffort:(agent:AgentId,effort:string)=>Promise<void>;setMenu:(id:AgentId|null)=>void;onAddress:(id:AgentId)=>void;onRemove:(id:AgentId)=>void|Promise<void>;disabled:boolean;switcher?:React.ReactNode;sceneTools?:React.ReactNode;
  /** Something the agent needs from the user (file approvals); shown instead of its thought bubble. */
  agentNotice?:(agent:DepartmentAgent)=>React.ReactNode;everyone:DepartmentAgent[];departments:DepartmentInfo[];activeDepartmentId:string;locked:boolean;onMove:(id:AgentId,departmentId:string|null)=>Promise<boolean>;onDuplicate:(id:AgentId,departmentId:string|null,name:string)=>Promise<boolean>;
  /** Renders the instructions editor for an agent inside the scene panel (provided by the app, owned by settings). */
  instructionsEditor?:(agent:DepartmentAgent,close:()=>void,policy:boolean)=>React.ReactNode;
  /** Renders the skills manager for an agent inside the scene panel (provided by the app, owned by agent-skills). */
  skillsEditor?:(agent:DepartmentAgent,close:()=>void)=>React.ReactNode;
  guardrailsEditor?:(agent:DepartmentAgent,close:()=>void)=>React.ReactNode;
  /** Ordered flow in the scene (phase D.2): turn badge over the desk, greyed agents outside the flow, a short state
   * for the name plate, a control in the agent menu, and a banner over the scene. Owned by agent-flow. */
  agentBadge?:(agent:DepartmentAgent)=>React.ReactNode;agentFlowOff?:(agent:DepartmentAgent)=>boolean;agentNote?:(agent:DepartmentAgent)=>string;
  agentMenuExtra?:(agent:DepartmentAgent)=>React.ReactNode;sceneOverlay?:React.ReactNode;
  /** Last, separated entry of the agent menu: permanent deletion (phase E, owned by settings). */
  agentDanger?:(agent:DepartmentAgent)=>React.ReactNode;
  /** The department's planning coordinator has its own space apart from the turns: `coordinatorBadge` is its mark (instead of a
   * turn badge) and `coordinatorSlot` the empty place shown while there is none (owned by agent-flow). */
  coordinatorBadge?:(agent:DepartmentAgent)=>React.ReactNode;coordinatorSlot?:React.ReactNode;
  /** Dashed shortcut to create an agent, shown once at the end of the row of desks (owned by the app; null when the scene is full). */
  addAgentSlot?:React.ReactNode;
  /** Button at the end of the heading (expand the department to the whole window). */
  headerAction?:React.ReactNode;
  /** localStorage key for the scene height the user dragged (one per layout: split / expanded). */
  sceneHeightKey?:string;
  /** Compact summary under the scene (owned by the app). It only appears while the office has room left over; the scene's own size is never reduced for it. */
  quickInfo?:React.ReactNode}){
  const agentNames=Object.fromEntries(agents.map(agent=>[agent.id,agent.name]));
  const defaultModels=Object.fromEntries(agents.map(agent=>[agent.id,agent.defaultModel]));
  const defaultEfforts=Object.fromEntries(agents.map(agent=>[agent.id,agent.defaultEffort]));
  const [scene,setScene]=useState<HTMLDivElement|null>(null);
  // Measure against the actual desk row. A notice on a lower row may
  // already have enough space even when the mode controls wrap.
  useLayoutEffect(()=>{
    if(!scene)return;
    const wall=scene.querySelector<HTMLElement>(".department-wall");
    if(!wall)return;
    let observed:HTMLElement[]=[];
    const measure=()=>{
      const wallBox=wall.getBoundingClientRect();
      if(!wallBox.height)return;
      let boundary=wallBox.top;
      let top=wallBox.bottom;
      for(const el of observed){
        const box=el.getBoundingClientRect();
        if(el.matches(".scene-config-toggle,.flow-mode-scene"))boundary=Math.max(boundary,box.bottom);
        else top=Math.min(top,box.top);
      }
      const extra=(boundary+12-top)*wall.offsetHeight/wallBox.height;
      scene.style.setProperty("--notice-wall",Math.max(0,Math.ceil(wall.offsetHeight+extra))+"px");
    };
    const sizes=new ResizeObserver(measure);
    const refresh=()=>{
      const notices=Array.from(scene.querySelectorAll<HTMLElement>(".workstation > :is(.thought,.scene-bubble-stack)"));
      const next=notices.length?[...notices,...scene.querySelectorAll<HTMLElement>(".scene-config-toggle,.flow-mode-scene")]:[];
      if(next.length===observed.length&&next.every((el,i)=>el===observed[i]))return;
      observed=next;
      sizes.disconnect();
      if(!next.length){scene.style.removeProperty("--notice-wall");return}
      for(const el of next)sizes.observe(el);
      sizes.observe(scene);
      measure();
    };
    refresh();
    const changes=new MutationObserver(refresh);
    changes.observe(scene,{childList:true,subtree:true});
    return ()=>{changes.disconnect();sizes.disconnect();scene.style.removeProperty("--notice-wall")};
  },[scene]);
  const {floorHeight,setFloorHeight,floorRef,handleProps}=useSceneHeight(sceneHeightKey??SCENE_HEIGHT_KEY,language==="es");
  const [office,setOffice]=useState<HTMLElement|null>(null);
  const quickRef=useRef<HTMLDivElement|null>(null);
  const quickRoom=useQuickInfoRoom({office,scene,quickRef,enabled:!!quickInfo,sized:!!floorHeight});
  // Agent whose instructions are open over the scene (the agent menu closes while they are open).
  const [policy,setPolicy]=useState(false);
  const policyLabel=language==="es"?"Política del coordinador":"Coordinator policy";
  const [instructionsFor,setInstructionsFor]=useState<AgentId|null>(null);
  const instructionsAgent=instructionsFor?agents.find(agent=>agent.id===instructionsFor):undefined;
  useEffect(()=>{if(instructionsFor&&!instructionsAgent)setInstructionsFor(null)},[instructionsFor,instructionsAgent]);
  // Agent whose skills are open over the scene (same behaviour as the instructions panel).
  const [skillsFor,setSkillsFor]=useState<AgentId|null>(null);
  const skillsAgent=skillsFor?agents.find(agent=>agent.id===skillsFor):undefined;
  useEffect(()=>{if(skillsFor&&!skillsAgent)setSkillsFor(null)},[skillsFor,skillsAgent]);
  const [guardrailsFor,setGuardrailsFor]=useState<AgentId|null>(null);
  const guardrailsAgent=guardrailsFor?agents.find(agent=>agent.id===guardrailsFor):undefined;
  useEffect(()=>{if(guardrailsFor&&!guardrailsAgent)setGuardrailsFor(null)},[guardrailsFor,guardrailsAgent]);
  function closeGuardrails(){const id=guardrailsFor;setGuardrailsFor(null);setTimeout(()=>document.querySelector<HTMLButtonElement>(`[data-agent="${id}"] .agent-label`)?.focus(),0)}
  function closeSkills(){const id=skillsFor;setSkillsFor(null);setTimeout(()=>document.querySelector<HTMLButtonElement>(`[data-agent="${id}"] .agent-label`)?.focus(),0)}
  function closeInstructions(){const id=instructionsFor;setInstructionsFor(null);setTimeout(()=>document.querySelector<HTMLButtonElement>(`[data-agent="${id}"] .agent-label`)?.focus(),0)}
  const [nameDraft,setNameDraft]=useState("");
  const [nameError,setNameError]=useState(false);
  const selectedName=menu?agentNames[menu]??"":"";
  useEffect(()=>{setNameDraft(selectedName);setNameError(false)},[menu,selectedName]);
  const phase=run?.phase;
  // Several agents of a parallel stage working: name them all instead of only the first one.
  const status=workingAgents&&workingAgents.length>1&&(!chatAgent||workingAgents.includes(chatAgent))?`${t.working}: ${workingAgents.map(id=>agentNames[id]??id).join(", ")}`:chatAgent?`${t.chatWith} ${agentNames[chatAgent]}`:phase?t.phases[phase]:t.noRun;
  const working=(id:string)=>chatAgent===id||!!workingAgents?.includes(id)||(!chatAgent&&phase===agents.find(agent=>agent.id===id)?.provider);
  const thoughtFor=(id:string)=>chatAgent===id||workingAgents?.includes(id)?t.respondingThought:!chatAgent&&phase===agents.find(agent=>agent.id===id)?.provider?(phase==="codex"?t.codexThought:t.claudeThought):
    !chatAgent&&phase==="approval"&&agents.find(agent=>agent.id===id)?.provider==="claude"?t.approvalThought:undefined;
  // Name plate state: with the flow's note (phase D.2) "Idle" is left out, so it never reads "Idle · Turn 1".
  const plate=(agent:DepartmentAgent)=>{const note=agentNote?.(agent);const base=note?(working(agent.id)?`${t.working} · ${note}`:note):(working(agent.id)?t.working:t.idle);return agent.runtime==="ollama"?`Ollama · ${base}`:base};
  const coordinator=agents.find(agent=>agent.isCoordinator);
  const desks=agents.filter(agent=>!agent.isCoordinator);
  // One desk (the coordinator's own space and the agents' desks look alike; the coordinator has no turn badge, only its own mark).
  const station=(agent:DepartmentAgent)=><div className={"workstation"+(agentFlowOff?.(agent)?" is-flow-off":"")+(agent.isCoordinator?" is-coordinator":"")} key={agent.id} data-agent={agent.id} onContextMenu={e=>{e.preventDefault();setMenu(agent.id)}}>
    {agentNotice?.(agent)||(thoughtFor(agent.id)&&<span className="thought">{thoughtFor(agent.id)}</span>)}
    {agent.isCoordinator?coordinatorBadge?.(agent):agentBadge?.(agent)}
    <svg viewBox="0 0 168 154" className="desk-art" shapeRendering="crispEdges" aria-hidden="true" onClick={()=>setMenu(menu===agent.id?null:agent.id)}>
      <ellipse cx="84" cy="144" rx="69" ry="7" fill="#39756f" opacity=".35"/>
      <path d="M17 81h134v12H17z" fill="#493847"/><path d="M21 74h126l8 8H13z" fill="#d48355"/><path d="M24 76h120l4 4H20z" fill="#f2a66f"/>
      <path d="M23 92h10v40H23zm112 0h10v40h-10z" fill="#493847"/><path d="M110 92h25v38h-25z" fill="#ac674e"/><path d="M113 95h19v9h-19zm0 12h19v9h-19z" fill="#e59a6c"/><path d="M120 98h5v2h-5zm0 12h5v2h-5z" fill="#704d52"/>
      <path d="M53 27h55v43H53z" fill="#453746"/><path d="M57 23h47v4H57zm-7 8h3v35h-3zm58 0h3v35h-3z" fill="#453746"/><path d="M57 27h47v39H57z" fill="#e6d7c0"/><path d="M62 32h37v28H62z" fill="#365b70"/><path d="M65 35h31v22H65z" fill="#57c3c7"/><path d="M68 39h25v2H68zm0 5h25v2H68zm0 5h18v2H68z" fill="#a6ede2"/><path d="M74 70h14v4H74z" fill="#5d4a50"/>
      <path d="M32 68h17v5H32z" fill="#f4e3c0"/><path d="M35 65h12v2H35z" fill="#fff5d9"/><path d="M120 62h11v11h-11z" fill="#59a6ab"/><path d="M122 59h7v3h-7z" fill="#dce9d4"/>
      <path d="M63 76h35v4H63z" fill="#58444b"/><path d="M66 77h3v1h-3zm5 0h3v1h-3zm5 0h3v1h-3zm5 0h3v1h-3zm5 0h3v1h-3zm5 0h3v1h-3z" fill="#ffe4b3"/><path d="M101 76h5v6h-5z" fill="#4a6265"/><path d="M103 77h2v3h-2z" fill="#d7efdb"/>
      <path d="M38 72h12v2H38z" fill="#f8efd7"/><path d="M40 70h8v2h-8z" fill="#d9c59f"/>
      <path d="M65 108h38v23H65z" fill="#403849"/><path d="M69 112h30v15H69z" fill={tone(catalogKey(agent),"#416e68","#995c4c")}/><path d="M61 116h8v5h-8zm34 0h8v5h-8z" fill="#403849"/>
      <g className={working(agent.id)?"working":""}>
        <path d="M73 84h4v-5h5v-3h13v3h5v5h4v14h-4v7H76v-7h-3z" fill={tone(catalogKey(agent),"#3c3046","#633b36")}/>
        <path d="M76 85h22v16H76z" fill="#e9b991"/><path d="M74 89h3v7h-3zm23 0h3v7h-3z" fill="#d88f72"/>
        {agent.provider==="codex"?<path d="M74 82h5v-4h5v-3h11v4h4v4h-5v3H81v-2h-7z" fill="#51415a"/>:<path d="M74 82h5v-4h5v-3h12v4h4v8h-4v-3H81v4h-4v14h-4V91h-3V83h4zM96 88h4v17h-4z" fill="#a75f46"/>}
        <path d="M81 90h3v3h-3zm10 0h3v3h-3z" fill="#453344"/><path d="M85 94h4v3h-4z" fill="#d88f72"/><path d="M83 98h8v2h-8z" fill="#9a554d"/><path d="M78 87h3v2h-3zm14-1h4v2h-4z" fill={tone(catalogKey(agent),"#81758e","#d18a5f")}/>
        <path d="M84 101h9v7h-9z" fill="#dfa47e"/><path d="M72 107h32v23H72z" fill="#3e3748"/><path d="M76 108h24v19H76z" fill={tone(catalogKey(agent),"#4f998b","#d68265")}/><path d="M83 108h10l-4 5h-3z" fill="#f2d6ad"/><path d="M86 113h4v10h-4z" fill={tone(catalogKey(agent),"#a5e2d2","#f2bd8c")}/>
        <path d="M72 110h5v11h-5zm23 0h5v11h-5z" fill={tone(catalogKey(agent),"#397a70","#bd6e58")}/><path d="M74 117h3v7h-3zm21 0h3v7h-3z" fill="#e9b991"/><path d="M78 124h5v2h-5zm14 0h5v2h-5z" fill={tone(catalogKey(agent),"#b6eee1","#f3c69a")}/><path d="M80 116h3v3h-3zm13 0h3v3h-3z" fill={tone(catalogKey(agent),"#d6f4e9","#ffe2b5")}/>
      </g>
      <path d="M66 132h39v6H66z" fill="#403849"/><path d="M82 138h7v9h-7zm-12 8h31v4H70z" fill="#403849"/>
    </svg>
    <button className="agent-label" title={`${agentNames[agent.id]} · ${plate(agent)}`} aria-expanded={menu===agent.id} onClick={()=>setMenu(menu===agent.id?null:agent.id)}><strong>{agentNames[agent.id]}</strong><span>{plate(agent)} · ⋯</span></button>
    {agent.runtime!=="ollama"&&<UsageDisplay t={t} language={language} name={agentNames[agent.id]} snapshot={usage[agent.provider]} onRefresh={()=>onRefreshUsage(agent.provider)} onOpen={()=>setMenu(null)} scene={scene}/>}
    {menu===agent.id&&scene&&createPortal(<div data-department-panel-for={agent.id} className="agent-menu" role="group" aria-label={`${t.agentOptions} ${agentNames[agent.id]}`}><button disabled={disabled} onClick={()=>onAddress(agent.id)}>{t.directMessage}</button>{agentMenuExtra?.(agent)}{instructionsEditor&&<button type="button" className="agent-menu-instructions" aria-haspopup="dialog" onClick={()=>{setMenu(null);setSkillsFor(null);setGuardrailsFor(null);setPolicy(false);setInstructionsFor(agent.id)}}><span>{t.instructionsButton}</span><small>{agent.instructions?`📝 ${t.instructionsSet}`:t.instructionsNone}</small></button>}{instructionsEditor&&agent.isCoordinator&&agent.departmentId&&<button type="button" aria-haspopup="dialog" onClick={()=>{setMenu(null);setSkillsFor(null);setGuardrailsFor(null);setPolicy(true);setInstructionsFor(agent.id)}}>{policyLabel}</button>}{skillsEditor&&<button type="button" className="agent-menu-instructions agent-menu-skills" aria-haspopup="dialog" onClick={()=>{setMenu(null);setInstructionsFor(null);setGuardrailsFor(null);setSkillsFor(agent.id)}}><span>{t.skillsButton}</span><small>{t.skillsManage}</small></button>}{guardrailsEditor&&<button type="button" className="agent-menu-instructions agent-menu-guardrails" aria-haspopup="dialog" onClick={()=>{setMenu(null);setInstructionsFor(null);setSkillsFor(null);setGuardrailsFor(agent.id)}}><span>{t.guardrailsButton}</span><small>{t.guardrailsManage}</small></button>}<form className="model-setting" onSubmit={e=>{e.preventDefault();void onRename(agent.id,nameDraft).then(ok=>setNameError(!ok))}}><label htmlFor={`agent-name-${agent.id}`}>{t.agentName}</label><input id={`agent-name-${agent.id}`} value={nameDraft} maxLength={24} onChange={e=>{setNameDraft(e.target.value);setNameError(false)}} aria-invalid={nameError} aria-describedby={nameError?`agent-name-error-${agent.id}`:undefined}/><small>{t.agentNameHint}</small>{nameError&&<small className="error" id={`agent-name-error-${agent.id}`}>{t.agentNameError}</small>}<button type="submit">{t.saveName}</button></form><label className="model-setting">{t.modelSetting}<select value={defaultModels[agent.id]??""} disabled={disabled} onChange={e=>onSetModel(agent.id,e.target.value)}><option value="">{t.clientDefault}</option>{defaultModels[agent.id]&&!catalog[catalogKey(agent)].some(m=>m.id===defaultModels[agent.id])&&<option value={defaultModels[agent.id]??""}>{defaultModels[agent.id]} ({t.unverified})</option>}{catalog[catalogKey(agent)].map(model=><option key={model.id} value={model.id}>{model.label}</option>)}</select></label><label className="model-setting">{t.thinkingLevel}<select value={defaultEfforts[agent.id]??""} disabled={disabled||!(catalog[catalogKey(agent)].find(model=>model.id===defaultModels[agent.id])?.efforts.length)} onChange={e=>onSetEffort(agent.id,e.target.value)}><option value="">{t.clientDefault}</option>{(catalog[catalogKey(agent)].find(model=>model.id===defaultModels[agent.id])?.efforts??[]).map(level=><option key={level} value={level}>{level}</option>)}</select></label><button disabled={catalogLoading[catalogKey(agent)]} onClick={()=>void onRefresh(catalogKey(agent))}>{catalogLoading[catalogKey(agent)]?t.loadingModelsButton:t.refreshModels}</button>{agent.runtime==="ollama"&&<OllamaWarning language={language}/>}{catalogError[catalogKey(agent)]&&<small>{t.catalogError} {localizeMessage(catalogError[catalogKey(agent)]!,language)}</small>}<AgentOrganize language={language} t={t} agent={agent} everyone={everyone} departments={departments} activeDepartmentId={activeDepartmentId} disabled={disabled} locked={locked} onMove={onMove} onDuplicate={onDuplicate} onMoved={()=>{setMenu(null);setTimeout(()=>document.querySelector<HTMLElement>(".department-scene .agent-label, .department-team-control button")?.focus(),0)}}/><AgentFolder agent={agent} language={language} className="is-scene"/><button disabled={disabled} onClick={()=>void onRemove(agent.id)}>{t.removeAgent}</button><small>{t.removeHint}</small>{agentDanger?.(agent)}</div>,scene)}
  </div>;
  return <section className={`department ${styles.office}`} aria-label={t.departmentLabel} ref={setOffice}>
    <div className="department-heading"><div><div className="department-title"><h2>{t.department}</h2>{switcher}</div></div><div className="department-heading-side"><span className="department-status">{status}</span>{headerAction}</div></div>
    <div className={`department-scene ${styles.scene} ${floorHeight?styles.sized:""}`} style={floorHeight?{"--preferred-floor-height":floorHeight+"px"} as React.CSSProperties:undefined} ref={setScene}>
      {sceneTools}
      {sceneOverlay}
      <div className="department-wall" aria-hidden="true">
        <div className="wall-shelf"><i/><i/><i/><i/><i/><i/><i/><i/><i/></div>
        <div className="wall-picture"><i/><i/><i/></div>
        <div className="wall-board"><span>AGENTS</span><i/><i/><i/></div>
        <div className="wall-window"><i/><i/><i/><i/></div>
      </div>
      <div ref={floorRef} className={`department-floor ${styles.floor}`}>
        <div className="floor-decorations" aria-hidden="true"><span className="department-rug"/><span className="floor-plant plant-left"><i/><i/><i/><b/></span><span className="floor-plant plant-right"><i/><i/><i/><b/></span></div>
        {coordinator||coordinatorSlot?<div data-tour="coordinator" className="department-desks coordinator-desks">{coordinator?station(coordinator):coordinatorSlot}</div>:null}
        <div className="department-desks">
          {desks.map(station)}
          {addAgentSlot}
        </div>
      </div>
      {instructionsAgent&&instructionsEditor&&<div className="agent-menu scene-config agent-instructions-panel" role="dialog" aria-label={`${policy?policyLabel:t.instructionsFor} ${instructionsAgent.name}`}>{instructionsEditor(instructionsAgent,closeInstructions,policy)}</div>}
      {guardrailsAgent&&guardrailsEditor&&<div className="agent-menu scene-config agent-instructions-panel agent-guardrails-panel" role="dialog" aria-label={`${t.guardrailsFor} ${guardrailsAgent.name}`}>{guardrailsEditor(guardrailsAgent,closeGuardrails)}</div>}
      {skillsAgent&&skillsEditor&&<div className="agent-menu scene-config agent-instructions-panel agent-skills-panel" role="dialog" aria-label={`${t.skillsFor} ${skillsAgent.name}`}>{skillsEditor(skillsAgent,closeSkills)}</div>}
    </div>
    <div className={styles.resize} role="separator" aria-orientation="horizontal" tabIndex={0} {...handleProps}/>
    {quickInfo&&quickRoom&&<div ref={quickRef} className={styles.quick}>{quickInfo}</div>}
    <p className="visually-hidden">{agents.map(agent=>`${agentNames[agent.id]}: ${plate(agent)}${thoughtFor(agent.id)?` (${thoughtFor(agent.id)})`:""}`).join(" · ")} · {status}</p>
  </section>
}
