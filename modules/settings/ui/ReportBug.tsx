import styles from "./ReportBug.module.css";
import React,{useEffect,useRef,useState} from "react";
import {invoke,isTauri} from "@tauri-apps/api/core";
import {z} from "zod";
import type {Language} from "../../../web/types";

/** The diagnostics are generated locally and shown in full. Submission only follows an explicit user action. */
type BugReport={url:string;text:string};
const AREA_VALUES=["Other","Chat","Flow","Coordinator","Files","Settings","Notifications","Provider: Claude","Provider: Codex","Provider: Antigravity"] as const;
const SEVERITY_VALUES=["Low","Medium","High","Blocker"] as const;
const reportSchema=z.object({title:z.string().trim().min(1).max(160),description:z.string().trim().min(1).max(5000),kind:z.enum(["Bug","Suggestion"]),area:z.enum(AREA_VALUES),severity:z.enum(SEVERITY_VALUES),optionalInfo:z.string().max(5000),reviewed:z.boolean().refine(value=>value)});
type ReportValues=z.infer<typeof reportSchema>;
type Draft={title:string;description:string;kind:"Bug"|"Suggestion";area:ReportValues["area"];severity:ReportValues["severity"];optionalInfo:string;reviewed:boolean;sending:boolean;sent:boolean;error:boolean};
type State={kind:"idle"}|{kind:"busy"}|{kind:"done";report:BugReport;copied:boolean|null;draft:Draft}|{kind:"failed"};
const REPORTS_API="https://reports.sheansukeagents.app";
async function loadReport():Promise<BugReport>{
  if(isTauri())return invoke<BugReport>("bug_report");
  const r=await fetch("/api/bug-report");
  if(!r.ok)throw new Error(String(r.status));
  return r.json();
}
const TEXT={
  es:{button:"Informar de un error",busy:"Preparando…",review:"Revisa el reporte antes de enviarlo. El bloque técnico se prepara localmente e intenta quitar claves y rutas, pero no podemos garantizarlo. Al confirmar, el contenido se envía a Cloudflare y se guarda en la base privada de Notion.",copy:"Copiar bloque técnico",copied:"Copiado.",notCopied:"No pude copiarlo; puedes seleccionarlo y copiarlo a mano.",openForm:"Abrir formulario web",send:"Enviar reporte",sending:"Enviando…",sent:"Reporte enviado. Gracias por ayudar a mejorar la beta.",sendError:"No se pudo enviar. Inténtalo más tarde.",close:"Cerrar",textLabel:"Bloque técnico revisable",link:"Formulario web",failed:"No pude preparar el reporte. Revisa la sección Ayuda de Ajustes.",hint:"Prepara un reporte local con versión, sistema, versiones de los programas de agentes y los últimos errores. Revisa y decide si enviarlo; nada se envía automáticamente.",title:"Ayuda",summary:"Resumen",description:"Qué pasó y qué esperabas",kind:"Tipo",bug:"Error",suggestion:"Sugerencia",area:"Área",severity:"Severidad",reviewed:"He revisado el contenido y confirmo que no incluye secretos ni información privada.",required:"Completa este campo.",tooLong:"El texto supera el límite permitido.",invalid:"Revisa el valor seleccionado.",reviewRequired:"Confirma que revisaste el reporte.",areas:["Otra","Chat","Flujo","Coordinador","Archivos","Ajustes","Notificaciones","Proveedor: Claude","Proveedor: Codex","Proveedor: Antigravity"],severityOptions:["Baja","Media","Alta","Bloqueante"]},
  en:{button:"Report a bug",busy:"Preparing…",review:"Review the report before sending it. The technical block is prepared locally and tries to remove keys and paths, but we cannot guarantee it. It will be sent to the project team only when you confirm.",copy:"Copy technical block",copied:"Copied.",notCopied:"I could not copy it; you can select and copy it manually.",openForm:"Open web form",send:"Send report",sending:"Sending…",sent:"Report sent. Thanks for helping improve the beta.",sendError:"Could not send the report. Please try again later.",close:"Close",textLabel:"Reviewable technical block",link:"Web form",failed:"I could not prepare the report. See Help in Settings.",hint:"Prepares a local report with the app version, system, agent program versions and recent errors. Review it and decide whether to send; nothing is sent automatically.",title:"Help",summary:"Summary",description:"What happened and what did you expect?",kind:"Type",bug:"Bug",suggestion:"Suggestion",area:"Area",severity:"Severity",reviewed:"I reviewed the content and confirm it contains no secrets or private information.",required:"Complete this field.",tooLong:"The text exceeds the allowed length.",invalid:"Choose a valid option.",reviewRequired:"Confirm that you reviewed the report.",areas:["Other","Chat","Flow","Coordinator","Files","Settings","Notifications","Provider: Claude","Provider: Codex","Provider: Antigravity"],severityOptions:["Low","Medium","High","Blocker"]},
};

export function useBugReport(){
  const [state,setState]=useState<State>({kind:"idle"});
  const [visible,setVisible]=useState(false);
  const alive=useRef(true);
  const sendingLock=useRef(false);
  useEffect(()=>{alive.current=true;return()=>{alive.current=false}},[]);
  function toggle(){
    setVisible(!visible);
    if(!visible && (state.kind==="idle" || state.kind==="failed" || (state.kind==="done" && state.draft.sent)))void start();
  }
  async function start(){
    setState({kind:"busy"});
    try{
      const report=await loadReport();
      if(alive.current)setState({kind:"done",report,copied:null,draft:{title:"Sheansuke Agents beta report",description:"",kind:"Bug",area:"Other",severity:"Medium",optionalInfo:report.text,reviewed:false,sending:false,sent:false,error:false}});
    }catch{if(alive.current)setState({kind:"failed"})}
  }
  function update(patch:Partial<Draft>){if(state.kind==="done")setState({...state,draft:{...state.draft,...patch}})}
  async function copy(){
    if(state.kind!=="done")return;
    let copied=false;
    try{await navigator.clipboard.writeText(state.draft.optionalInfo);copied=true}catch{copied=false}
    if(alive.current)setState(current=>current.kind==="done"&&current.report===state.report?{...current,copied}:current);
  }
  async function send(values:ReportValues){
    if(state.kind!=="done"||sendingLock.current||state.draft.sending||state.draft.sent)return;
    sendingLock.current=true;
    const {report,draft}=state;
    setState({...state,draft:{...draft,sending:true,error:false}});
    const appVersion=report.text.match(/^Sheansuke Agents ([^\s(]+)/m)?.[1]||"";
    const providerVersions=report.text.split("\n").filter(line=>/^(Claude Code|Codex|Antigravity \(agy\)):/i.test(line)).join("\n");
    const osLine=report.text.match(/^OS: ([^\n]+)/m)?.[1]?.toLowerCase()||"";
    const os=osLine.includes("windows")?"windows":osLine.includes("mac")?"mac":osLine.includes("linux")?"linux":"";
    try{
      const response=await fetch(REPORTS_API,{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify({...values,appVersion,providerVersions,os,website:""})});
      if(!response.ok)throw new Error("send failed");
      if(alive.current)setState({...state,draft:{...draft,...values,sending:false,sent:true,error:false}});
    }catch{if(alive.current)setState({...state,draft:{...draft,sending:false,error:true}})}
    finally{sendingLock.current=false}
  }
  async function openForm(){
    if(state.kind!=="done")return;
    try{if(isTauri())await invoke("open_bug_report");else window.open(state.report.url,"_blank","noopener,noreferrer")}catch{/* The address is also visible below. */}
  }
  return {state,visible,toggle,copy,send,update,openForm,reset:()=>{setVisible(false);setState({kind:"idle"})}};
}
type Flow=ReturnType<typeof useBugReport>;

export function BugReportNote({flow,language}:{flow:Flow;language:Language}){
  const t=TEXT[language];const {state}=flow;
  const [errors,setErrors]=useState<Partial<Record<keyof ReportValues,string>>>({});
  if(state.kind==="idle")return null;
  if(state.kind==="busy")return <p role="status" className="bug-note">{t.busy}</p>;
  if(state.kind==="failed")return <p role="alert" className="bug-note">{t.failed}</p>;
  const {draft}=state;
  function submit(event:React.FormEvent<HTMLFormElement>){
    event.preventDefault();
    const parsed=reportSchema.safeParse({...draft});
    if(!parsed.success){
      const next:Partial<Record<keyof ReportValues,string>>={};
      for(const issue of parsed.error.issues){
        const field=issue.path[0] as keyof ReportValues;
        if(!next[field])next[field]=field==="reviewed"?t.reviewRequired:issue.code==="too_big"?t.tooLong:field==="area"||field==="severity"||field==="kind"?t.invalid:t.required;
      }
      setErrors(next);
      return;
    }
    setErrors({});
    void flow.send(parsed.data);
  }
  const updateField=<K extends keyof ReportValues>(field:K,value:ReportValues[K])=>{
    setErrors(current=>{const next={...current};delete next[field];return next});
    flow.update({[field]:value} as Partial<Draft>);
  };
  return <div role="group" aria-label={t.button} className="bug-note">
    <p>{t.review}</p>
    <form onSubmit={submit} noValidate>
      <label className="bug-field">{t.summary}<input maxLength={160} required value={draft.title} onChange={e=>updateField("title",e.target.value)} disabled={draft.sent||draft.sending}/>{errors.title&&<span className="bug-field-error" role="alert">{errors.title}</span>}</label>
      <label className="bug-field">{t.kind}<select value={draft.kind} onChange={e=>updateField("kind",e.target.value as ReportValues["kind"])} disabled={draft.sent||draft.sending}><option value="Bug">{t.bug}</option><option value="Suggestion">{t.suggestion}</option></select>{errors.kind&&<span className="bug-field-error" role="alert">{errors.kind}</span>}</label>
      <label className="bug-field">{t.description}<textarea rows={3} maxLength={5000} required value={draft.description} onChange={e=>updateField("description",e.target.value)} disabled={draft.sent||draft.sending}/>{errors.description&&<span className="bug-field-error" role="alert">{errors.description}</span>}</label>
      <label className="bug-field">{t.area}<select value={draft.area} onChange={e=>updateField("area",e.target.value as ReportValues["area"])} disabled={draft.sent||draft.sending}>{AREA_VALUES.map((value,index)=><option key={value} value={value}>{t.areas[index]}</option>)}</select>{errors.area&&<span className="bug-field-error" role="alert">{errors.area}</span>}</label>
      <label className="bug-field">{t.severity}<select value={draft.severity} onChange={e=>updateField("severity",e.target.value as ReportValues["severity"])} disabled={draft.sent||draft.sending}>{SEVERITY_VALUES.map((value,index)=><option key={value} value={value}>{t.severityOptions[index]}</option>)}</select>{errors.severity&&<span className="bug-field-error" role="alert">{errors.severity}</span>}</label>
      <label className="bug-field">{t.textLabel}<textarea rows={Math.min(14,Math.max(7,draft.optionalInfo.split("\n").length+1))} maxLength={5000} value={draft.optionalInfo} onChange={e=>updateField("optionalInfo",e.target.value)} disabled={draft.sent||draft.sending}/>{errors.optionalInfo&&<span className="bug-field-error" role="alert">{errors.optionalInfo}</span>}</label>
      <label className="bug-review"><input type="checkbox" checked={draft.reviewed} onChange={e=>updateField("reviewed",e.target.checked)} disabled={draft.sent||draft.sending}/>{t.reviewed}</label>
      {errors.reviewed&&<p className="bug-field-error" role="alert">{errors.reviewed}</p>}
      <div className={styles.actions}>
        {!draft.sent&&<button type="submit" className={styles.send} disabled={draft.sending}>{draft.sending?t.sending:t.send}</button>}
        <button type="button" onClick={()=>void flow.copy()}>{t.copy}</button>
        <button type="button" onClick={()=>void flow.openForm()}>{t.openForm} <span aria-hidden="true">↗</span></button>
        <button type="button" className={styles.close} disabled={draft.sending} onClick={flow.reset}>{t.close}</button>
      </div>
    </form>
    {state.copied!==null&&<p role="status">{state.copied?t.copied:t.notCopied}</p>}
    {draft.sent&&<p role="status">{t.sent}</p>}{draft.error&&<p role="alert">{t.sendError}</p>}
    <p>{t.link}: <a href={state.report.url} target="_blank" rel="noopener noreferrer" onClick={e=>{if(isTauri()){e.preventDefault();void invoke("open_bug_report")}}}>{state.report.url}</a></p>
  </div>;
}

export function ReportBugButton({language,compact}:{language:Language;compact?:boolean}){
  const t=TEXT[language];const flow=useBugReport();const {visible,toggle}=flow;
  return <div className={"bug-report"+(compact?" is-compact":"")}>
    <button type="button" className={compact?"alt compact":"alt"} aria-expanded={visible} onClick={toggle}>{t.button}</button>
    {!compact&&<p className="bug-hint">{t.hint}</p>}
    {visible&&<BugReportNote flow={flow} language={language}/>}
  </div>;
}
export const helpTitle=(language:Language)=>TEXT[language].title;

export function ReportBugToggle({language}:{language:Language}){
  const t=TEXT[language];const flow=useBugReport();const {state,visible,toggle,reset}=flow;
  return <>
    <button type="button" className="sidebar-toggle report-toggle" aria-label={t.button} title={t.button} aria-expanded={visible} onClick={toggle}>
      <svg aria-hidden="true" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><path d="M9 7.5a3 3 0 0 1 6 0"/><rect x="7" y="7.5" width="10" height="11" rx="5"/><path d="M12 12v6.5M4 11l3 1.5M20 11l-3 1.5M4 18l3-1.5M20 18l-3-1.5M9 4.5 10.5 6M15 4.5 13.5 6"/></svg>
    </button>
    {visible&&<div className="report-toggle-note"><BugReportNote flow={flow} language={language}/>{state.kind==="failed"&&<button type="button" className="alt compact" aria-label={t.close} onClick={reset}>×</button>}</div>}
  </>;
}
