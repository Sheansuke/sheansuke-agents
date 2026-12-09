import React from "react";
import type {Language} from "../../../web/types";
import type {ProviderSettings} from "../../../web/transport";

/** Antigravity provider setting: whether app agents see the user's personal ~/.gemini (skills, plugins, GEMINI.md,
 *  MCP servers) or only the app's own agy folder. Sign-in is unaffected: agy keeps it outside that folder. */
export function AntigravityPersonalConfig({provider,language,onSave}:{provider:ProviderSettings;language:Language;onSave:(settings:ProviderSettings)=>void}){
  const es=language==="es";
  const on=provider.personalConfig===true;
  return <div className="codex-personal-config">
    <label className="provider-model"><input type="checkbox" checked={on} onChange={e=>onSave({...provider,personalConfig:e.target.checked})}/><span><strong>{es?"Usar mi configuración personal de Antigravity":"Use my personal Antigravity config"}</strong></span></label>
    <ul>
      <li>{es?<><strong>Desactivado (recomendado):</strong> los agentes de la app no ven tus skills, plugins, GEMINI.md ni servidores MCP personales de Antigravity: solo tienen sus propias instrucciones y herramientas de la app. Ahorra unos 8.000 tokens de entrada por cada chat nuevo (según cuántas skills y plugins tengas). La app usa su propia carpeta (.sheansukeagents\agy-home); tu inicio de sesión de Antigravity sigue funcionando igual.</>:<><strong>Off (recommended):</strong> app agents don't see your personal Antigravity skills, plugins, GEMINI.md or MCP servers: they only have their own app instructions and tools. Saves about 8,000 input tokens for every new chat (depending on how many skills and plugins you have). The app uses its own folder (.sheansukeagents\agy-home); your Antigravity sign-in keeps working as before.</>}</li>
      <li>{es?<><strong>Activado:</strong> los agentes de Antigravity conservan tus skills, GEMINI.md y servidores MCP personales, pero cada chat nuevo cuesta esos tokens de más y tu configuración personal se mezcla con las instrucciones del agente.</>:<><strong>On:</strong> Antigravity agents keep your personal skills, GEMINI.md and MCP servers, but every new chat costs those extra tokens and your personal setup mixes with the agent's own instructions.</>}</li>
      <li>{es?"Al cambiar este ajuste, los chats con agentes de Antigravity empiezan una sesión nueva en su próximo mensaje.":"Changing this setting starts a new session in Antigravity agents' chats on their next message."}</li>
    </ul>
  </div>;
}
