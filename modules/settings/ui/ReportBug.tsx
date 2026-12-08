import React,{useEffect,useRef,useState} from "react";
import {invoke,isTauri} from "@tauri-apps/api/core";
import type {Language} from "../../../web/types";

/** "Report a bug": copies a diagnostics block (built by the engine: app version, system, agent program versions and the latest
 *  error entries, with no chat, tokens, user name or folders) and opens the public form in the system browser. The form is a
 *  Notion page that does not allow being shown inside another page (it sends X-Frame-Options: SAMEORIGIN), so it cannot be a
 *  modal. The address lives in the engine (`BUG_REPORT_URL`); the page only asks for it. */
type BugReport={url:string;text:string};
async function loadReport():Promise<BugReport>{
  if(isTauri())return invoke<BugReport>("bug_report");
  const r=await fetch("/api/bug-report");
  if(!r.ok)throw new Error(String(r.status));
  return r.json();
}
type State={kind:"idle"}|{kind:"busy"}|{kind:"done";report:BugReport;copied:boolean}|{kind:"failed"};

const TEXT={
  es:{button:"Informar de un error",busy:"Preparando…",copied:"Diagnóstico copiado: pégalo en la Descripción del formulario.",notCopied:"No pude copiar el diagnóstico solo. Selecciona y copia este texto, y pégalo en la Descripción del formulario:",link:"Si el formulario no se abrió, usa este enlace",failed:"No pude preparar el informe. Abre el formulario directamente:",hint:"Abre el formulario público de errores en tu navegador y copia antes un diagnóstico (versión, sistema, versiones de los programas de agentes y los últimos errores; sin chats, claves ni tu nombre o carpetas).",title:"Ayuda"},
  en:{button:"Report a bug",busy:"Preparing…",copied:"Diagnostics copied: paste them in the form's Description.",notCopied:"I could not copy the diagnostics by myself. Select and copy this text, and paste it in the form's Description:",link:"If the form did not open, use this link",failed:"I could not prepare the report. Open the form directly:",hint:"Opens the public bug form in your browser and first copies diagnostics (version, system, agent program versions and the latest errors; no chats, keys or your name or folders).",title:"Help"},
};

/** The whole flow: prepare, copy, open. Call `start` from a click. */
export function useBugReport(){
  const [state,setState]=useState<State>({kind:"idle"});
  const alive=useRef(true);
  useEffect(()=>{alive.current=true;return()=>{alive.current=false}},[]);
  async function start(){
    setState({kind:"busy"});
    try{
      const report=await loadReport();
      let copied=false;
      try{await navigator.clipboard.writeText(report.text);copied=true}catch{copied=false}
      if(isTauri())await invoke("open_bug_report");
      else window.open(report.url,"_blank","noopener,noreferrer");
      if(alive.current)setState({kind:"done",report,copied});
    }catch{if(alive.current)setState({kind:"failed"})}
  }
  return {state,start,reset:()=>setState({kind:"idle"})};
}

/** What happened, under or next to a button: the note, the link as a fallback, and the text to copy by hand if the clipboard refused. */
export function BugReportNote({state,language}:{state:State;language:Language}){
  const t=TEXT[language];
  if(state.kind==="idle")return null;
  if(state.kind==="busy")return <p role="status" className="bug-note">{t.busy}</p>;
  if(state.kind==="failed")return <p role="alert" className="bug-note">{t.failed} <FormLink language={language}/></p>;
  return <div role="status" className="bug-note">
    <p>{state.copied?t.copied:t.notCopied}</p>
    {!state.copied&&<textarea readOnly rows={7} value={state.report.text} onFocus={e=>e.currentTarget.select()} aria-label={t.notCopied}/>}
    <p>{t.link}: <a href={state.report.url} target="_blank" rel="noopener noreferrer" onClick={e=>{if(isTauri()){e.preventDefault();void invoke("open_bug_report")}}}>{state.report.url}</a></p>
  </div>;
}
/** Only used when the engine could not answer, so it has no address of its own to show: points to the guide instead. */
function FormLink({language}:{language:Language}){return <span>{language==="es"?"revisa la sección Ayuda de Ajustes.":"see Help in Settings."}</span>}

/** A normal button (Settings): `compact` for the settings menu. */
export function ReportBugButton({language,compact}:{language:Language;compact?:boolean}){
  const t=TEXT[language];const {state,start}=useBugReport();
  return <div className={"bug-report"+(compact?" is-compact":"")}>
    <button type="button" className={compact?"alt compact":"alt"} disabled={state.kind==="busy"} onClick={()=>void start()}>{t.button}</button>
    {!compact&&<p className="bug-hint">{t.hint}</p>}
    <BugReportNote state={state} language={language}/>
  </div>;
}
export const helpTitle=(language:Language)=>TEXT[language].title;

/** The round button under the explorer's, always on screen: the same flow, with its note in a small card beside it. */
export function ReportBugToggle({language}:{language:Language}){
  const t=TEXT[language];const {state,start,reset}=useBugReport();
  // The note goes away by itself after a while (the text stays on the clipboard).
  useEffect(()=>{if(state.kind!=="done"||!state.copied)return;const id=window.setTimeout(reset,9000);return()=>window.clearTimeout(id)},[state]);
  return <>
    <button type="button" className="sidebar-toggle report-toggle" aria-label={t.button} title={t.button} disabled={state.kind==="busy"} onClick={()=>void start()}>
      <svg aria-hidden="true" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d="M9 7.5a3 3 0 0 1 6 0"/><rect x="7" y="7.5" width="10" height="11" rx="5"/><path d="M12 12v6.5M4 11l3 1.5M20 11l-3 1.5M4 18l3-1.5M20 18l-3-1.5M9 4.5 10.5 6M15 4.5 13.5 6"/></svg>
    </button>
    {state.kind!=="idle"&&state.kind!=="busy"&&<div className="report-toggle-note"><BugReportNote state={state} language={language}/><button type="button" className="alt compact" onClick={reset}>×</button></div>}
  </>;
}
