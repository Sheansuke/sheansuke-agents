import React,{useEffect,useRef,useState} from "react";
import {invoke,isTauri} from "@tauri-apps/api/core";
import type {Language} from "../../../web/types";

/** "Report a bug": prepares a diagnostics block (built by the engine: app version, system, agent program versions and the latest
 *  error entries; the engine tries to remove keys, tokens, e-mail addresses, the user name and folder paths, which is a best
 *  effort and not a promise) and SHOWS ALL OF IT. Nothing is copied, opened or sent by itself: the user reads the text, then
 *  presses "Copy" and "Open form" (the form is a Notion page in the system browser; it does not allow being shown inside
 *  another page, so it cannot be a modal). The address lives in the engine (`BUG_REPORT_URL`); the page only asks for it. */
type BugReport={url:string;text:string};
async function loadReport():Promise<BugReport>{
  if(isTauri())return invoke<BugReport>("bug_report");
  const r=await fetch("/api/bug-report");
  if(!r.ok)throw new Error(String(r.status));
  return r.json();
}
type State={kind:"idle"}|{kind:"busy"}|{kind:"done";report:BugReport;copied:boolean|null}|{kind:"failed"};

const TEXT={
  es:{button:"Informar de un error",busy:"Preparando…",review:"Esto es todo lo que se incluiría. Léelo antes de copiarlo: intentamos quitar claves y rutas, pero no lo garantizamos. Nada se envía solo; tú lo pegas en el formulario.",copy:"Copiar informe",copied:"Copiado. Pégalo en la Descripción del formulario.",notCopied:"No pude copiarlo solo. Selecciona el texto y cópialo a mano.",openForm:"Abrir formulario",close:"Cerrar",textLabel:"Texto completo del informe",link:"Dirección del formulario",failed:"No pude preparar el informe. Revisa la sección Ayuda de Ajustes.",hint:"Prepara un informe (versión, sistema, versiones de los programas de agentes y los últimos errores) y te lo muestra completo antes de copiarlo. Intentamos quitar claves y rutas; revísalo antes de enviarlo. Nada se envía solo.",title:"Ayuda"},
  en:{button:"Report a bug",busy:"Preparing…",review:"This is everything that would be included. Read it before you copy it: we try to remove keys and paths, but we cannot guarantee it. Nothing is sent automatically; you paste it into the form yourself.",copy:"Copy report",copied:"Copied. Paste it in the form's Description.",notCopied:"I could not copy it automatically. Select the text and copy it by hand.",openForm:"Open form",close:"Close",textLabel:"Full text of the report",link:"Form address",failed:"I could not prepare the report. See Help in Settings.",hint:"Prepares a report (version, system, agent program versions and the latest errors) and shows all of it before you copy anything. We try to remove keys and paths; review it before sending. Nothing is sent automatically.",title:"Help"},
};

/** The whole flow: prepare and show (`start`), then the user decides: `copy` and `openForm`. Call each from a click. */
export function useBugReport(){
  const [state,setState]=useState<State>({kind:"idle"});
  const alive=useRef(true);
  useEffect(()=>{alive.current=true;return()=>{alive.current=false}},[]);
  async function start(){
    setState({kind:"busy"});
    try{
      const report=await loadReport();
      if(alive.current)setState({kind:"done",report,copied:null});
    }catch{if(alive.current)setState({kind:"failed"})}
  }
  async function copy(){
    if(state.kind!=="done")return;
    const {report}=state;
    let copied=false;
    try{await navigator.clipboard.writeText(report.text);copied=true}catch{copied=false}
    if(alive.current)setState({kind:"done",report,copied});
  }
  async function openForm(){
    if(state.kind!=="done")return;
    try{if(isTauri())await invoke("open_bug_report");else window.open(state.report.url,"_blank","noopener,noreferrer")}catch{/* the address is shown under the text */}
  }
  return {state,start,copy,openForm,reset:()=>setState({kind:"idle"})};
}
type Flow=ReturnType<typeof useBugReport>;

/** What the user sees after pressing the button: the full report, and the buttons that copy it and open the form. */
export function BugReportNote({flow,language}:{flow:Flow;language:Language}){
  const t=TEXT[language];const {state}=flow;
  if(state.kind==="idle")return null;
  if(state.kind==="busy")return <p role="status" className="bug-note">{t.busy}</p>;
  if(state.kind==="failed")return <p role="alert" className="bug-note">{t.failed}</p>;
  const lines=state.report.text.split("\n").length;
  return <div role="group" aria-label={t.button} className="bug-note">
    <p>{t.review}</p>
    <textarea readOnly rows={Math.min(14,Math.max(7,lines+1))} value={state.report.text} onFocus={e=>e.currentTarget.select()} aria-label={t.textLabel}/>
    <p className="bug-actions">
      <button type="button" className="alt compact" onClick={()=>void flow.copy()}>{t.copy}</button>
      <button type="button" className="alt compact" onClick={()=>void flow.openForm()}>{t.openForm}</button>
      <button type="button" className="alt compact" onClick={flow.reset}>{t.close}</button>
    </p>
    {state.copied!==null&&<p role="status">{state.copied?t.copied:t.notCopied}</p>}
    <p>{t.link}: <a href={state.report.url} target="_blank" rel="noopener noreferrer" onClick={e=>{if(isTauri()){e.preventDefault();void invoke("open_bug_report")}}}>{state.report.url}</a></p>
  </div>;
}

/** A normal button (Settings): `compact` for the settings menu. */
export function ReportBugButton({language,compact}:{language:Language;compact?:boolean}){
  const t=TEXT[language];const flow=useBugReport();const {state,start}=flow;
  return <div className={"bug-report"+(compact?" is-compact":"")}>
    <button type="button" className={compact?"alt compact":"alt"} disabled={state.kind==="busy"} onClick={()=>void start()}>{t.button}</button>
    {!compact&&<p className="bug-hint">{t.hint}</p>}
    <BugReportNote flow={flow} language={language}/>
  </div>;
}
export const helpTitle=(language:Language)=>TEXT[language].title;

/** The round button under the explorer's, always on screen: the same flow, with its note in a small card beside it. The card stays
 *  until the user closes it, because they have to read the report first. */
export function ReportBugToggle({language}:{language:Language}){
  const t=TEXT[language];const flow=useBugReport();const {state,start,reset}=flow;
  return <>
    <button type="button" className="sidebar-toggle report-toggle" aria-label={t.button} title={t.button} disabled={state.kind==="busy"} onClick={()=>void start()}>
      <svg aria-hidden="true" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d="M9 7.5a3 3 0 0 1 6 0"/><rect x="7" y="7.5" width="10" height="11" rx="5"/><path d="M12 12v6.5M4 11l3 1.5M20 11l-3 1.5M4 18l3-1.5M20 18l-3-1.5M9 4.5 10.5 6M15 4.5 13.5 6"/></svg>
    </button>
    {state.kind!=="idle"&&state.kind!=="busy"&&<div className="report-toggle-note"><BugReportNote flow={flow} language={language}/>{state.kind==="failed"&&<button type="button" className="alt compact" aria-label={t.close} onClick={reset}>×</button>}</div>}
  </>;
}
