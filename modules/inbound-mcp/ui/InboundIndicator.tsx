import React from "react";
import type {Language} from "../../../web/types";

const copy={
  es:{auto:"Auto",autoLabel:"Modo automático activo: lo que acepta o ejecuta sin preguntar se muestra como «automático». Abrir los ajustes de MCP.",on:"MCP",off:"MCP apagado. Abrir los ajustes de MCP.",unknown:"Estado del MCP no disponible. Abrir los ajustes de MCP.",label:(port:number)=>`MCP activo: otras herramientas pueden conectarse a este equipo por el puerto ${port}. Abrir los ajustes de MCP.`},
  en:{auto:"Auto",autoLabel:"Automatic mode is on: what it accepts or runs without asking is marked \"automatic\". Open the MCP settings.",on:"MCP",off:"MCP off. Open the MCP settings.",unknown:"MCP status unavailable. Open the MCP settings.",label:(port:number)=>`MCP on: other tools can connect to this computer on port ${port}. Open the MCP settings.`},
};

/** Shared mark for the app MCP server, used in the sidebar and Settings. */
export function McpIcon({className}:{className?:string}){
  return <svg className={className} aria-hidden="true" width="18" height="18" viewBox="0 0 180 180" fill="none" stroke="currentColor" strokeWidth="12" strokeLinecap="round" style={className?{strokeWidth:12}:undefined}>
    <path d="M18 84.8528L85.8822 16.9706C95.2548 7.59798 110.451 7.59798 119.823 16.9706C129.196 26.3431 129.196 41.5391 119.823 50.9117L68.5581 102.177"/>
    <path d="M69.2652 101.47L119.823 50.9117C129.196 41.5391 144.392 7.59798 153.765 50.9117L154.118 51.2652C163.491 60.6378 163.491 75.8338 154.118 85.2063L92.7248 146.6C89.6006 149.724 89.6006 154.789 92.7248 157.913L105.331 170.52"/>
    <path d="M102.853 33.9411L52.6482 84.1457C43.2756 93.5183 43.2756 108.714 52.6482 118.087C62.0207 129.196 77.2167 129.196 86.5893 118.087L136.794 67.8822"/>
  </svg>;
}

/** Opens Settings > MCPs and communicates the inbound server status. */
export function InboundIndicator({language,port,status,auto,onClick}:{language:Language;port:number;status:"on"|"off"|"unknown";
  /** Some autonomous mode is on (a token that is accepted automatically, or this department's plans that run without approval). */
  auto?:boolean;onClick:()=>void}){
  const c=copy[language];
  const statusLabel=status==="on"?c.label(port):status==="off"?c.off:c.unknown;
  const label=auto?`${statusLabel} ${c.autoLabel}`:statusLabel;
  return <button data-tour="mcp-indicator" className={"sidebar-toggle inbound-indicator is-"+status+(auto?" is-auto":"")} type="button" aria-label={label} title={label} onClick={onClick}>
    <McpIcon/><span className="inbound-label" aria-hidden="true">MCP</span><span className="inbound-dot" aria-hidden="true"/>
  </button>;
}
