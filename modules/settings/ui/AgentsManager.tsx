import styles from "./AgentsManager.module.css";
import React,{useEffect,useLayoutEffect,useRef,useState} from "react";
import {PROVIDERS,providerKey,providerLabel,type Language,type Provider,type Runtime,type DepartmentAgent,type DepartmentInfo} from "../../../web/types";
import {OllamaChoice,newAgentDraft,canCreateLocal,rememberOllamaModel} from "../../ollama";
import {departmentDisplayName,type UIStrings} from "../../../web/i18n";
import type {ChatRestored} from "../../../web/transport";
import {DeleteDepartmentDialog} from "./DeleteDepartment";
import {usePopover,moveMenuFocus} from "../../../web/popover";
import {DepartmentFolders} from "./DepartmentFolders";
import {AgentInstructionsEditor} from "./AgentInstructions";
import {AgentSkillsEditor,DepartmentSkillsEditor,SkillsBudgetSettings} from "../../agent-skills";
import {GuardrailsEditor} from "../../guardrails";
import {AgentFolder} from "./AgentFolder";
import {DeleteAgentDialog,DeletedAgentsPanel} from "./DeleteAgent";
import {cleanAgentName,validAgentName,sameAgentName,DeletedChatsPanel} from "../../agents-chat";

const providerNames: Record<Provider,string> = {codex:"Codex",claude:"Claude",antigravity:"Antigravity"};
const LOBBY="__lobby__";

export type AgentsManagerProps={
  agents:DepartmentAgent[];departments:DepartmentInfo[];activeDepartmentId:string;
  onAddAgent:(name:string,provider:Provider,departmentId:string|null,runtime?:Runtime,model?:string)=>Promise<boolean>;
  /** Settings > Providers > Ollama: the local-model option is offered only when it is on; the platform is the starting choice. */
  ollamaEnabled?:boolean;ollamaPlatform?:Provider;
  onMoveAgent:(id:string,departmentId:string|null)=>Promise<boolean>;
  onDuplicateAgent:(id:string,departmentId:string|null)=>Promise<boolean>;
  onRestoreAgent:(id:string)=>Promise<boolean>;
  onRenameAgent:(id:string,name:string)=>Promise<boolean>;
  onSaveInstructions:(id:string,instructions:string)=>Promise<void>;
  onCreateDepartment:(name:string)=>Promise<DepartmentInfo|null>;
  onRenameDepartment:(id:string,name:string)=>Promise<boolean>;
  onDeleteDepartment:(id:string,mode:"lobby"|"delete")=>Promise<boolean>;
  onActivateDepartment:(id:string)=>Promise<boolean>;
  /** Active agents and their order in the department's flow (phase D.2; rendered by agent-flow). */
  flowOrder?:(departmentId:string)=>React.ReactNode;
  /** Phase E: an agent was deleted for good / restored from the trash (the app updates its lists). */
  onAgentDeleted?:(id:string)=>void;
  onAgentRestored?:(agent:DepartmentAgent)=>void;
  /** Deleted chats: restoring one (the chat list reloads) and a counter that changes whenever a chat is deleted or undone. */
  onChatRestored?:(restored:ChatRestored)=>void;chatTrashVersion?:number;
};

const copy={
  en:{spaces:"Spaces",lobby:"Lobby",lobbyFull:"Lobby (out of department)",lobbyHint:"Agents waiting outside every department. They keep their settings and private chats.",lobbyEmpty:"The lobby is empty. Agents you send out of a department wait here.",
    departmentHint:"Agents here appear in the scene and can chat when this department is open.",departmentEmpty:"This department has no agents yet. Create one above or bring one from the lobby.",
    newDepartment:"New department",departmentName:"Department name",create:"Create",cancel:"Cancel",save:"Save",rename:"Rename",renameDepartment:"Rename department",departmentNameHint:"1–40 characters, unique.",
    inScene:"Open in scene",openInScene:"Open in the scene",agentCount:(n:number)=>n===1?"1 agent":`${n} agents`,
    addTitle:"New agent",addTo:"Create in",name:"Name",provider:"Provider",add:"Add agent",fromLobby:"From the lobby",bring:"Bring",
    actionsFor:"Actions for",moveTo:"Move to",duplicateIn:"Duplicate in",sendToLobby:"Send to lobby",showAgain:"Show in the department again",renameAgent:"Rename",hidden:"Hidden",agentNameFor:"New name for",instructions:"Instructions",editGuardrails:"Guardrails…",editInstructions:"Edit instructions",editPolicy:"Coordinator policy",editSkills:"Skills",hasInstructions:"With instructions",folderAndId:"Folder and id",deleteAgent:"Delete agent…",hiddenCount:(n:number)=>n===1?"1 hidden agent: show it again or delete it from its ⋯ menu.":`${n} hidden agents: show them again or delete them from their ⋯ menu.`},
  es:{spaces:"Espacios",lobby:"Lobby",lobbyFull:"Lobby (sin departamento)",lobbyHint:"Agentes que esperan fuera de todo departamento. Conservan su configuración y sus chats privados.",lobbyEmpty:"El lobby está vacío. Aquí esperan los agentes que saques de un departamento.",
    departmentHint:"Los agentes de aquí aparecen en la escena y pueden chatear cuando este departamento está abierto.",departmentEmpty:"Este departamento aún no tiene agentes. Crea uno arriba o tráelo del lobby.",
    newDepartment:"Nuevo departamento",departmentName:"Nombre del departamento",create:"Crear",cancel:"Cancelar",save:"Guardar",rename:"Renombrar",renameDepartment:"Renombrar departamento",departmentNameHint:"De 1 a 40 caracteres, sin repetir.",
    inScene:"Abierto en la escena",openInScene:"Abrir en la escena",agentCount:(n:number)=>n===1?"1 agente":`${n} agentes`,
    addTitle:"Nuevo agente",addTo:"Crear en",name:"Nombre",provider:"Proveedor",add:"Agregar agente",fromLobby:"Desde el lobby",bring:"Traer",
    actionsFor:"Acciones para",moveTo:"Mover a",duplicateIn:"Duplicar en",sendToLobby:"Enviar al lobby",showAgain:"Mostrar de nuevo en el departamento",renameAgent:"Renombrar",hidden:"Oculto",agentNameFor:"Nuevo nombre para",instructions:"Instrucciones",editGuardrails:"Guardrails…",editInstructions:"Editar instrucciones",editPolicy:"Política del coordinador",editSkills:"Skills",hasInstructions:"Con instrucciones",folderAndId:"Carpeta e id",deleteAgent:"Eliminar agente…",hiddenCount:(n:number)=>n===1?"1 agente oculto: muéstralo de nuevo o elimínalo desde su menú ⋯.":`${n} agentes ocultos: muéstralos de nuevo o elimínalos desde su menú ⋯.`},
};
type Copy=typeof copy.en;

function AgentCard({agent,everyone,departments,destinations,c,t,language,busy,onMove,onDuplicate,onRestore,onRename,onSaveInstructions,onDeleted}:{agent:DepartmentAgent;everyone:DepartmentAgent[];departments:DepartmentInfo[];destinations:{id:string;label:string}[];c:Copy;t:UIStrings;language:Language;busy:boolean;onMove:(id:string|null)=>void;onDuplicate:(id:string|null)=>void;onRestore:()=>void;onRename:(name:string)=>Promise<boolean>;onSaveInstructions:(id:string,instructions:string)=>Promise<void>;onDeleted?:(id:string)=>void}){
  const [deleting,setDeleting]=useState(false);
  const [instructionsOpen,setInstructionsOpen]=useState<false|"instructions"|"policy">(false);
  const [skillsOpen,setSkillsOpen]=useState(false);
  const [guardrailsOpen,setGuardrailsOpen]=useState(false);
  const [folderOpen,setFolderOpen]=useState(false);
  const menu=usePopover();
  const [editing,setEditing]=useState(false);
  const [draft,setDraft]=useState(agent.name);
  const [invalid,setInvalid]=useState(false);
  const input=useRef<HTMLInputElement>(null);
  // Open upwards when the scrolling settings area has little room below the card.
  const [up,setUp]=useState(false);
  useLayoutEffect(()=>{if(!menu.open)return;const box=menu.trigger.current?.getBoundingClientRect();const area=menu.trigger.current?.closest(".settings-content")?.getBoundingClientRect();if(box&&area)setUp(area.bottom-box.bottom<280&&box.top-area.top>area.bottom-box.bottom)},[menu.open]);
  useEffect(()=>{if(editing)input.current?.select()},[editing]);
  const others=destinations.filter(item=>item.id!==(agent.departmentId??LOBBY));
  const departmentTargets=others.filter(item=>item.id!==LOBBY);
  const run=(action:()=>void,restoreFocus=true)=>{menu.close(restoreFocus);action()};
  async function saveName(e:React.FormEvent){e.preventDefault();const clean=cleanAgentName(draft);if(clean===agent.name){setEditing(false);return}if(!validAgentName(clean)||!await onRename(clean)){setInvalid(true);return}setEditing(false)}
  return <li className={styles.card+" agent-card"+(agent.enabled?"":" is-hidden")+(instructionsOpen||skillsOpen||guardrailsOpen||folderOpen?" is-editing-instructions":"")}>
    <span className={`agent-avatar provider-${providerKey(agent)}`} aria-hidden="true">{agent.name.slice(0,1).toUpperCase()}</span>
    {editing?<form className="agent-card-rename" onSubmit={e=>void saveName(e)} onKeyDown={e=>{if(e.key==="Escape"){e.preventDefault();e.stopPropagation();setEditing(false);menu.trigger.current?.focus()}}}>
      <input ref={input} value={draft} maxLength={24} aria-label={`${c.agentNameFor} ${agent.name}`} aria-invalid={invalid} aria-describedby={`rename-hint-${agent.id}`} onChange={e=>{setDraft(e.target.value);setInvalid(false)}}/>
      <small id={`rename-hint-${agent.id}`} className={invalid?"error":undefined}>{invalid?t.agentNameError:t.agentNameHint}</small>
      <span className="agent-card-rename-actions"><button type="submit" className="compact" disabled={busy}>{c.save}</button><button type="button" className="alt compact" onClick={()=>setEditing(false)}>{c.cancel}</button></span>
    </form>:<span className="agent-card-identity"><strong>{agent.name}</strong><small>{providerLabel(agent)}{!agent.enabled&&<span className="agent-card-badge">{c.hidden}</span>}{agent.instructions&&<span className="agent-card-badge is-instructions">📝 {c.hasInstructions}</span>}</small></span>}
    {!editing&&<div className="agent-card-menu">
      <button ref={menu.trigger} type="button" className="icon-button" aria-label={`${c.actionsFor} ${agent.name}`} aria-haspopup="menu" aria-expanded={menu.open} disabled={busy} onClick={()=>menu.setOpen(!menu.open)}>⋯</button>
      {menu.open&&<div ref={menu.panel} className={styles.menu+" popover-menu"+(up?" opens-up":"")} role="menu" aria-label={`${c.actionsFor} ${agent.name}`} onKeyDown={e=>{menu.onPanelKeyDown(e);moveMenuFocus(e)}}>
        {!agent.enabled&&agent.departmentId!==null&&<button type="button" role="menuitem" onClick={()=>run(onRestore)}>{c.showAgain}</button>}
        <button type="button" role="menuitem" onClick={()=>run(()=>{setDraft(agent.name);setInvalid(false);setEditing(true)},false)}>{c.renameAgent}</button>
        <button type="button" role="menuitem" onClick={()=>run(()=>{setSkillsOpen(false);setGuardrailsOpen(false);setInstructionsOpen("instructions")},false)}>{c.editInstructions}</button>
        {agent.isCoordinator&&agent.departmentId&&<button type="button" role="menuitem" onClick={()=>run(()=>{setSkillsOpen(false);setGuardrailsOpen(false);setInstructionsOpen("policy")},false)}>{c.editPolicy}</button>}
        <button type="button" role="menuitem" onClick={()=>run(()=>{setInstructionsOpen(false);setGuardrailsOpen(false);setSkillsOpen(true)},false)}>{c.editSkills}</button>
        <button type="button" role="menuitem" onClick={()=>run(()=>{setInstructionsOpen(false);setSkillsOpen(false);setGuardrailsOpen(true)},false)}>{c.editGuardrails}</button>
        <button type="button" role="menuitem" aria-expanded={folderOpen} onClick={()=>run(()=>setFolderOpen(open=>!open),false)}>{c.folderAndId}</button>
        {agent.departmentId!==null&&<button type="button" role="menuitem" onClick={()=>run(()=>onMove(null))}>{c.sendToLobby}</button>}
        {departmentTargets.length>0&&<><span className={styles.group} role="presentation">{c.moveTo}</span>
          {departmentTargets.map(item=><button className={styles.target} key={"m"+item.id} type="button" role="menuitem" aria-label={`${c.moveTo} ${item.label}`} onClick={()=>run(()=>onMove(item.id))}>{item.label}</button>)}</>}
        <span className={styles.group} role="presentation">{c.duplicateIn}</span>
        {others.map(item=><button className={styles.target} key={"d"+item.id} type="button" role="menuitem" aria-label={`${c.duplicateIn} ${item.label}`} onClick={()=>run(()=>onDuplicate(item.id===LOBBY?null:item.id))}>{item.label}</button>)}
        {onDeleted&&<><span className="popover-menu-separator" role="separator"/><button type="button" role="menuitem" className="menu-danger" onClick={()=>run(()=>setDeleting(true),false)}>{c.deleteAgent}</button></>}
      </div>}
    </div>}
    {deleting&&onDeleted&&<DeleteAgentDialog agent={agent} language={language} onClose={()=>{setDeleting(false);menu.trigger.current?.focus()}} onDeleted={id=>{setDeleting(false);onDeleted(id)}}/>}
    {instructionsOpen&&<AgentInstructionsEditor policy={instructionsOpen==="policy"} agent={agent} language={language} onSave={onSaveInstructions} onClose={()=>{setInstructionsOpen(false);menu.trigger.current?.focus()}}/>}
    {folderOpen&&<div className="agent-card-folder"><AgentFolder agent={agent} language={language}/><button type="button" className="agent-instructions-close" aria-label="×" onClick={()=>{setFolderOpen(false);menu.trigger.current?.focus()}}>×</button></div>}
    {guardrailsOpen&&<GuardrailsEditor owner={{kind:"agent",id:agent.id}} name={agent.name} language={language} disabled={busy} onClose={()=>{setGuardrailsOpen(false);menu.trigger.current?.focus()}}/>}
    {skillsOpen&&<AgentSkillsEditor agent={agent} agents={everyone} departments={departments} language={language} disabled={busy} onClose={()=>{setSkillsOpen(false);menu.trigger.current?.focus()}}/>}
  </li>;
}

export function AgentsManager({ollamaEnabled,ollamaPlatform,language,t,busy,agents,departments,activeDepartmentId,onAddAgent,onMoveAgent,onDuplicateAgent,onRestoreAgent,onRenameAgent,onSaveInstructions,onCreateDepartment,onRenameDepartment,onDeleteDepartment,onActivateDepartment,flowOrder,onAgentDeleted,onAgentRestored,onChatRestored,chatTrashVersion}:AgentsManagerProps&{language:Language;t:UIStrings;busy:boolean}){
  const c=copy[language];
  const [pending,setPending]=useState(false);
  // Bumped after a deletion so the list of deleted agents reloads.
  const [trashVersion,setTrashVersion]=useState(0);
  const agentDeleted=onAgentDeleted?(id:string)=>{onAgentDeleted(id);setTrashVersion(v=>v+1)}:undefined;
  const disabled=busy||pending;
  async function run<T>(action:()=>Promise<T>){setPending(true);try{return await action()}finally{setPending(false)}}
  const [selected,setSelected]=useState<string>(activeDepartmentId);
  const space=selected===LOBBY||departments.some(department=>department.id===selected)?selected:activeDepartmentId;
  const department=departments.find(item=>item.id===space);
  const spaces=[{id:LOBBY,label:c.lobby},...departments.map(item=>({id:item.id,label:departmentDisplayName(item,language)}))];
  const inSpace=(id:string)=>agents.filter(agent=>(agent.departmentId??LOBBY)===id);
  const members=inSpace(space);
  const lobby=inSpace(LOBBY);
  const takenHere=(name:string)=>members.some(agent=>sameAgentName(agent.name,name));

  const [creatingDepartment,setCreatingDepartment]=useState(false);
  const [departmentName,setDepartmentName]=useState("");
  async function submitDepartment(e:React.FormEvent){e.preventDefault();const clean=departmentName.trim();if(!clean||clean.length>40)return;const created=await run(()=>onCreateDepartment(clean));if(created){setDepartmentName("");setCreatingDepartment(false);setSelected(created.id)}}

  const [deletingDepartment,setDeletingDepartment]=useState<string|null>(null);
  const [renaming,setRenaming]=useState(false);
  const [renameDraft,setRenameDraft]=useState("");
  useEffect(()=>setRenaming(false),[space]);
  async function submitRename(e:React.FormEvent){e.preventDefault();if(!department)return;const clean=renameDraft.trim();if(!clean||clean.length>40)return;if(clean===department.name||await run(()=>onRenameDepartment(department.id,clean)))setRenaming(false)}

  const [name,setName]=useState("");
  const [provider,setProvider]=useState<Provider>("codex");
  const [local,setLocal]=useState(false);
  const [platform,setPlatform]=useState<Provider>(ollamaPlatform??"claude");
  const [model,setModel]=useState("");
  const [invalid,setInvalid]=useState(false);
  async function submitAgent(e:React.FormEvent){
    e.preventDefault();
    if(!validAgentName(name)){setInvalid(true);return}
    const draft=newAgentDraft({local,ollamaEnabled,provider,platform,model});
    if(await run(()=>onAddAgent(name,draft.provider as Provider,space===LOBBY?null:space,draft.runtime,draft.model))){if(draft.model)rememberOllamaModel(draft.model);setName("");setInvalid(false)}
  }
  const title=space===LOBBY?c.lobbyFull:department?departmentDisplayName(department,language):"";
  return <div className="settings-section agents-manager-section">
    {deletingDepartment&&<DeleteDepartmentDialog id={deletingDepartment} language={language} onClose={()=>setDeletingDepartment(null)} onDelete={mode=>run(()=>onDeleteDepartment(deletingDepartment,mode))}/>}
    <div className="agents-manager">
      <nav className="spaces-list" aria-label={c.spaces}>
        <h2 id="spaces-heading">{c.spaces}</h2>
        <ul>{spaces.map(item=>{const count=inSpace(item.id).length;return <li key={item.id}><button type="button" className={"space-item"+(item.id===LOBBY?" is-lobby":"")} aria-current={item.id===space?"true":undefined} onClick={()=>setSelected(item.id)}>
          <span className="space-icon" aria-hidden="true">{item.id===LOBBY?"☕":"▦"}</span>
          <span className="space-name">{item.label}</span>
          {item.id===activeDepartmentId&&<span className="space-live" title={c.inScene}><span className="visually-hidden">{c.inScene}</span>●</span>}
          <span className="space-count" aria-label={c.agentCount(count)}>{count}</span>
        </button></li>})}</ul>
        {creatingDepartment?<form className="space-create" onSubmit={e=>void submitDepartment(e)} onKeyDown={e=>{if(e.key==="Escape"){e.preventDefault();e.stopPropagation();setCreatingDepartment(false)}}}>
          <label htmlFor="new-department-name">{c.departmentName}</label>
          <input id="new-department-name" autoFocus value={departmentName} maxLength={40} disabled={disabled} onChange={e=>setDepartmentName(e.target.value)} aria-describedby="new-department-hint"/>
          <small id="new-department-hint">{c.departmentNameHint}</small>
          <span className="inline-actions"><button type="submit" className="compact" disabled={disabled||!departmentName.trim()}>{c.create}</button><button type="button" className="alt compact" onClick={()=>setCreatingDepartment(false)}>{c.cancel}</button></span>
        </form>:<button type="button" className="alt compact space-add" disabled={disabled} onClick={()=>setCreatingDepartment(true)}>+ {c.newDepartment}</button>}
      </nav>
      <section className="space-detail" aria-labelledby="space-title">
        <header className="space-detail-header">
          {renaming&&department?<form className="space-rename" onSubmit={e=>void submitRename(e)} onKeyDown={e=>{if(e.key==="Escape"){e.preventDefault();e.stopPropagation();setRenaming(false)}}}>
            <label className="visually-hidden" htmlFor="rename-department">{c.renameDepartment}</label>
            <input id="rename-department" autoFocus value={renameDraft} maxLength={40} disabled={disabled} onChange={e=>setRenameDraft(e.target.value)} aria-describedby="rename-department-hint"/>
            <button type="submit" className="compact" disabled={disabled||!renameDraft.trim()}>{c.save}</button><button type="button" className="alt compact" onClick={()=>setRenaming(false)}>{c.cancel}</button>
            <small id="rename-department-hint">{c.departmentNameHint}</small>
          </form>:<div className="space-title-row">
            <h2 id="space-title">{title}</h2>
            {department&&<><button type="button" className={`compact ${styles.departmentAction}`} disabled={disabled} onClick={()=>{setRenameDraft(departmentDisplayName(department,language));setRenaming(true)}}>{c.rename}</button>
            <button type="button" className={`compact ${styles.departmentAction} ${styles.deleteAction}`} disabled={disabled} onClick={()=>setDeletingDepartment(department.id)}>{language==="es"?"Eliminar…":"Delete…"}</button></>}
          </div>}
          <div className="space-meta">
            <span>{c.agentCount(members.length)}</span>
            {department&&(department.id===activeDepartmentId?<span className="space-live-badge">● {c.inScene}</span>:<button type="button" className="compact" disabled={disabled} onClick={()=>void run(()=>onActivateDepartment(department.id))}>{c.openInScene}</button>)}
          </div>
          <p>{space===LOBBY?c.lobbyHint:c.departmentHint}</p>
          {members.some(agent=>!agent.enabled)&&<p className="space-hidden-note">{c.hiddenCount(members.filter(agent=>!agent.enabled).length)}</p>}
        </header>
        {department&&flowOrder&&<div className="settings-flow-order" key={`flow-${department.id}`}>{flowOrder(department.id)}</div>}
        {department&&<DepartmentFolders key={department.id} department={department} language={language} disabled={disabled}/>}
        {department&&<DepartmentSkillsEditor key={`skills-${department.id}`} department={department} agents={agents} departments={departments} language={language} disabled={disabled}/>}
        {department&&<GuardrailsEditor key={`guardrails-${department.id}`} owner={{kind:"department",id:department.id}} name={departmentDisplayName(department,language)} language={language} disabled={disabled}/>}
        <form className="agent-create" onSubmit={e=>void submitAgent(e)} aria-labelledby="agent-create-title">
          <strong id="agent-create-title">{c.addTitle}</strong>
          <label className="agent-create-name">{c.name}<input value={name} maxLength={24} disabled={disabled} placeholder="director visual" onChange={e=>{setName(e.target.value);setInvalid(false)}} aria-invalid={invalid||takenHere(name)} aria-describedby="new-agent-hint"/></label>
          <fieldset className="provider-choice"><legend>{c.provider}</legend>{PROVIDERS.map(id=><label key={id} className={`provider-pill provider-${id}`}><input type="radio" name="new-agent-provider" value={id} checked={!local&&provider===id} disabled={disabled} onChange={()=>{setLocal(false);setProvider(id)}}/><span>{providerNames[id]}</span></label>)}{ollamaEnabled&&<label className="provider-pill provider-ollama"><input type="radio" name="new-agent-provider" value="ollama" checked={local} disabled={disabled} onChange={()=>setLocal(true)}/><span>Ollama</span></label>}</fieldset>
          {local&&ollamaEnabled&&<OllamaChoice language={language} platform={platform} onPlatform={setPlatform} model={model} onModel={setModel} disabled={disabled}/>}
          <button type="submit" disabled={disabled||!name.trim()||takenHere(name)||!canCreateLocal({local,ollamaEnabled,model})}>{c.add}</button>
          <small id="new-agent-hint" className={invalid||takenHere(name)?"error":undefined}>{invalid||takenHere(name)?t.agentNameError:t.agentNameHint}</small>
        </form>
        {space!==LOBBY&&lobby.length>0&&<div className="lobby-shelf" role="group" aria-label={c.fromLobby}>
          <span>{c.fromLobby}</span>
          {lobby.map(agent=><button key={agent.id} type="button" className="alt compact" disabled={disabled||takenHere(agent.name)} onClick={()=>void run(()=>onMoveAgent(agent.id,space))} aria-label={`${c.bring} ${agent.name}`}>+ {agent.name}</button>)}
        </div>}
        {members.length?<ul className="agent-cards">{members.map(agent=><AgentCard key={agent.id} agent={agent} everyone={agents} departments={departments} destinations={spaces} c={c} t={t} language={language} busy={disabled} onSaveInstructions={onSaveInstructions}
          onMove={target=>void run(()=>onMoveAgent(agent.id,target))} onDuplicate={target=>void run(()=>onDuplicateAgent(agent.id,target))} onRestore={()=>void run(()=>onRestoreAgent(agent.id))} onRename={next=>run(()=>onRenameAgent(agent.id,next))} onDeleted={agentDeleted}/>)}</ul>
          :<div className="space-empty"><span aria-hidden="true">{space===LOBBY?"☕":"🪑"}</span><p>{space===LOBBY?c.lobbyEmpty:c.departmentEmpty}</p></div>}
      </section>
    </div>
    <SkillsBudgetSettings language={language} disabled={disabled}/>
    {onChatRestored&&<DeletedChatsPanel language={language} disabled={disabled} refreshKey={chatTrashVersion??0} onRestored={onChatRestored}/>}
    {onAgentRestored&&<DeletedAgentsPanel language={language} disabled={disabled} refreshKey={trashVersion} onRestored={onAgentRestored}/>}
  </div>;
}
