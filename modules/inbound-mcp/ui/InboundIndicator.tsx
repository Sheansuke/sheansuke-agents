import React from "react";
import type {Language} from "../../../web/types";

const copy={
  es:{on:"MCP",off:"MCP apagado. Abrir los ajustes de MCP.",unknown:"Estado del MCP no disponible. Abrir los ajustes de MCP.",label:(port:number)=>`MCP activo: otras herramientas pueden conectarse a este equipo por el puerto ${port}. Abrir los ajustes de MCP.`},
  en:{on:"MCP",off:"MCP off. Open the MCP settings.",unknown:"MCP status unavailable. Open the MCP settings.",label:(port:number)=>`MCP on: other tools can connect to this computer on port ${port}. Open the MCP settings.`},
};
/** Opens Settings > MCPs and communicates the inbound server status. */
export function InboundIndicator({language,port,status,onClick}:{language:Language;port:number;status:"on"|"off"|"unknown";onClick:()=>void}){
  const c=copy[language];
  const label=status==="on"?c.label(port):status==="off"?c.off:c.unknown;
  return <button className={"sidebar-toggle inbound-indicator is-"+status} type="button" aria-label={label} title={label} onClick={onClick}>
    <span className="inbound-dot" aria-hidden="true"/><span>{c.on}</span>
  </button>;
}
