import React,{useLayoutEffect,useRef,useState} from "react";
import {PROVIDERS,providerKey,providerLabel,type Language,type DepartmentAgent,type DepartmentInfo,type Provider} from "../../../web/types";
import {departmentDisplayName,type UIStrings} from "../../../web/i18n";
import {usePopover,moveMenuFocus} from "../../../web/popover";
import {validAgentName,sameAgentName} from "../../agents-chat";

const providerNames: Record<Provider,string> = {codex:"Codex",claude:"Claude",antigravity:"Antigravity"};
const copy={
  en:{switchDepartment:"Switch department",current:"Current department",departments:"Departments",newDepartment:"New department",departmentName:"Department name",create:"Create and open",cancel:"Cancel",manage:"Manage departments and agents…",busy:"Wait for the current step to finish before switching.",
    agentCount:(n:number)=>n===1?"1 agent":`${n} agents`,
    team:"Agents",addAgent:"Add agent",teamOf:"Agents of",here:"In this department",hereEmpty:"Nobody here yet.",lobby:"In the lobby",lobbyEmpty:"The lobby is empty.",elsewhere:"In other departments",
    sendToLobby:"Send to lobby",bring:"Bring here",showAgain:"Show",hidden:"hidden",createNew:"Create a new agent",name:"Name",provider:"Provider",create2:"Create here",nameTaken:"Name already used here",
    empty:"This department is empty. Use “Add agent” to bring someone in.",loading:"Loading agents…",manageAgents:"Open agent settings",close:"Close"},
  es:{switchDepartment:"Cambiar de departamento",current:"Departamento actual",departments:"Departamentos",newDepartment:"Nuevo departamento",departmentName:"Nombre del departamento",create:"Crear y abrir",cancel:"Cancelar",manage:"Administrar departamentos y agentes…",busy:"Espera a que termine la acción en curso para cambiar de departamento.",
    agentCount:(n:number)=>n===1?"1 agente":`${n} agentes`,
    team:"Agentes",addAgent:"Agregar agente",teamOf:"Agentes de",here:"En este departamento",hereEmpty:"Todavía no hay nadie.",lobby:"En el lobby",lobbyEmpty:"El lobby está vacío.",elsewhere:"En otros departamentos",
    sendToLobby:"Enviar al lobby",bring:"Traer aquí",showAgain:"Mostrar",hidden:"oculto",createNew:"Crear un agente nuevo",name:"Nombre",provider:"Proveedor",create2:"Crear aquí",nameTaken:"Ese nombre ya se usa aquí",
    empty:"Este departamento está vacío. Usa «Agregar agente» para traer a alguien.",loading:"Cargando agentes…",manageAgents:"Abrir ajustes de agentes",close:"Cerrar"},
};

export function DepartmentSwitcher({language,departments,agents,activeDepartmentId,locked,disabled,onSwitch,onCreate,onManage,statusOf,attention}:{language:Language;departments:DepartmentInfo[];agents:DepartmentAgent[];activeDepartmentId:string;locked:boolean;disabled:boolean;onSwitch:(id:string)=>Promise<boolean>;onCreate:(name:string)=>Promise<DepartmentInfo|null>;onManage:()=>void;
  /** What each department reports (flow working, approval, failure, finished): shown next to its name. */
  statusOf?:(id:string)=>React.ReactNode;
  /** Mark on the closed switcher when another department needs the user. */
  attention?:React.ReactNode}){
  const c=copy[language];
  const menu=usePopover();
  const [creating,setCreating]=useState(false);
  const [name,setName]=useState("");
  const active=departments.find(department=>department.id===activeDepartmentId);
  const count=(id:string)=>agents.filter(agent=>agent.departmentId===id&&agent.enabled).length;
  function toggle(){setCreating(false);setName("");menu.setOpen(!menu.open)}
  async function choose(id:string){if(id!==activeDepartmentId&&!await onSwitch(id))return;menu.close()}
  async function create(e:React.FormEvent){e.preventDefault();const clean=name.trim();if(!clean||clean.length>40)return;const department=await onCreate(clean);if(department&&await onSwitch(department.id)){setName("");setCreating(false);menu.close()}}
  return <div className="department-switcher">
    <button ref={menu.trigger} data-tour="departments" type="button" className="department-switcher-toggle" aria-haspopup="menu" aria-expanded={menu.open} aria-label={`${c.switchDepartment}. ${c.current}: ${active?departmentDisplayName(active,language):""}`} disabled={disabled} onClick={toggle}>
      <span className="department-switcher-icon" aria-hidden="true">▦</span><span className="department-switcher-name">{active?departmentDisplayName(active,language):"…"}</span><span className="department-switcher-caret" aria-hidden="true">▾</span>{attention}
    </button>
    {menu.open&&<div ref={menu.panel} className="popover-menu department-switcher-menu" role="menu" aria-label={c.departments} onKeyDown={e=>{menu.onPanelKeyDown(e);if(!creating)moveMenuFocus(e)}}>
      {locked&&<p className="popover-note" role="note">{c.busy}</p>}
      {departments.map(department=><button key={department.id} type="button" role="menuitemradio" aria-checked={department.id===activeDepartmentId} disabled={locked&&department.id!==activeDepartmentId} onClick={()=>void choose(department.id)}>
        <span className="menu-check" aria-hidden="true">{department.id===activeDepartmentId?"✓":""}</span><span className="menu-text">{departmentDisplayName(department,language)}{statusOf?.(department.id)}</span><small>{c.agentCount(count(department.id))}</small>
      </button>)}
      <hr role="separator"/>
      {creating?<form className="department-switcher-create" onSubmit={e=>void create(e)}>
        <label htmlFor="switcher-new-department">{c.departmentName}</label>
        <input id="switcher-new-department" data-autofocus autoFocus value={name} maxLength={40} onChange={e=>setName(e.target.value)} onKeyDown={e=>{if(e.key==="Escape"){e.preventDefault();e.stopPropagation();setCreating(false)}}}/>
        <span className="inline-actions"><button type="submit" className="compact" disabled={!name.trim()||locked}>{c.create}</button><button type="button" className="alt compact" onClick={()=>setCreating(false)}>{c.cancel}</button></span>
      </form>:<button type="button" role="menuitem" disabled={locked} onClick={()=>setCreating(true)}><span className="menu-check" aria-hidden="true">+</span><span className="menu-text">{c.newDepartment}</span></button>}
      <button type="button" role="menuitem" onClick={()=>{menu.close(false);onManage()}}><span className="menu-check" aria-hidden="true">⚙</span><span className="menu-text">{c.manage}</span></button>
    </div>}
  </div>;
}

type TeamProps={language:Language;t:UIStrings;agents:DepartmentAgent[];departments:DepartmentInfo[];activeDepartmentId:string;loading:boolean;disabled:boolean;error:string;
  onMove:(id:string,departmentId:string|null)=>Promise<boolean>;onRestore:(id:string)=>Promise<boolean>;onAdd:(name:string,provider:Provider,departmentId:string|null)=>Promise<boolean>;onManage:()=>void};

/** The bar under the scene: who is here, and a panel to bring agents in, create them, or send them to the lobby. */
export function DepartmentTeam({language,t,agents,departments,activeDepartmentId,loading,disabled,error,onMove,onRestore,onAdd,onManage}:TeamProps){
  const c=copy[language];
  const panel=usePopover();
  const [name,setName]=useState("");
  const [provider,setProvider]=useState<Provider>("codex");
  const [invalid,setInvalid]=useState(false);
  const nameInput=useRef<HTMLInputElement>(null);
  // Open towards the side of the window with more room, and never past its edge.
  const [placement,setPlacement]=useState<{up:boolean;maxHeight:number}>({up:true,maxHeight:560});
  useLayoutEffect(()=>{if(!panel.open)return;function place(){const box=panel.trigger.current?.getBoundingClientRect();if(!box)return;const above=box.top-16,below=window.innerHeight-box.bottom-16;setPlacement({up:above>=below,maxHeight:Math.max(220,Math.min(560,Math.max(above,below)))})}place();window.addEventListener("resize",place);return()=>window.removeEventListener("resize",place)},[panel.open]);
  const department=departments.find(item=>item.id===activeDepartmentId);
  const departmentName=department?departmentDisplayName(department,language):"";
  const here=agents.filter(agent=>agent.departmentId===activeDepartmentId);
  const present=here.filter(agent=>agent.enabled);
  const lobby=agents.filter(agent=>agent.departmentId===null);
  const elsewhere=agents.filter(agent=>agent.departmentId!==null&&agent.departmentId!==activeDepartmentId);
  const taken=(value:string)=>here.some(agent=>sameAgentName(agent.name,value));
  const departmentOf=(id:string|null)=>{const found=departments.find(item=>item.id===id);return found?departmentDisplayName(found,language):""};
  async function act(action:()=>Promise<boolean>){await action();panel.keepFocus()}
  // Stays open after creating: the name is cleared, the provider kept and focus returns to the name, so Enter creates the next one right away.
  async function create(e:React.FormEvent){e.preventDefault();if(disabled)return;if(!validAgentName(name)||taken(name)){setInvalid(true);nameInput.current?.focus();return}if(await onAdd(name,provider,activeDepartmentId)){setName("");setInvalid(false)}requestAnimationFrame(()=>nameInput.current?.focus())}
  const row=(agent:DepartmentAgent,detail:string,action:React.ReactNode)=><li key={agent.id}><span className={`agent-avatar small provider-${providerKey(agent)}`} aria-hidden="true">{agent.name.slice(0,1).toUpperCase()}</span><span className="team-identity"><strong>{agent.name}</strong><small>{detail}</small></span>{action}</li>;
  return <div className="add-agents department-team">
    <span className="department-team-summary">{loading?c.loading:present.length===0?c.empty:<>{present.map(agent=><span key={agent.id} className="team-chip"><span className={`agent-avatar tiny provider-${providerKey(agent)}`} aria-hidden="true">{agent.name.slice(0,1).toUpperCase()}</span>{agent.name}</span>)}</>}</span>
    <div className="department-team-control">
      <button ref={panel.trigger} data-tour="add-agent" type="button" className="compact" aria-haspopup="dialog" aria-expanded={panel.open} disabled={loading} onClick={()=>panel.setOpen(!panel.open)}>+ {c.addAgent}</button>
      {panel.open&&<div ref={panel.panel} tabIndex={-1} className={"team-panel"+(placement.up?"":" opens-down")} style={{maxHeight:placement.maxHeight}} role="dialog" aria-label={`${c.teamOf} ${departmentName}`} onKeyDown={panel.onPanelKeyDown}>
        <div className="team-panel-header panel-head"><strong>{c.teamOf} {departmentName}</strong><button type="button" className="icon-button" aria-label={c.close} onClick={()=>panel.close()}>×</button></div>
        {error&&<p className="error" role="alert">{error}</p>}
        <section aria-label={c.here}><h3>{c.here}</h3>
          {here.length?<ul className="team-list">{here.map(agent=>row(agent,providerLabel(agent)+(agent.enabled?"":` · ${c.hidden}`),agent.enabled
            ?<button type="button" className="alt compact" disabled={disabled} onClick={()=>void act(()=>onMove(agent.id,null))} aria-label={`${c.sendToLobby}: ${agent.name}`}>{c.sendToLobby}</button>
            :<button type="button" className="compact" disabled={disabled} onClick={()=>void act(()=>onRestore(agent.id))} aria-label={`${c.showAgain}: ${agent.name}`}>{c.showAgain}</button>))}</ul>:<p>{c.hereEmpty}</p>}
        </section>
        <section aria-label={c.lobby}><h3>{c.lobby}</h3>
          {lobby.length?<ul className="team-list">{lobby.map(agent=>row(agent,taken(agent.name)?c.nameTaken:providerLabel(agent),<button type="button" className="compact" disabled={disabled||taken(agent.name)} onClick={()=>void act(()=>onMove(agent.id,activeDepartmentId))} aria-label={`${c.bring}: ${agent.name}`}>{c.bring}</button>))}</ul>:<p>{c.lobbyEmpty}</p>}
        </section>
        {elsewhere.length>0&&<section aria-label={c.elsewhere}><h3>{c.elsewhere}</h3>
          <ul className="team-list">{elsewhere.map(agent=>row(agent,taken(agent.name)?c.nameTaken:`${providerLabel(agent)} · ${departmentOf(agent.departmentId)}`,<button type="button" className="alt compact" disabled={disabled||taken(agent.name)} onClick={()=>void act(()=>onMove(agent.id,activeDepartmentId))} aria-label={`${c.bring}: ${agent.name}`}>{c.bring}</button>))}</ul>
        </section>}
        <form className="team-create" onSubmit={e=>void create(e)}>
          <h3>{c.createNew}</h3>
          <div className="team-create-fields">
            <label>{c.name}<input ref={nameInput} value={name} maxLength={24} placeholder="director visual" readOnly={disabled} aria-disabled={disabled} onChange={e=>{setName(e.target.value);setInvalid(false)}} aria-invalid={invalid} aria-describedby="team-create-hint"/></label>
            <label>{c.provider}<select value={provider} disabled={disabled} onChange={e=>setProvider(e.target.value as Provider)}>{PROVIDERS.map(id=><option key={id} value={id}>{providerNames[id]}</option>)}</select></label>
            <button type="submit" disabled={disabled||!name.trim()}>{c.create2}</button>
          </div>
          <small id="team-create-hint" className={invalid?"error":undefined}>{invalid?t.agentNameError:t.agentNameHint}</small>
        </form>
        <button type="button" className="link-button" onClick={()=>{panel.close(false);onManage()}}>{c.manageAgents} →</button>
      </div>}
    </div>
  </div>;
}
