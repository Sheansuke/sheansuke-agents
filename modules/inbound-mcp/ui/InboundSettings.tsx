import React,{useEffect,useRef,useState} from "react";
import type {DepartmentInfo,Language} from "../../../web/types";
import {departmentDisplayName} from "../../../web/i18n";
import {createInboundToken,inboundOverview,testInbound,revokeInboundToken,rotateInboundToken,setInboundEnabled,setInboundPort} from "./api";
import {inboundErrorText} from "./errors";
import {clientExamples,errorCode,parsePort,timeLabel} from "./logic";
import type {InboundOverview,InboundSecret,InboundToken} from "./types";
import {inboundChanged} from "./useInbound";

const copy={
  es:{
    title:"Dejar que otras herramientas se conecten",
    intro:"Un servidor MCP local para que Codex, Claude Code u otro programa de este equipo hable con el coordinador de UN departamento: puede leer el estado y el plan, y dejar peticiones en la bandeja de Tareas. Nada empieza hasta que tú aceptas la petición, y el plan del coordinador sigue necesitando tu aprobación.",
    switchLabel:"Permitir que otras herramientas se conecten",
    off:"Apagado. Nadie puede conectarse.",on:(url:string)=>`Encendido: escucha solo en este equipo, en ${url}`,
    starting:"Encendido, pero el servidor no está en marcha.",
    rules:["Solo este equipo (127.0.0.1): ninguna otra máquina ni página web puede llamar.","Cada llave pertenece a UN departamento y se puede revocar. Se muestra una sola vez; la app guarda solo su huella.","Solo se aceptan peticiones si el coordinador del departamento está encendido.","Los textos que llegan son de otra herramienta, no tuyos: los ves en la bandeja y decides."],
    port:"Puerto",portHint:"Fijo, para que las herramientas guarden la dirección. Si está ocupado, la app lo dice.",savePort:"Guardar puerto",
    tokens:"Llaves",noTokens:"Todavía no hay llaves.",revoked:"revocada",lastUsed:(t:string)=>t?`último uso ${t}`:"sin usar todavía",created:(t:string)=>`creada ${t}`,
    revoke:"Revocar",rotate:"Renovar",revokeQuestion:(n:string)=>`¿Revocar la llave «${n}»? Deja de funcionar al instante. Las peticiones que ya dejó siguen en la bandeja.`,
    rotateQuestion:(n:string)=>`¿Renovar la llave «${n}»? La actual deja de funcionar y se crea otra igual (mismo nombre y departamento).`,confirmRevoke:"Revocar",confirmRotate:"Renovar",cancel:"Cancelar",
    create:"Crear llave",name:"Nombre de la herramienta",nameHint:"Por ejemplo codex-portatil. Aparece en la bandeja y en el chat cuando aceptas.",department:"Departamento",createButton:"Crear llave",
    secretTitle:(n:string)=>`Llave «${n}» creada`,secretWarn:"Cópiala ahora: no se vuelve a mostrar. Si la pierdes, renuévala.",secretKeep:"Una llave es un secreto: quien la tenga puede dejar peticiones en la bandeja de ese departamento. No la pegues en chats ni la subas a repositorios. Puedes revocarla cuando quieras.",
    url:"Dirección",secret:"Llave",copy:"Copiar",copied:"Copiado",done:"Ya la copié",
    examples:"Ejemplos de conexión",examplesNote:"La sintaxis sale de la ayuda de «mcp add» de cada herramienta; no se probó de punta a punta con todas las versiones.",
    claude:"Claude Code",codexWindows:"Codex (Windows PowerShell)",codexUnix:"Codex (macOS / Linux)",json:"JSON genérico",testWindows:"Probar desde PowerShell",testUnix:"Probar desde macOS / Linux",
    needs:"Para que funcione: esta app debe estar abierta con el interruptor encendido. Codex lee la llave de una variable de entorno del proceso que lo lanza: guárdala (setx o tu perfil), abre una terminal nueva y reinicia Codex. Si Codex corre en un entorno aislado, puede que no llegue a 127.0.0.1.",
    test:"Probar la conexión",testing:"Probando…",testOk:(ms:number)=>`El puerto responde (${ms} ms).`,testDown:"Nadie escucha en ese puerto: enciende el interruptor y revisa el puerto.",
    tools:"Herramientas que ofrece: submit_task (deja una petición en la bandeja), list_tasks, get_task_status y get_plan (solo lectura). Ninguna aprueba, detiene ni edita nada.",
    activity:"Actividad reciente",noActivity:"Sin actividad todavía.",outcome:{ok:"hecho",refused:"rechazada"} as Record<string,string>,
    loading:"Cargando…",loadFailed:"No se pudo leer el estado.",retry:"Reintentar",
  },
  en:{
    title:"Let other tools connect",
    intro:"A local MCP server so Codex, Claude Code or another program on this computer can talk to ONE department's coordinator: it can read status and the plan, and leave requests in the Tasks Inbox. Nothing starts until you accept a request, and the coordinator's plan still needs your approval.",
    switchLabel:"Allow other tools to connect",
    off:"Off. Nobody can connect.",on:(url:string)=>`On: listening on this computer only, at ${url}`,
    starting:"On, but the server is not running.",
    rules:["This computer only (127.0.0.1): no other machine or web page can call it.","Each token belongs to ONE department and can be revoked. It is shown once; the app keeps only its fingerprint.","Requests are accepted only while the department's coordinator is on.","Text that arrives comes from another tool, not from you: you see it in the Inbox and decide."],
    port:"Port",portHint:"Fixed, so tools can keep the address. If it is busy, the app says so.",savePort:"Save port",
    tokens:"Tokens",noTokens:"No tokens yet.",revoked:"revoked",lastUsed:(t:string)=>t?`last used ${t}`:"not used yet",created:(t:string)=>`created ${t}`,
    revoke:"Revoke",rotate:"Rotate",revokeQuestion:(n:string)=>`Revoke the token “${n}”? It stops working at once. The requests it already left stay in the Inbox.`,
    rotateQuestion:(n:string)=>`Rotate the token “${n}”? The current one stops working and a new one is created (same name and department).`,confirmRevoke:"Revoke",confirmRotate:"Rotate",cancel:"Cancel",
    create:"Create a token",name:"Name of the tool",nameHint:"For example codex-laptop. It shows in the Inbox and in the chat when you accept.",department:"Department",createButton:"Create token",
    secretTitle:(n:string)=>`Token “${n}” created`,secretWarn:"Copy it now: it is not shown again. If you lose it, rotate it.",secretKeep:"A token is a secret: whoever holds it can leave requests in that department's Inbox. Do not paste it into chats or commit it to repositories. You can revoke it at any time.",
    url:"Address",secret:"Token",copy:"Copy",copied:"Copied",done:"I copied it",
    examples:"Connection examples",examplesNote:"The syntax comes from each tool's own “mcp add” help; it was not tested end to end with every version.",
    claude:"Claude Code",codexWindows:"Codex (Windows PowerShell)",codexUnix:"Codex (macOS / Linux)",json:"Generic JSON",testWindows:"Test from PowerShell",testUnix:"Test from macOS / Linux",
    needs:"For it to work: this app must be open with the switch on. Codex reads the token from an environment variable of the process that launches it: save it (setx or your profile), open a new terminal and restart Codex. If Codex runs in a sandbox, it may not reach 127.0.0.1.",
    test:"Test the connection",testing:"Testing…",testOk:(ms:number)=>`The port answers (${ms} ms).`,testDown:"Nothing is listening on that port: turn the switch on and check the port.",
    tools:"Tools it offers: submit_task (leaves a request in the Inbox), list_tasks, get_task_status and get_plan (read only). None of them approves, stops or edits anything.",
    activity:"Recent activity",noActivity:"No activity yet.",outcome:{ok:"done",refused:"refused"} as Record<string,string>,
    loading:"Loading…",loadFailed:"The state could not be read.",retry:"Retry",
  },
};

function CopyButton({text,c,label}:{text:string;c:typeof copy.es;label:string}){
  const [done,setDone]=useState(false);
  return <button type="button" className="alt compact" aria-label={`${c.copy}: ${label}`} onClick={()=>{void navigator.clipboard?.writeText(text).then(()=>{setDone(true);window.setTimeout(()=>setDone(false),1800)}).catch(()=>{})}}>{done?c.copied:c.copy}</button>;
}

/** The token text, once. It lives only in this component's state and leaves with it. */
function SecretCard({secret,c,onClose}:{secret:InboundSecret;c:typeof copy.es;onClose:()=>void}){
  const ex=clientExamples(secret.url,secret.secret);
  const heading=useRef<HTMLElement>(null);
  useEffect(()=>{heading.current?.focus()},[]);
  return <section className="ib-secret" aria-labelledby="ib-secret-title">
    <strong id="ib-secret-title" ref={heading} tabIndex={-1}>{c.secretTitle(secret.token.name)}</strong>
    <p className="mcp-warning" role="note">⚠ {c.secretWarn}</p>
    <small className="mcp-note">🔒 {c.secretKeep}</small>
    <div className="ib-field"><span>{c.url}</span><code>{secret.url}</code><CopyButton text={secret.url} c={c} label={c.url}/></div>
    <div className="ib-field"><span>{c.secret}</span><code className="ib-token">{secret.secret}</code><CopyButton text={secret.secret} c={c} label={c.secret}/></div>
    <details className="ib-examples"><summary>{c.examples}</summary>
      <small>{c.examplesNote}</small>
      <small>{c.needs}</small>
      {([["claude",ex.claude],["codexWindows",ex.codexWindows],["codexUnix",ex.codexUnix],["json",ex.json],["testWindows",ex.testWindows],["testUnix",ex.testUnix]] as const).map(([key,text])=><div key={key} className="ib-example"><span className="ib-example-head"><b>{c[key]}</b><CopyButton text={text} c={c} label={c[key]}/></span><pre>{text}</pre></div>)}
    </details>
    <span className="inline-actions"><button type="button" onClick={onClose}>{c.done}</button></span>
  </section>;
}

function TokenRow({token,c,language,busy,onRevoke,onRotate}:{token:InboundToken;c:typeof copy.es;language:Language;busy:boolean;onRevoke:()=>void;onRotate:()=>void}){
  const [asking,setAsking]=useState<""|"revoke"|"rotate">("");
  const cancel=useRef<HTMLButtonElement>(null);
  useEffect(()=>{if(asking)cancel.current?.focus()},[asking]);
  const revoked=token.revokedAt!==null;
  return <li className={"ib-token"+(revoked?" is-revoked":"")}>
    <div className="ib-token-head"><b>{token.name}</b><span className="mcp-badge">{token.departmentName}</span>{revoked&&<span className="mcp-badge is-off">{c.revoked}</span>}</div>
    <small>{revoked?c.created(timeLabel(token.createdAt,language)):`${c.created(timeLabel(token.createdAt,language))} · ${c.lastUsed(timeLabel(token.lastUsedAt,language))}`}</small>
    {!revoked&&(asking?<div className="folder-confirm" role="alertdialog" aria-labelledby={`ib-ask-${token.id}`}><p id={`ib-ask-${token.id}`}>{asking==="revoke"?c.revokeQuestion(token.name):c.rotateQuestion(token.name)}</p>
      <span className="inline-actions"><button type="button" className={asking==="revoke"?"danger compact":"compact"} disabled={busy} onClick={()=>{setAsking("");asking==="revoke"?onRevoke():onRotate()}}>{asking==="revoke"?c.confirmRevoke:c.confirmRotate}</button><button ref={cancel} type="button" className="alt compact" onClick={()=>setAsking("")}>{c.cancel}</button></span></div>
      :<span className="inline-actions"><button type="button" className="alt compact" disabled={busy} onClick={()=>setAsking("rotate")}>{c.rotate}</button><button type="button" className="alt compact" disabled={busy} onClick={()=>setAsking("revoke")}>{c.revoke}</button></span>)}
  </li>;
}

/** Settings > MCPs > "Let other tools connect": the switch, the port, the tokens and the recent activity of the inbound coordinator MCP. */
export function InboundSettings({language,departments}:{language:Language;departments:DepartmentInfo[]}){
  const c=copy[language];
  const [data,setData]=useState<InboundOverview|null>(null);
  const [loadFailed,setLoadFailed]=useState(false);
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState("");
  const [portText,setPortText]=useState("");
  const [name,setName]=useState("");
  const [department,setDepartment]=useState("");
  const [secret,setSecret]=useState<InboundSecret|null>(null);
  const [probe,setProbe]=useState("");
  const alive=useRef(true);
  useEffect(()=>{alive.current=true;return()=>{alive.current=false}},[]);
  const apply=(next:InboundOverview)=>{if(!alive.current)return;setData(next);setPortText(String(next.port));inboundChanged()};
  const load=async()=>{setLoadFailed(false);try{apply(await inboundOverview())}catch{if(alive.current)setLoadFailed(true)}};
  useEffect(()=>{void load()},[]);
  useEffect(()=>{if(!department&&departments.length)setDepartment(departments[0].id)},[departments,department]);
  async function run<T>(task:()=>Promise<T>,then:(r:T)=>void){setBusy(true);setError("");try{then(await task())}catch(e){if(alive.current){setError(inboundErrorText(e,language));if(errorCode(e)==="inbound.portBusy")void inboundOverview().then(apply).catch(()=>{})}}finally{if(alive.current)setBusy(false)}}
  const port=parsePort(portText);
  const keyed=(token:InboundToken)=><TokenRow key={token.id} token={token} c={c} language={language} busy={busy} onRevoke={()=>void run(()=>revokeInboundToken(token.id),apply)} onRotate={()=>void run(()=>rotateInboundToken(token.id),r=>{setSecret(r);void inboundOverview().then(apply).catch(()=>{})})}/>;
  return <section className="ib-settings" aria-labelledby="ib-title">
    <h3 id="ib-title">{c.title}</h3>
    <p className="mcp-intro">{c.intro}</p>
    {loadFailed?<p role="alert" className="error">{c.loadFailed} <button type="button" className="alt compact" onClick={()=>void load()}>{c.retry}</button></p>:!data?<p>{c.loading}</p>:<>
      <div className="settings-row"><label htmlFor="ib-switch">{c.switchLabel}<small className="mcp-row-hint" id="ib-status">{!data.enabled?c.off:data.running?c.on(data.url):c.starting}</small></label>
        <input id="ib-switch" type="checkbox" role="switch" checked={data.enabled} disabled={busy} aria-describedby="ib-status" onChange={e=>void run(()=>setInboundEnabled(e.target.checked),apply)}/></div>
      {data.error&&<p className="error" role="alert">{inboundErrorText(data.error,language)}</p>}
      <ul className="ib-rules">{c.rules.map(r=><li key={r}>{r}</li>)}</ul>
      <form className="ib-port" onSubmit={e=>{e.preventDefault();if(port)void run(()=>setInboundPort(port),apply)}}>
        <label htmlFor="ib-port">{c.port}</label>
        <input id="ib-port" inputMode="numeric" value={portText} maxLength={5} aria-describedby="ib-port-hint" onChange={e=>setPortText(e.target.value)}/>
        <button type="submit" className="alt compact" disabled={busy||!port||port===data.port}>{c.savePort}</button>
        <small id="ib-port-hint">{c.portHint}</small>
      </form>
      <small className="mcp-note">{c.tools}</small>
      <span className="inline-actions"><button type="button" className="alt compact" disabled={busy||!data.enabled} onClick={()=>void run(()=>testInbound(),r=>setProbe(r.listening?c.testOk(r.ms):c.testDown))}>{c.test}</button>{probe&&<small role="status">{probe}</small>}</span>
      {error&&<p className="error" role="alert">{error}</p>}
      {secret&&<SecretCard secret={secret} c={c} onClose={()=>setSecret(null)}/>}
      <h4>{c.tokens}</h4>
      {data.tokens.length===0?<p className="mcp-empty">{c.noTokens}</p>:<ul className="ib-tokens">{data.tokens.map(keyed)}</ul>}
      <form className="mcp-form ib-create" onSubmit={e=>{e.preventDefault();void run(()=>createInboundToken(department,name),r=>{setSecret(r);setName("");void inboundOverview().then(apply).catch(()=>{})})}}>
        <strong>{c.create}</strong>
        <label htmlFor="ib-name">{c.name}</label>
        <input id="ib-name" value={name} maxLength={40} spellCheck={false} autoComplete="off" aria-describedby="ib-name-hint" onChange={e=>setName(e.target.value)}/>
        <small id="ib-name-hint">{c.nameHint}</small>
        <label htmlFor="ib-department">{c.department}</label>
        <select id="ib-department" value={department} onChange={e=>setDepartment(e.target.value)}>{departments.map(d=><option key={d.id} value={d.id}>{departmentDisplayName(d,language)}</option>)}</select>
        <span className="inline-actions"><button type="submit" disabled={busy||!name.trim()||!department}>{c.createButton}</button></span>
      </form>
      <details className="ib-activity"><summary>{c.activity}</summary>
        {data.log.length===0?<p className="mcp-empty">{c.noActivity}</p>:<table><tbody>{data.log.map((r,i)=><tr key={i}><td>{timeLabel(r.at,language)}</td><td>{r.tokenName}</td><td><code>{r.tool}</code></td><td>{c.outcome[r.outcome]??r.outcome}{r.detail?` · ${r.detail}`:""}</td></tr>)}</tbody></table>}
      </details>
    </>}
  </section>;
}
