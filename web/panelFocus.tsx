import React,{useEffect,useState} from "react";
import type {Language} from "./types";

/** Which panel fills the window: both side by side ("split"), only the department scene, or only the chat. */
export type PanelFocus="split"|"department"|"chat";
const KEY="department-layout-focus";
function saved():PanelFocus{try{const v=localStorage.getItem(KEY);return v==="department"||v==="chat"?v:"split"}catch{return "split"}}

/** Keys: Alt+1 department, Alt+2 chat, Alt+0 both. Esc goes back to both when nothing else is open and the
 * focus is not in a text field (menus, popovers and dialogs keep Esc for themselves). */
export function usePanelFocus(busy:()=>boolean){
  const [focus,setFocus]=useState<PanelFocus>(saved);
  useEffect(()=>{try{if(focus==="split")localStorage.removeItem(KEY);else localStorage.setItem(KEY,focus)}catch{/* storage unavailable */}},[focus]);
  useEffect(()=>{
    function onKey(e:KeyboardEvent){
      if(e.defaultPrevented)return;
      if(e.altKey&&!e.ctrlKey&&!e.metaKey&&!e.shiftKey&&(e.code==="Digit0"||e.code==="Digit1"||e.code==="Digit2"||e.code==="Numpad0"||e.code==="Numpad1"||e.code==="Numpad2")){
        e.preventDefault();const n=e.code.slice(-1);setFocus(n==="1"?"department":n==="2"?"chat":"split");return;
      }
      if(e.key!=="Escape"||focus==="split")return;
      const target=e.target as HTMLElement|null;
      if(target&&(target.closest("input,textarea,select,[contenteditable=true],dialog,[role=dialog],[role=menu],.agent-menu,.usage-popover")))return;
      if(busy()||document.querySelector("dialog[open],.agent-menu,.usage-popover,[role=dialog],[role=menu]"))return;
      setFocus("split");
    }
    window.addEventListener("keydown",onKey);return()=>window.removeEventListener("keydown",onKey);
  },[focus,busy]);
  return {focus,setFocus};
}

const LABELS={
  en:{expandDepartment:"Expand department to the whole window",expandChat:"Expand chat to the whole window",restore:"Show department and chat",showChat:"Show chat",showDepartment:"Show department",newMessages:"new messages",keys:{department:"Alt+1",chat:"Alt+2",restore:"Esc · Alt+0"}},
  es:{expandDepartment:"Expandir departamento a toda la ventana",expandChat:"Expandir chat a toda la ventana",restore:"Mostrar departamento y chat",showChat:"Mostrar chat",showDepartment:"Mostrar departamento",newMessages:"mensajes nuevos",keys:{department:"Alt+1",chat:"Alt+2",restore:"Esc · Alt+0"}},
};

/** Expand / restore button for a panel's header. */
export function PanelFocusButton({panel,focus,setFocus,language}:{panel:"department"|"chat";focus:PanelFocus;setFocus:(f:PanelFocus)=>void;language:Language}){
  const l=LABELS[language];
  const expanded=focus===panel;
  const label=expanded?`${l.restore} (${l.keys.restore})`:`${panel==="chat"?l.expandChat:l.expandDepartment} (${l.keys[panel]})`;
  return <button type="button" className={"panel-focus-button"+(expanded?" is-expanded":"")} aria-pressed={expanded} title={label} aria-label={label} onClick={()=>setFocus(expanded?"split":panel)}>
    {expanded
      ?<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5"/></svg>
      :<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"/></svg>}
  </button>;
}

/** Tab at the window's edge to bring back the hidden panel; shows how many chat messages arrived while it was hidden. */
export function HiddenPanelTab({focus,setFocus,language,unseen}:{focus:PanelFocus;setFocus:(f:PanelFocus)=>void;language:Language;unseen:number}){
  if(focus==="split")return null;
  const l=LABELS[language];
  const hidden=focus==="department"?"chat":"department";
  const label=hidden==="chat"?l.showChat:l.showDepartment;
  return <button type="button" className={"hidden-panel-tab is-"+hidden} title={`${label} (Esc · Alt+0)`} onClick={()=>setFocus("split")}>
    <span>{label}</span>
    {hidden==="chat"&&unseen>0&&<><span className="hidden-panel-badge" aria-hidden="true">{unseen>99?"99+":unseen}</span><span className="visually-hidden">, {unseen} {l.newMessages}</span></>}
  </button>;
}
