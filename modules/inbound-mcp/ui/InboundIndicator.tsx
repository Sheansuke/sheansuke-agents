import React from "react";
import type {Language} from "../../../web/types";

const copy={
  es:{auto:"Auto",autoLabel:"Modo automático activo: lo que acepta o ejecuta sin preguntar se muestra como «automático». Abrir los ajustes de MCP.",on:"MCP",off:"MCP apagado. Abrir los ajustes de MCP.",unknown:"Estado del MCP no disponible. Abrir los ajustes de MCP.",label:(port:number)=>`MCP activo: otras herramientas pueden conectarse a este equipo por el puerto ${port}. Abrir los ajustes de MCP.`},
  en:{auto:"Auto",autoLabel:"Automatic mode is on: what it accepts or runs without asking is marked \"automatic\". Open the MCP settings.",on:"MCP",off:"MCP off. Open the MCP settings.",unknown:"MCP status unavailable. Open the MCP settings.",label:(port:number)=>`MCP on: other tools can connect to this computer on port ${port}. Open the MCP settings.`},
};
/** Opens Settings > MCPs and communicates the inbound server status. */
export function InboundIndicator({language,port,status,auto,onClick}:{language:Language;port:number;status:"on"|"off"|"unknown";
  /** Some autonomous mode is on (a token that is accepted automatically, or this department's plans that run without approval). */
  auto?:boolean;onClick:()=>void}){
  const c=copy[language];
  const statusLabel=status==="on"?c.label(port):status==="off"?c.off:c.unknown;
  const label=auto?`${statusLabel} ${c.autoLabel}`:statusLabel;
  return <button className={"sidebar-toggle inbound-indicator is-"+status+(auto?" is-auto":"")} type="button" aria-label={label} title={label} onClick={onClick}>
    <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d="M12 12 6 6m6 6 6-6m-6 6v6"/><circle cx="12" cy="12" r="2.5"/><circle cx="6" cy="6" r="2.5"/><circle cx="18" cy="6" r="2.5"/><circle cx="12" cy="18" r="2.5"/></svg><span className="inbound-label" aria-hidden="true">MCP</span><span className="inbound-dot" aria-hidden="true"/>
  </button>;
}
