import policy from "./CommandScope.module.css";
import React,{useCallback,useEffect,useRef,useState} from "react";
import {createPortal} from "react-dom";
import type {Language} from "../../../web/types";
import type {FileActivityEntry,FileApproval,FileOp,FileReason} from "./types";
import {decideCommandApproval,decideFileApproval,fileActivity,fileApprovals,restoreFile} from "./api";
import {UndoButton} from "./UndoDialog";
import {backgroundPollAllowed} from "../../notifications/ui/notify";

const copy={
  es:{
    waiting:"Espero tu aprobación.",accept:"Aceptar",reject:"Rechazar",details:"Revisar y aprobar",close:"Cerrar",
    commandTitle:"quiere ejecutar un comando",runCommand:(agent:string,cmd:string)=>`${agent} quiere ejecutar un comando: ${cmd}`,review:"Revisar y aprobar",commandLabel:"Comando completo",commandFolder:"Carpeta",commandShell:"Shell y sistema",commandRisk:"Se ejecutará sin sandbox y con los permisos de tu usuario: puede leer o modificar otros archivos y usar la red. Los scripts del proyecto pueden ejecutar código arbitrario. El comando y su salida se guardan en la base de datos local; sus cambios no pasan por el control de archivos ni se pueden revertir con Undo.",commandSimulation:"Simulación: no se ejecutará ningún comando.",share:"Permitir en este departamento",scope:"Todos los agentes de futuras tareas podrán repetir este comando exacto en esta carpeta, incluso si cambian los scripts. Revócalo en la actividad de comandos.",commandOnce:"Aprobar una vez",commandRemember:"Aprobar este comando para esta tarea",
    wants:(agent:string,op:string)=>`${agent} quiere ${op}`,to:"a",reasonsTitle:"Por qué pide permiso",expires:(min:number)=>min<=1?"Se rechaza sola en menos de 1 min":`Se rechaza sola en ${min} min`,
    pendingTitle:(n:number)=>n===1?"1 operación espera tu aprobación":`${n} operaciones esperan tu aprobación`,
    content:"Contenido que escribiría",current:"Contenido actual",before:"Texto que reemplaza",after:"Texto nuevo",cut:"Vista previa recortada.",
    deleteNote:"Irá a la papelera de la app: podrás restaurarlo desde el registro de actividad.",readNote:"El agente leerá este archivo y su contenido le llegará en la conversación.",
    listNote:"El agente verá los nombres de esta carpeta.",folderNote:"Se creará esta carpeta.",moveNote:"Se moverá o renombrará; el destino no debe existir.",
    newFile:"Archivo nuevo.",toolDescription:"Descripción de la herramienta (la da el servidor)",toolArgs:"Argumentos que enviaría",requestDetails:"Detalles que da el agente",mcpNote:"Solo se envía si aceptas. El resultado llegará al agente como datos externos.",folder:"Carpeta",bytes:(n:number)=>`${n.toLocaleString("es")} bytes`,decideFailed:"No se pudo enviar la respuesta: la solicitud ya terminó.",
    ops:{list:"ver el contenido de",read:"leer",find:"buscar en",write:"escribir",edit:"editar",createFolder:"crear la carpeta",move:"mover",delete:"borrar (a la papelera)",restore:"restaurar",mcp:"usar la herramienta MCP",ask:"hacer esta acción",agentDelete:"eliminar el agente",agentRestore:"restaurar el agente",chatDelete:"eliminar el chat",chatRestore:"restaurar el chat"} satisfies Record<FileOp,string>,
    reasons:{agentRequest:"El agente pide tu visto bueno antes de una acción importante de su paso del flujo. Solo la hará si aceptas.",outside:"Está fuera de las carpetas del departamento.",link:"La ruta pasa por un enlace que sale de las carpetas del departamento.",sensitive:"Es un archivo sensible (claves, .env, credenciales).",gitData:"Son datos internos de Git (.git): su configuración y sus hooks hacen que Git ejecute programas.",protected:"Son datos internos de la app (base de datos, papelera, registros u otros departamentos).",readOnly:"Es una carpeta de solo lectura (las skills propias del agente).",mcpAsk:"Este servidor MCP está configurado para preguntar siempre.",mcpTrustRead:"Si aceptas, la llamada puede recordarse para esta sesión con los mismos argumentos y configuración, si se muestran completos.",mcpUnknown:"El servidor no declaró esta herramienta.",mcpDestructive:"El servidor marca esta herramienta como destructiva.",mcpNotReadOnly:"El servidor no marca esta herramienta como de solo lectura: puede cambiar datos."} satisfies Record<FileReason,string>,
    activity:"Actividad de archivos",activityHint:"Lo que los agentes escribieron, cambiaron, movieron o borraron, y las lecturas que necesitaron tu aprobación, además de las herramientas MCP que usaron («Usó MCP», servidor › herramienta). Lo borrado y las versiones anteriores quedan en la papelera de la app.",
    allAgents:"Todos los agentes",agentFilter:"Agente",refresh:"Actualizar",loading:"Cargando actividad…",empty:"Aún no hay actividad de archivos en este departamento.",loadFailed:"No se pudo cargar la actividad.",
    restore:"Restaurar",restored:"Restaurado.",restoreFailed:(code:string)=>code==="files.restoreTaken"?"No se restauró: ya existe algo en esa ruta.":"No se pudo restaurar.",
    user:"Tú",done:"Hecho",failed:"Falló",rejectedOutcome:"Rechazado",expiredOutcome:"Sin respuesta",approvedNote:"con tu aprobación",userNote:"desde la app",
    actOps:{list:"Listó",read:"Leyó",find:"Buscó",write:"Escribió",edit:"Editó",createFolder:"Creó carpeta",move:"Movió",delete:"Borró (papelera)",restore:"Restauró",mcp:"Usó MCP",ask:"Pidió aprobación",agentDelete:"Eliminó el agente",agentRestore:"Restauró el agente",chatDelete:"Eliminó el chat",chatRestore:"Restauró el chat"} satisfies Record<FileOp,string>,
    previous:"versión anterior en la papelera",inTrash:"en la papelera",
  },
  en:{
    waiting:"Waiting for your approval.",accept:"Accept",reject:"Reject",details:"Review and approve",close:"Close",
    commandTitle:"wants to run a command",runCommand:(agent:string,cmd:string)=>`${agent} wants to run a command: ${cmd}`,review:"Review and approve",commandLabel:"Full command",commandFolder:"Folder",commandShell:"Shell and system",commandRisk:"It runs without a sandbox and with your user permissions: it can read or modify other files and use the network. Project scripts can execute arbitrary code. The command and its output are stored in the local database; its changes bypass file controls and cannot be reverted with Undo.",commandSimulation:"Simulation: no command will run.",share:"Allow for this department",scope:"All agents in future tasks can repeat this exact command in this folder, even if scripts change. Revoke in command activity.",commandOnce:"Approve once",commandRemember:"Approve this command for this task",
    wants:(agent:string,op:string)=>`${agent} wants to ${op}`,to:"to",reasonsTitle:"Why it asks",expires:(min:number)=>min<=1?"Rejected automatically in under 1 min":`Rejected automatically in ${min} min`,
    pendingTitle:(n:number)=>n===1?"1 operation is waiting for your approval":`${n} operations are waiting for your approval`,
    content:"Content it would write",current:"Current content",before:"Text it replaces",after:"New text",cut:"Preview cut.",
    deleteNote:"It goes to the app's trash: you can restore it from the activity log.",readNote:"The agent will read this file and get its content in the conversation.",
    listNote:"The agent will see the names in this folder.",folderNote:"This folder will be created.",moveNote:"It will be moved or renamed; the destination must not exist.",
    newFile:"New file.",toolDescription:"Tool description (given by the server)",toolArgs:"Arguments it would send",requestDetails:"Details given by the agent",mcpNote:"It is only sent if you accept. The result reaches the agent as external data.",folder:"Folder",bytes:(n:number)=>`${n.toLocaleString("en")} bytes`,decideFailed:"The answer could not be sent: the request already ended.",
    ops:{list:"see the content of",read:"read",find:"search in",write:"write",edit:"edit",createFolder:"create the folder",move:"move",delete:"delete (to the trash)",restore:"restore",mcp:"use the MCP tool",ask:"do this",agentDelete:"delete the agent",agentRestore:"restore the agent",chatDelete:"delete the chat",chatRestore:"restore the chat"} satisfies Record<FileOp,string>,
    reasons:{agentRequest:"The agent asks for your go-ahead before an important action of its flow step. It only does it if you accept.",outside:"It is outside the department's folders.",link:"The path goes through a link that leads outside the department's folders.",sensitive:"It is a sensitive file (keys, .env, credentials).",gitData:"It is Git's own data (.git): its config and hooks make Git run programs.",protected:"It is the app's own data (database, trash, logs or other departments).",readOnly:"It is a read-only folder (the agent's own skills).",mcpAsk:"This MCP server is set to always ask.",mcpTrustRead:"If approved, this call may be remembered for this session with the same arguments and configuration when all arguments are visible.",mcpUnknown:"The server did not declare this tool.",mcpDestructive:"The server marks this tool as destructive.",mcpNotReadOnly:"The server does not mark this tool as read-only: it may change data."} satisfies Record<FileReason,string>,
    activity:"File activity",activityHint:"What agents wrote, changed, moved or deleted, and the reads that needed your approval, plus the MCP tools they used (“Used MCP”, server › tool). Deleted items and previous versions stay in the app's trash.",
    allAgents:"All agents",agentFilter:"Agent",refresh:"Refresh",loading:"Loading activity…",empty:"No file activity in this department yet.",loadFailed:"The activity could not be loaded.",
    restore:"Restore",restored:"Restored.",restoreFailed:(code:string)=>code==="files.restoreTaken"?"Not restored: something already exists at that path.":"It could not be restored.",
    user:"You",done:"Done",failed:"Failed",rejectedOutcome:"Rejected",expiredOutcome:"No answer",approvedNote:"with your approval",userNote:"from the app",
    actOps:{list:"Listed",read:"Read",find:"Searched",write:"Wrote",edit:"Edited",createFolder:"Created folder",move:"Moved",delete:"Deleted (trash)",restore:"Restored",mcp:"Used MCP",ask:"Asked for approval",agentDelete:"Deleted the agent",agentRestore:"Restored the agent",chatDelete:"Deleted the chat",chatRestore:"Restored the chat"} satisfies Record<FileOp,string>,
    previous:"previous version in the trash",inTrash:"in the trash",
  },
};

/** The approvals the active department's agents are waiting for, refreshed while the page is visible. The engine owns
 * them; this is a read-through copy, and a decision is followed by a refresh. */
export function useFileApprovals(departmentId:string|null){
  const [items,setItems]=useState<FileApproval[]>([]);
  const [error,setError]=useState("");
  const current=useRef(departmentId);
  current.current=departmentId;
  const refresh=useCallback(async()=>{
    const id=current.current;
    if(!id){setItems([]);return}
    try{const found=await fileApprovals(id);if(current.current===id){setItems(found);setError("")}}catch{/* engine restarting: keep what is shown */}
  },[]);
  useEffect(()=>{
    setItems([]);
    if(!departmentId)return;
    void refresh();
    const timer=setInterval(()=>{if(backgroundPollAllowed())void refresh()},1500);
    return()=>clearInterval(timer);
  },[departmentId,refresh]);
  const decide=useCallback(async(id:string,approve:boolean)=>{
    setItems(list=>list.filter(item=>item.id!==id));
    try{await decideFileApproval(id,approve);setError("")}catch{setError("decideFailed")}
    void refresh();
  },[refresh]);
  return {items,decide,error,forAgent:(agentId:string)=>items.filter(item=>item.agentId===agentId)};
}
export type FileApprovalsState=ReturnType<typeof useFileApprovals>;

/** Plain-words line for an approval: a command says so and shows its start; the rest keeps "wants to <op> <path>". */
export function approvalSentence(item:FileApproval,language:Language):string{
  const c=copy[language];
  if(item.command)return c.runCommand(item.agentName,shortCommand(item.command.command));
  return c.wants(item.agentName,c.ops[item.op]);
}
export function shortCommand(command:string,max=80):string{const one=command.replace(/\s+/g," ").trim();return one.length>max?one.slice(0,max-1)+"…":one}

/** Any "approval waiting" indicator (dock, board, notification) asks the one mounted ApprovalNotices to open the
 * approval modal, so every path ends in the same dialog. */
const OPEN_EVENT="sheansuke:open-approval";
export function requestOpenApproval(){window.dispatchEvent(new CustomEvent(OPEN_EVENT))}

function minutesLeft(item:FileApproval){return Math.max(0,Math.ceil((item.expiresAt-Date.now())/60000))}
function size(language:Language,n?:number){return n===undefined?"":copy[language].bytes(n)}

/** The full request: what, where, why, and a preview of the change. Used from the scene and from the chat. */
function ApprovalDetails({item,language,onDecide,onClose}:{item:FileApproval;language:Language;onDecide:(approve:boolean)=>void;onClose:()=>void}){
  const c=copy[language];
  const [commandError,setCommandError]=useState(false);
  const [commandPending,setCommandPending]=useState(false);
  const [grant,setGrant]=useState<"approve"|"remember"|"project"|"department">("approve");
  const es=language==="es";
  const commandDecide=async(decision:"approve"|"remember"|"project"|"department"|"reject")=>{setCommandPending(true);try{await decideCommandApproval(item.id,decision);onClose()}catch{setCommandError(true);setCommandPending(false)}};
  const first=useRef<HTMLButtonElement>(null);
  const back=useRef<Element|null>(null);
  useEffect(()=>{back.current=document.activeElement;first.current?.focus();return()=>{if(back.current instanceof HTMLElement)back.current.focus()}},[]);
  const p=item.preview;
  // Rendered on the body: the scene bubble is transformed, which would trap a fixed-position dialog inside it.
  return createPortal(<div className="file-approval-backdrop" onPointerDown={e=>{if(e.target===e.currentTarget)onClose()}}>
    <div className={"file-approval-dialog"+(item.command?" is-command-approval":"")} role="dialog" aria-modal="true" aria-labelledby={`file-approval-${item.id}`} onKeyDown={e=>{if(e.key==="Escape"){e.stopPropagation();onClose()}}}>
      <div className="file-approval-head panel-head"><strong id={`file-approval-${item.id}`}>{item.command?`${item.agentName} ${c.commandTitle}`:c.wants(item.agentName,c.ops[item.op])}</strong><button type="button" className="file-approval-close" aria-label={c.close} onClick={onClose}>×</button></div>
      {!item.command&&<><p className="file-approval-path"><code>{item.path}</code>{item.to&&<> {c.to} <code>{item.to}</code></>}</p><div className="file-approval-why"><small>{c.reasonsTitle}</small><ul>{item.reasons.map(r=><li key={r}>{c.reasons[r]}</li>)}</ul></div></>}
      <div className="file-approval-preview">
        {p.kind==="edit"&&<><small>{c.before}</small><pre className="is-before">{p.before}</pre><small>{c.after}</small><pre className="is-after">{p.after}</pre></>}
        {p.kind==="text"&&item.op==="write"&&<>{p.before!==undefined&&<><small>{c.current}</small><pre className="is-before">{p.before}</pre></>}<small>{c.content}{!p.exists&&<> · {c.newFile}</>}</small><pre className="is-after">{p.after}</pre></>}
        {p.kind==="text"&&item.op==="read"&&<p>{c.readNote} {size(language,p.size)}</p>}
        {p.kind==="delete"&&<p>{p.isDir?`${c.folder}. `:""}{size(language,p.size)} {c.deleteNote}</p>}
        {p.kind==="move"&&<p>{c.moveNote}</p>}
        {p.kind==="folder"&&<p>{c.folderNote}</p>}
        {p.kind==="list"&&<p>{c.listNote}</p>}
        {p.kind==="request"&&p.after&&<><small>{c.requestDetails}</small><pre>{p.after}</pre></>}
        {p.kind==="mcp"&&<>{p.before&&<><small>{c.toolDescription}</small><pre>{p.before}</pre></>}<small>{c.toolArgs}</small><pre className="is-after">{p.after}</pre><p>{c.mcpNote}</p></>}
        {item.command&&<>{item.command.os==="simulation"&&<p role="status">{c.commandSimulation}</p>}<small>{c.commandLabel}</small><pre>{item.command.command}</pre><small>{c.commandFolder}</small><pre>{item.command.cwd}</pre><small>{c.commandShell}</small><pre>{item.command.shell} · {item.command.os}</pre><p>{c.commandRisk}</p>{item.command.canRemember&&<div className={policy.scope}>
          <label>{es?"Alcance del permiso":"Permission scope"}
            <select value={grant} disabled={commandPending} onChange={e=>setGrant(e.target.value as typeof grant)}>
              <option value="approve">{c.commandOnce}</option>
              <option value="remember">{es?"Recordar para esta tarea":"Remember for this task"}</option>
              {item.command.project&&<option value="project">{es?"Permitir en este proyecto":"Allow for this project"}</option>}
              {item.command.canShare&&<option value="department">{c.share}</option>}
            </select>
          </label>
          {grant==="project"&&<code>{item.command.project}</code>}
          {grant==="department"&&<strong>{es?"Cualquier proyecto del departamento en esta carpeta":"Any department project in this folder"}</strong>}
          {(grant==="project"||grant==="department")&&<p>{c.scope}</p>}
          {grant==="remember"&&<p>{es?"Solo este agente y esta tarea, en la misma carpeta y shell.":"Only this agent and task, in the same folder and shell."}</p>}
        </div>}</>}
        {p.truncated&&<small>{c.cut}</small>}
      </div>
      <small className="file-approval-expiry">{c.expires(minutesLeft(item))}</small>
      {commandError&&<small role="alert" className="error">{c.decideFailed}</small>}
      {item.command?<div className="file-approval-actions"><button type="button" disabled={commandPending} onClick={()=>void commandDecide(grant)}>{grant==="approve"?c.commandOnce:grant==="department"?c.share:grant==="project"?(es?"Permitir en este proyecto":"Allow for this project"):c.commandRemember}</button><button ref={first} type="button" className="alt is-reject" disabled={commandPending} onClick={()=>void commandDecide("reject")}>{c.reject}</button></div>:<div className="file-approval-actions"><button ref={first} type="button" onClick={()=>onDecide(true)}>{c.accept}</button><button type="button" className="alt" onClick={()=>onDecide(false)}>{c.reject}</button></div>}
    </div>
  </div>,document.body);
}

function useDetails(){const [open,setOpen]=useState<string|null>(null);return {open,setOpen}}

/** Bubble over an agent's desk while it waits for the user (replaces its thought bubble). */
export function ApprovalBubble({items,language,onDecide}:{items:FileApproval[];language:Language;onDecide:(id:string,approve:boolean)=>void}){
  const c=copy[language];
  const details=useDetails();
  const item=items[0];
  if(!item)return null;
  const shown=details.open?items.find(i=>i.id===details.open):undefined;
  return <span className="thought file-approval-bubble" role="group" aria-label={`${c.waiting} ${approvalSentence(item,language)}`}>
    <span>{c.waiting}{items.length>1&&<b> ×{items.length}</b>}</span>
    <span className="file-approval-bubble-op" title={item.command?item.command.command:item.path}>{item.command?`${c.commandTitle}: ${shortCommand(item.command.command,40)}`:`${c.ops[item.op]}: ${item.op==="mcp"||item.op==="ask"?item.path:item.path.split(/[\\/]/).pop()}`}</span>
    <span className="file-approval-bubble-actions">{!item.command&&<><button type="button" onClick={()=>onDecide(item.id,true)}>{c.accept}</button><button type="button" className="alt" onClick={()=>onDecide(item.id,false)}>{c.reject}</button></>}<button type="button" className="alt" aria-haspopup="dialog" onClick={()=>details.setOpen(item.id)}>{c.details}</button></span>
    {shown&&<ApprovalDetails key={shown.id} item={shown} language={language} onClose={()=>details.setOpen(null)} onDecide={approve=>{details.setOpen(null);onDecide(shown.id,approve)}}/>}
  </span>;
}

/** Notice above the chat composer with every pending approval of the department. */
export function ApprovalNotices({state,language}:{state:FileApprovalsState;language:Language}){
  const c=copy[language];
  const details=useDetails();
  // A request to open the modal can arrive before the list has loaded (switching department): keep it a few seconds.
  const wanted=useRef(0);
  const {open:openId,setOpen}=details;
  const first=state.items[0]?.id;
  useEffect(()=>{
    const ask=()=>{if(first){wanted.current=0;setOpen(first)}else wanted.current=Date.now()+8000};
    window.addEventListener(OPEN_EVENT,ask);
    return()=>window.removeEventListener(OPEN_EVENT,ask);
  },[first,setOpen]);
  useEffect(()=>{if(first&&!openId&&wanted.current>Date.now()){wanted.current=0;setOpen(first)}},[first,openId,setOpen]);
  if(!state.items.length&&!state.error)return null;
  const shown=details.open?state.items.find(i=>i.id===details.open):undefined;
  return <div className="file-approval-notices" role="region" aria-label={c.pendingTitle(state.items.length)} aria-live="polite">
    {state.items.length>0&&<strong className="file-approval-notices-title">🔐 {c.pendingTitle(state.items.length)}</strong>}
    {state.items.map(item=><div key={item.id} className="file-approval-notice">
      <span className="file-approval-notice-text"><b>{approvalSentence(item,language)}</b>{!item.command&&<> <code title={item.path}>{item.path}</code></>}{item.to&&<> {c.to} <code title={item.to}>{item.to}</code></>}<small>{item.reasons.map(r=>c.reasons[r]).join(" ")}</small></span>
      <span className="file-approval-notice-actions">{!item.command&&<><button type="button" className="compact" onClick={()=>void state.decide(item.id,true)}>{c.accept}</button><button type="button" className="alt compact" onClick={()=>void state.decide(item.id,false)}>{c.reject}</button></>}<button type="button" className="alt compact" aria-haspopup="dialog" onClick={()=>details.setOpen(item.id)}>{c.details}</button></span>
    </div>)}
    {state.error&&<small role="alert" className="error">{c.decideFailed}</small>}
    {shown&&<ApprovalDetails key={shown.id} item={shown} language={language} onClose={()=>details.setOpen(null)} onDecide={approve=>{details.setOpen(null);void state.decide(shown.id,approve)}}/>}
  </div>;
}

/** The department's file activity log with a filter by agent and restore buttons. */
export function FileActivity({departmentId,agents,language}:{departmentId:string;agents:{id:string;name:string}[];language:Language}){
  const c=copy[language];
  const [agent,setAgent]=useState("");
  const [entries,setEntries]=useState<FileActivityEntry[]|null>(null);
  const [error,setError]=useState("");
  const [note,setNote]=useState("");
  const [busy,setBusy]=useState<string|null>(null);
  const load=useCallback(async()=>{
    try{setEntries(await fileActivity(departmentId,agent||undefined));setError("")}catch{setError(c.loadFailed)}
  },[departmentId,agent,c.loadFailed]);
  useEffect(()=>{setEntries(null);void load()},[load]);
  async function restore(entry:FileActivityEntry){
    setBusy(entry.id);setNote("");
    try{await restoreFile(departmentId,entry.id);setNote(c.restored)}catch(e){setNote(c.restoreFailed(String(e instanceof Error?e.message:e)))}
    setBusy(null);void load();
  }
  const outcome=(e:FileActivityEntry)=>({done:c.done,failed:c.failed,rejected:c.rejectedOutcome,expired:c.expiredOutcome})[e.outcome];
  const time=(ms:number)=>new Date(ms).toLocaleString(language,{dateStyle:"short",timeStyle:"medium"});
  return <section className="file-activity" aria-labelledby={`file-activity-${departmentId}`}>
    <div className="file-activity-head"><strong id={`file-activity-${departmentId}`}>{c.activity}</strong>
      <span className="inline-actions"><label className="visually-hidden" htmlFor={`file-activity-agent-${departmentId}`}>{c.agentFilter}</label><select id={`file-activity-agent-${departmentId}`} value={agent} onChange={e=>setAgent(e.target.value)}><option value="">{c.allAgents}</option>{agents.map(a=><option key={a.id} value={a.id}>{a.name}</option>)}</select><button type="button" className="alt compact" onClick={()=>void load()}>{c.refresh}</button></span></div>
    <small>{c.activityHint}</small>
    {note&&<small role="status">{note}</small>}
    {error?<p role="alert" className="error">{error}</p>:entries===null?<p>{c.loading}</p>:entries.length===0?<p>{c.empty}</p>:
      <ol className="file-activity-list">{entries.map((e,index)=><li key={e.id} className={`file-activity-item is-${e.outcome}`}>
        <span className="file-activity-line"><b>{e.agentId==="user"?c.user:e.agentName}</b> · {c.actOps[e.op]} <span className={`file-activity-badge is-${e.outcome}`}>{outcome(e)}</span>{e.approval==="approved"&&<small> · {c.approvedNote}</small>}{e.approval==="user"&&<small> · {c.userNote}</small>}</span>
        <code className="file-activity-path" title={e.path}>{e.path}</code>{e.to&&<code className="file-activity-path" title={e.to}>→ {e.to}</code>}
        <span className="file-activity-meta"><time dateTime={new Date(e.time).toISOString()}>{time(e.time)}</time>{e.bytes!==undefined&&<> · {size(language,e.bytes)}</>}{e.trashId&&<> · {e.op==="delete"?c.inTrash:c.previous}</>}{e.reasons.length>0&&<> · {e.reasons.map(r=>c.reasons[r as FileReason]).join(" ")}</>}</span>
        {e.error&&<small className="error">{e.error}</small>}
        {e.restorable&&<button type="button" className="alt compact" disabled={busy!==null} onClick={()=>void restore(e)}>{c.restore}</button>}
        {e.turnId&&entries.findIndex(x=>x.turnId===e.turnId)===index&&<UndoButton departmentId={departmentId} scope={{kind:"turn",turnId:e.turnId}} language={language}/>}
      </li>)}</ol>}
  </section>;
}
