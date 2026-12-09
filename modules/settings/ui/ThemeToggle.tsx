import React from "react";
import type {Language} from "../../../web/types";
import type {Theme} from "./theme";

const TEXT={en:{toDark:"Switch to dark mode",toLight:"Switch to light mode"},es:{toDark:"Cambiar a modo oscuro",toLight:"Cambiar a modo claro"}};

/** Quick light/dark switch (sets an explicit choice; "System" is picked in Settings). The icon shows the mode you will get. */
export function ThemeToggle({language,theme,onClick}:{language:Language;theme:Theme;onClick:()=>void}){
  const label=theme==="dark"?TEXT[language].toLight:TEXT[language].toDark;
  return <button type="button" className="sidebar-toggle theme-toggle" aria-label={label} title={label} onClick={onClick}>
    {theme==="dark"
      ?<svg aria-hidden="true" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/></svg>
      :<svg aria-hidden="true" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d="M21 12.8A8.5 8.5 0 1 1 11.2 3a6.5 6.5 0 0 0 9.8 9.8z"/></svg>}
  </button>;
}
