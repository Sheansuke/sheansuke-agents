import React,{useEffect,useState} from "react";
import type {Language} from "../../../web/types";
import {codexLogin,type CodexLogin,type ProviderSettings} from "../../../web/transport";

/** Codex provider settings: whether app agents use the user's personal Codex config or the app's isolated Codex
 *  folder, and its own sign-in. */
export function CodexPersonalConfig({provider,language,onSave}:{provider:ProviderSettings;language:Language;onSave:(settings:ProviderSettings)=>void}){
  const es=language==="es";
  const on=provider.personalConfig===true;
  const [login,setLogin]=useState<CodexLogin|null>(null);
  const [problem,setProblem]=useState("");
  async function run(action:"status"|"login"){try{setLogin(await codexLogin(action));setProblem("")}catch(e){setProblem(String(e instanceof Error?e.message:e))}}
  useEffect(()=>{if(!on)void run("status")},[on]);
  // While the browser sign-in runs, check every 2 s until it ends.
  useEffect(()=>{if(!login?.loginRunning)return;const id=setInterval(()=>void run("status"),2000);return()=>clearInterval(id)},[login?.loginRunning]);
  return <div className="codex-personal-config">
    <label className="provider-model"><input type="checkbox" checked={on} onChange={e=>onSave({...provider,personalConfig:e.target.checked})}/><span><strong>{es?"Usar mi configuración personal de Codex":"Use my personal Codex config"}</strong></span></label>
    <ul>
      <li>{es?<><strong>Desactivado (recomendado):</strong> los agentes de la app no reciben tu AGENTS.md global ni tu catálogo de skills personales: cada agente solo tiene sus instrucciones y skills de la app. Ahorra unos 9.000 tokens de entrada por turno (según cuántas skills tengas). La app usa su propia carpeta de Codex (.sheansukeagents\codex-home), así sus sesiones tampoco se mezclan con tu historial de Codex.</>:<><strong>Off (recommended):</strong> app agents don't get your global AGENTS.md or your personal skills catalog: each agent only has its own app instructions and skills. Saves about 9,000 input tokens per turn (depending on how many skills you have). The app uses its own Codex folder (.sheansukeagents\codex-home), so its sessions don't mix with your Codex history either.</>}</li>
      <li>{es?<><strong>Activado:</strong> todos los agentes Codex reciben tu AGENTS.md y tu lista de skills personales en cada turno y usan tu carpeta de Codex. Conocen tus convenciones, pero tu rol personal se mezcla con el suyo y cada turno cuesta más.</>:<><strong>On:</strong> every Codex agent gets your AGENTS.md and your personal skills list on every turn and uses your Codex folder. They know your conventions, but your personal role mixes with theirs and every turn costs more.</>}</li>
      <li>{es?"Al cambiar este ajuste, los chats con agentes Codex empiezan una sesión nueva en su próximo mensaje.":"Changing this setting starts a new session in Codex agents' chats on their next message."}</li>
    </ul>
    {!on&&<fieldset className="codex-login">
      <legend>{es?"Inicio de sesión de Codex en la app":"Codex sign-in in the app"}</legend>
      <p>{es?"La app usa su propio inicio de sesión de Codex, separado del de tu terminal: nunca lee, copia ni modifica tu carpeta de Codex (~/.codex).":"The app uses its own Codex sign-in, separate from your terminal's: it never reads, copies or changes your Codex folder (~/.codex)."}</p>
      <p><strong>{es?"Estado: ":"Status: "}</strong>{login===null?"…":login.loggedIn?(es?"sesión iniciada":"signed in"):(es?"sin iniciar. Los agentes Codex no funcionarán hasta que inicies sesión.":"not signed in. Codex agents won't work until you sign in.")}</p>
      <button type="button" className="alt compact" disabled={login?.loginRunning} onClick={()=>void run("login")}>{login?.loginRunning?(es?"Esperando al navegador…":"Waiting for the browser…"):login?.loggedIn?(es?"Volver a iniciar sesión":"Sign in again"):(es?"Iniciar sesión":"Sign in")}</button>
      {login?.loginRunning&&login.loginUrl&&<p>{es?"Si el navegador no se abrió, abre este enlace: ":"If the browser didn't open, open this link: "}<a href={login.loginUrl} target="_blank" rel="noreferrer">{login.loginUrl}</a></p>}
      {login?.loginError&&<p role="alert" className="provider-error">{login.loginError}</p>}
      {problem&&<p role="alert" className="provider-error">{problem}</p>}
    </fieldset>}
  </div>;
}
