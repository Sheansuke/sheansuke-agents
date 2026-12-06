import React from "react";
import antigravityIcon from "../../../web/assets/antigravity.png";
import cursorIcon from "../../../web/assets/cursor.png";
import grokIcon from "../../../web/assets/grok.png";
import type {Language} from "../../../web/types";

/** Providers that are not available yet: shown in Settings > Providers only, with no logic (no detection, no
 *  settings, not offered when creating agents). */
const COMING:{name:string;icon?:string;mark?:string}[]=[
  {name:"Cursor",icon:cursorIcon},
  {name:"Grok",icon:grokIcon},
  {name:"Antigravity",icon:antigravityIcon},
  {name:"OpenCode",mark:"OC"},
];
export function ComingSoonProviders({language}:{language:Language}){
  const label=language==="es"?"Próximamente":"Coming soon";
  return <ul className="provider-list provider-coming-list" aria-label={label}>{COMING.map(p=><li key={p.name} className="provider-card provider-coming" aria-disabled="true">
    <div className="provider-summary">
      <span className="provider-mark" aria-hidden="true">{p.icon?<img src={p.icon} alt=""/>:p.mark}</span>
      <span className="provider-identity"><strong>{p.name}</strong><small>{language==="es"?"Aún no disponible":"Not available yet"}</small></span>
    </div>
    <span className="provider-coming-badge">{label}</span>
  </li>)}</ul>;
}
