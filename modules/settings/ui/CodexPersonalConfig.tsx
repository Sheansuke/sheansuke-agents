import React,{useEffect,useState} from "react";
import type {Language} from "../../../web/types";
import {codexLogin,type CodexLogin,type ProviderSettings} from "../../../web/transport";

/** Codex provider settings: whether app agents use the user's personal Codex config or the app's isolated Codex
 *  folder, and how that folder signs in (sharing the user's sign-in, or its own). */
export function CodexPersonalConfig({provider,language,onSave}:{provider:ProviderSettings;language:Language;onSave:(settings:ProviderSettings)=>void}){
  const es=language==="es";
  const on=provider.personalConfig===true;
  const own=provider.ownLogin===true;
  const [login,setLogin]=useState<CodexLogin|null>(null);
  const [problem,setProblem]=useState("");
  async function run(action:"status"|"login"){try{setLogin(await codexLogin(action));setProblem("")}catch(e){setProblem(String(e instanceof Error?e.message:e))}}
  useEffect(()=>{if(!on)void run("status")},[on,own]);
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
      <legend>{es?"Inicio de sesión de la carpeta de la app":"Sign-in of the app's folder"}</legend>
      <label className="provider-model"><input type="radio" name="codex-login-mode" checked={!own} onChange={()=>onSave({...provider,ownLogin:false})}/><span><strong>{es?"Compartir mi sesión de Codex (recomendado)":"Share my Codex sign-in (recommended)"}</strong><br/>{es?"Antes de cada turno la app copia tu auth.json a su carpeta. Si Codex renueva la sesión allí, la app devuelve el auth.json renovado a tu carpeta de Codex para que tu Codex no se quede con un token ya usado. Solo lo hace si la copia de la app cambió y es válida, y si tu archivo sigue siendo el que copió (lo recuerda aunque cierres la app). Una copia renovada de la app nunca se reemplaza por un auth.json tuyo más antiguo o dañado. Lo escribe de forma atómica y guarda antes, una sola vez, una copia de tu archivo en .sheansukeagents\\codex-auth-backup.json. No toca nada más de tu carpeta de Codex.":"Before each turn the app copies your auth.json into its folder. If Codex renews the sign-in there, the app writes the renewed auth.json back to your Codex folder so your own Codex isn't left with a used token. It only does so when the app's copy changed and is valid, and your file is still the one it copied (remembered across app restarts). A renewed app copy is never replaced by an older or broken auth.json of yours. The write is atomic, and your previous file is backed up once to .sheansukeagents\\codex-auth-backup.json. Nothing else in your Codex folder is touched."}</span></label>
      <label className="provider-model"><input type="radio" name="codex-login-mode" checked={own} onChange={()=>onSave({...provider,ownLogin:true})}/><span><strong>{es?"Sesión propia de la app":"App's own sign-in"}</strong><br/>{es?"La carpeta de la app inicia sesión por separado y nunca toca tu carpeta de Codex.":"The app's folder signs in separately and never touches your Codex folder."}</span></label>
      {own&&<>
        <p><strong>{es?"Estado: ":"Status: "}</strong>{login===null?"…":login.loggedIn?(es?"sesión iniciada":"signed in"):(es?"sin iniciar. Los agentes Codex no funcionarán hasta que inicies sesión.":"not signed in. Codex agents won't work until you sign in.")}</p>
        <button type="button" className="alt compact" disabled={login?.loginRunning} onClick={()=>void run("login")}>{login?.loginRunning?(es?"Esperando al navegador…":"Waiting for the browser…"):login?.loggedIn?(es?"Volver a iniciar sesión":"Sign in again"):(es?"Iniciar sesión para la app":"Sign in for the app")}</button>
        {login?.loginRunning&&login.loginUrl&&<p>{es?"Si el navegador no se abrió, abre este enlace: ":"If the browser didn't open, open this link: "}<a href={login.loginUrl} target="_blank" rel="noreferrer">{login.loginUrl}</a></p>}
        {login?.loginError&&<p role="alert" className="provider-error">{login.loginError}</p>}
      </>}
      {!own&&login?.personalLoginKeyring&&<p role="alert" className="provider-error">{es?"Tu Codex guarda la sesión en el llavero del sistema (cli_auth_credentials_store en tu config.toml), no en auth.json, así que no se puede compartir. Elige «Sesión propia de la app» e inicia sesión.":"Your Codex keeps its sign-in in the OS keyring (cli_auth_credentials_store in your config.toml), not in auth.json, so it can't be shared. Choose \"App's own sign-in\" and sign in."}</p>}
      {!own&&login&&!login.personalLoginKeyring&&!login.personalLoginAvailable&&<p role="alert" className="provider-error">{es?"No encontré tu sesión de Codex (auth.json). Inicia sesión con `codex login` en una terminal o elige la sesión propia de la app.":"Your Codex sign-in (auth.json) wasn't found. Sign in with `codex login` in a terminal, or choose the app's own sign-in."}</p>}
      {problem&&<p role="alert" className="provider-error">{problem}</p>}
    </fieldset>}
  </div>;
}
