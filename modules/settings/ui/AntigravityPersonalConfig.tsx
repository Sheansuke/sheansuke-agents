import styles from "./CodexPersonalConfig.module.css";
import React from "react";
import type {Language} from "../../../web/types";
import type {ProviderSettings} from "../../../web/transport";

/** Antigravity provider setting: whether app agents see the user's personal ~/.gemini (skills, plugins, GEMINI.md,
 *  MCP servers) or only the app's own agy folder. Sign-in is unaffected: agy keeps it outside that folder. */
export function AntigravityPersonalConfig({provider,language,onSave}:{provider:ProviderSettings;language:Language;onSave:(settings:ProviderSettings)=>void}){
  const es=language==="es";
  const on=provider.personalConfig===true;
  return <section className={styles.section}>
    <h3>{es?"Configuración de agentes":"Agent configuration"}</h3>
    <label className="provider-model"><input type="checkbox" checked={on} onChange={e=>onSave({...provider,personalConfig:e.target.checked})}/><strong>{es?"Usar mi configuración personal de Antigravity":"Use my personal Antigravity config"}</strong></label>
    <p>{on?(es?"Los agentes reciben tus skills, plugins, GEMINI.md y servidores MCP personales. Cada chat nuevo puede consumir más tokens.":"Agents receive your personal skills, plugins, GEMINI.md and MCP servers. New chats can use more tokens."):(es?"Recomendado. Los agentes usan las instrucciones y herramientas de la app. Tu sesión de Antigravity sigue funcionando.":"Recommended. Agents use the app's instructions and tools. Your Antigravity sign-in stays available.")}</p>
    <p className={styles.note}>{es?"El cambio inicia una sesión nueva en el próximo mensaje de cada chat Antigravity.":"Changing this starts a new session on the next message in each Antigravity chat."}</p>
  </section>;
}
