import React from "react";
import type {Language} from "../../../web/types";

const copy={
  es:{on:"MCP activo",label:(port:number)=>`MCP activo: otras herramientas pueden conectarse a este equipo por el puerto ${port}. Abrir los ajustes de MCP.`},
  en:{on:"MCP on",label:(port:number)=>`MCP on: other tools can connect to this computer on port ${port}. Open the MCP settings.`},
};
/** Shown only while the inbound server runs: a button under the other sidebar buttons that opens Settings > MCPs. Text and dot, never color alone. */
export function InboundIndicator({language,port,onClick}:{language:Language;port:number;onClick:()=>void}){
  const c=copy[language];
  return <button className="sidebar-toggle inbound-indicator" type="button" aria-label={c.label(port)} title={c.label(port)} onClick={onClick}>
    <span className="inbound-dot" aria-hidden="true"/><span>{c.on}</span>
  </button>;
}
