import styles from "./CodexPersonalConfig.module.css";
import React,{useEffect,useState} from "react";
import type {Language} from "../../../web/types";
import {codexLogin,type CodexLogin,type ProviderSettings} from "../../../web/transport";

/** Codex provider settings: whether app agents use the user's personal Codex config or the app's isolated Codex
 *  folder, and its own sign-in. */
export function CodexPersonalConfig({provider,language,onSave,onLoginStatus}:{provider:ProviderSettings;language:Language;onSave:(settings:ProviderSettings)=>void;onLoginStatus:(status:CodexLogin|null)=>void}){
  const es=language==="es";
  const on=provider.personalConfig===true;
  const [login,setLogin]=useState<CodexLogin|null>(null);
  const [problem,setProblem]=useState("");
  async function run(action:"status"|"login"|"cleanup"){try{setLogin(await codexLogin(action));setProblem("")}catch(e){setProblem(String(e instanceof Error?e.message:e))}}
  useEffect(()=>{void run("status")},[on]);
  useEffect(()=>{onLoginStatus(login)},[login,onLoginStatus]);
  // While the browser sign-in runs, check every 2 s until it ends.
  useEffect(()=>{if(!login?.loginRunning)return;const id=setInterval(()=>void run("status"),2000);return()=>clearInterval(id)},[login?.loginRunning]);
  return <div className={styles.root}>
    {login?.legacyFiles&&login.legacyFiles.length>0&&<div className="codex-legacy-files" role="alert">
      <p>{es?<>Quedan archivos de un modo antiguo de inicio de sesión de Codex en la carpeta de la app: <code>{login.legacyFiles.join(", ")}</code>. Ya no se usan y pueden contener una copia de tus credenciales de Codex. ¿Eliminarlos? Solo se borran estos archivos de la carpeta de la app; tu inicio de sesión personal de Codex (~/.codex) no se toca.</>:<>Files from an old Codex sign-in mode remain in the app folder: <code>{login.legacyFiles.join(", ")}</code>. They are no longer used and may contain a copy of your Codex credentials. Delete them? Only these files in the app folder are deleted; your personal Codex sign-in (~/.codex) is not touched.</>}</p>
      <button type="button" className="alt compact" onClick={()=>void run("cleanup")}>{es?"Eliminar archivos antiguos":"Delete old files"}</button>
      {" "}<button type="button" className="alt compact" onClick={()=>setLogin(l=>l?{...l,legacyFiles:[]}:l)}>{es?"Ahora no":"Not now"}</button>
    </div>}
    {!on&&<section className={styles.account}>
      <h3>{es?"Cuenta de Codex":"Codex account"}</h3>
      <p className={styles.status}>{login===null?(es?"Comprobando sesión…":"Checking sign-in…"):login.loginRunning?(es?"Esperando autorización":"Waiting for authorization"):login.loggedIn?(es?"Sesión iniciada":"Signed in"):(es?"Requiere iniciar sesión":"Sign-in required")}</p>
      <p>{es?"Codex usa una sesión propia para la app, separada de la de tu terminal.":"Codex uses a separate sign-in for this app. Your terminal session stays untouched."}</p>
      <button type="button" className={login?.loggedIn?styles.secondary:styles.primary} disabled={login?.loginRunning} onClick={()=>void run("login")}>{login?.loginRunning?(es?"Esperando al navegador…":"Waiting for the browser…"):login?.loggedIn?(es?"Volver a iniciar sesión":"Sign in again"):(es?"Iniciar sesión":"Sign in")}</button>
      {login?.loginRunning&&login.loginUrl&&<a href={login.loginUrl} target="_blank" rel="noreferrer">{es?"Abrir autorización":"Open authorization"}</a>}
      {login?.loginError&&<p role="alert">{login.loginError}</p>}
      {problem&&<p role="alert">{problem}</p>}
    </section>}
    <section className={styles.section}>
      <h3>{es?"Configuración de agentes":"Agent configuration"}</h3>
      <label className="provider-model"><input type="checkbox" checked={on} onChange={e=>onSave({...provider,personalConfig:e.target.checked})}/><strong>{es?"Usar mi configuración personal de Codex":"Use my personal Codex config"}</strong></label>
      <p>{on?(es?"Los agentes reciben tu AGENTS.md y tus skills personales. Esto puede aumentar el consumo de tokens.":"Agents receive your AGENTS.md and personal skills. This can increase token usage."):(es?"Recomendado. Los agentes usan las instrucciones y skills de la app. El consumo depende del tamaño de tus skills.":"Recommended. Agents use the app's instructions and skills. Personal skills can add input tokens each turn.")}</p>
      <p className={styles.note}>{es?"El cambio inicia una sesión nueva en el próximo mensaje de cada chat Codex.":"Changing this starts a new session on the next message in each Codex chat."}</p>
    </section>

  </div>;
}
