import styles from "./CodexPersonalConfig.module.css";
import React,{useCallback,useEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {agyLogin,providerUsage,type AgyLogin} from "../../../web/transport";

/** Antigravity account: checks the agy session (`agy usage` does not start a conversation) and, when there is none, signs in
 *  with the same paste-a-code flow as `agy acp --login`. The code only goes to agy; it is never stored or shown again. */
export function AntigravityAccount({language,onStatus}:{language:Language;onStatus?:(s:"checking"|"ok"|"none"|"running")=>void}){
  const es=language==="es";
  const [session,setSession]=useState<{kind:"checking"}|{kind:"ok";left:number|null}|{kind:"none"}>({kind:"checking"});
  const [login,setLogin]=useState<AgyLogin|null>(null);
  const [code,setCode]=useState("");
  const [problem,setProblem]=useState("");
  const [copied,setCopied]=useState(false);
  const latest=useRef(0);
  const check=useCallback(async()=>{
    const id=++latest.current;
    setSession({kind:"checking"});
    try{
      const windows=await providerUsage("antigravity");
      if(id!==latest.current)return;
      const used=windows[0]?.used_percent;
      setSession({kind:"ok",left:typeof used==="number"?Math.max(0,Math.round(100-used)):null});
    }catch{if(id===latest.current)setSession({kind:"none"})}
  },[]);
  useEffect(()=>{void check();return()=>{latest.current++}},[check]);
  const running=login?.running===true;
  useEffect(()=>{onStatus?.(running?"running":session.kind)},[running,session.kind,onStatus]);
  // While the sign-in runs, follow it every 1.5 s; when agy ends, check the session again.
  useEffect(()=>{
    if(!running)return;
    const id=window.setInterval(()=>{agyLogin("status").then(next=>{setLogin(next);if(!next.running){setCode("");void check()}}).catch(()=>{})},1500);
    return()=>window.clearInterval(id);
  },[running,check]);
  async function run(action:"start"|"code"|"cancel"){
    try{
      const next=await agyLogin(action,action==="code"?code:undefined);
      setLogin(next);setProblem("");
      if(action==="code")setCode("");
      if(action==="cancel"){setCode("");void check()}
    }catch(e){setProblem(String(e instanceof Error?e.message:e))}
  }
  async function copyLink(){try{await navigator.clipboard.writeText(login?.url??"");setCopied(true);window.setTimeout(()=>setCopied(false),2000)}catch{setCopied(false)}}
  const signedIn=session.kind==="ok";
  return <section className={styles.account}>
    <h3>{es?"Cuenta de Antigravity":"Antigravity account"}</h3>
    <p role="status" className={styles.status}>{session.kind==="checking"?(es?"Comprobando la sesión de agy…":"Checking the agy session…")
      :session.kind==="ok"?(es?"Sesión de agy detectada":"agy session detected")+(session.left===null?"":(es?` · te queda ${session.left}% del límite semanal`:` · ${session.left}% of the weekly limit left`))
      :(es?"No se detectó una sesión de agy.":"No agy session detected.")}</p>
    {!running&&<div className="provider-account-row">
      <button type="button" className={styles.secondary} disabled={session.kind==="checking"} onClick={()=>void check()}>{es?"Volver a comprobar":"Check again"}</button>
      {!signedIn&&session.kind!=="checking"&&<button type="button" className={styles.primary} onClick={()=>void run("start")}>{es?"Iniciar sesión":"Sign in"}</button>}
    </div>}
    {running&&<div className="provider-login">
      <div className="provider-account-row">
        {login?.url?<a className="button alt compact" href={login.url} target="_blank" rel="noreferrer">{es?"Abrir navegador":"Open browser"}</a>:<span>{es?"Esperando el enlace de agy…":"Waiting for the link from agy…"}</span>}
        {login?.url&&<button type="button" className="alt compact" aria-label={es?"Copiar enlace":"Copy link"} onClick={()=>void copyLink()}>{copied?(es?"Copiado":"Copied"):(es?"Copiar enlace":"Copy link")}</button>}
        <button type="button" className="alt compact" onClick={()=>void run("cancel")}>{es?"Cancelar":"Cancel"}</button>
      </div>
      <label htmlFor="agy-login-code">{es?"Código de la página de Antigravity":"Code from the Antigravity page"}</label>
      <div className="provider-account-row">
        <input id="agy-login-code" type="password" autoComplete="off" spellCheck={false} maxLength={2048} value={code} onChange={e=>setCode(e.target.value)} onKeyDown={e=>{if(e.key==="Enter"&&code.trim()){e.preventDefault();void run("code")}}}/>
        <button type="button" className="compact" disabled={!code.trim()} onClick={()=>void run("code")}>{es?"Conectar":"Connect"}</button>
      </div>
      <small>{es?"El código solo se envía a agy; la app no lo guarda.":"The code is only sent to agy; the app does not keep it."}</small>
    </div>}
    {login?.error&&<p role="alert" className="provider-error">{login.error}</p>}
    {problem&&<p role="alert" className="provider-error">{problem}</p>}
    {session.kind==="none"&&!running&&<p>{es?<>También puedes abrir una terminal, ejecutar <code>agy</code> e iniciar sesión allí. Si agy no está en el PATH, indica su ruta abajo.</>:<>You can also open a terminal, run <code>agy</code> and sign in there. If agy is not on the PATH, set its path below.</>}</p>}
    <details className={styles.permissions}><summary>{es?"Permisos de herramientas":"Tool permissions"}</summary><p className="provider-warning" role="note"><strong>{es?"Permisos: ":"Permissions: "}</strong>{es?"Antigravity trabaja sin preguntar dentro de la carpeta del departamento y las carpetas asignadas. Cualquier otra ruta u otro servidor MCP te pide aprobación en las tarjetas. La shell nativa de Antigravity está bloqueada; para pedir un comando debe usar run_command de la app, que presenta el comando y la carpeta para aprobación. Sus propias herramientas de archivos no pasan por la papelera ni el registro de actividad de la app (las herramientas «files» sí)."
      :"Antigravity works without asking inside the department folder and the assigned folders. Any other path or MCP server asks for your approval on the approval cards. Antigravity's native shell is blocked; to request a command it must use the app's run_command tool, which presents the command and folder for approval. Its own file tools do not go through the app's trash or activity log (the \"files\" tools do)."}</p></details>
  </section>;
}
