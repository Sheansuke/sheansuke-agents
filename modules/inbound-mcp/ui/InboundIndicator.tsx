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
  const label=auto?c.autoLabel:status==="on"?c.label(port):status==="off"?c.off:c.unknown;
  return <button className={"sidebar-toggle inbound-indicator is-"+status+(auto?" is-auto":"")} type="button" aria-label={label} title={label} onClick={onClick}>
    <span className="inbound-dot" aria-hidden="true"/><span>{auto?`${c.on} · ${c.auto}`:c.on}</span>
  </button>;
}
