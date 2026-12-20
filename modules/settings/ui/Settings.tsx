import {Permissions} from "./Permissions";
import type {FlowState} from "../../agent-flow";
import accountStyles from "./CodexPersonalConfig.module.css";
import {codexLogin} from "../../../web/transport";
import {claudeLogin} from "../../../web/transport";
import type {ClaudeLogin} from "../../../web/transport";
import React,{useLayoutEffect,useRef,useState,useEffect} from "react";
import logoMark from "../../../web/assets/logo-mark.png";
import claudeIcon from "../../../web/assets/claude.png";
import openaiIcon from "../../../web/assets/openai.png";
import antigravityIcon from "../../../web/assets/antigravity.png";
import type {ModelChoice,Language,Provider} from "../../../web/types";
import {AgentsManager,type AgentsManagerProps} from "./AgentsManager";
import {CoordinatorSettings} from "./CoordinatorSettings";
import {CodexPersonalConfig} from "./CodexPersonalConfig";
import {AntigravityPersonalConfig} from "./AntigravityPersonalConfig";
import {ProviderExecutable} from "./ProviderExecutable";
import {ReportBugButton,helpTitle} from "./ReportBug";
import {AboutLegal} from "./AboutLegal";
import {CheckUpdatesButton} from "../../app-updates/ui/AppUpdates";
import {AntigravityAccount} from "./AntigravityAccount";
import {OllamaProviderCard,type useOllamaStatus} from "../../ollama";
import {ComingSoonProviders} from "./ComingSoonProviders";
import type {CodexLogin,ProviderSettings} from "../../../web/transport";
import type {UIStrings} from "../../../web/i18n";
import {McpServers} from "../../app-mcps";
import {InboundSettings,McpIcon} from "../../inbound-mcp";
import {MigrationPreviews} from "../../migration";
import {NotificationSettings} from "../../notifications";
import {THEME_KEY,parseThemePref,resolveTheme,type Theme,type ThemePref} from "./theme";
import providerStyles from "./ProviderCard.module.css";
const providerNames: Record<Provider,string> = {codex:"Codex",claude:"Claude",antigravity:"Antigravity"};
const providerIcons: Record<Provider,string> = {codex:openaiIcon,claude:claudeIcon,antigravity:antigravityIcon};
function NavIcon({d}:{d:string}){return <svg className="settings-nav-icon" viewBox="0 0 24 24" aria-hidden="true"><path d={d}/></svg>}
export type FontChoice = "system"|"segoe"|"sans"|"serif"|"mono";
const fontStacks: Record<FontChoice,string> = {system:"system-ui,sans-serif",segoe:'"Segoe UI",system-ui,sans-serif',sans:'Inter,Roboto,"Helvetica Neue",Arial,sans-serif',serif:'Georgia,"Times New Roman",serif',mono:'ui-monospace,"Cascadia Mono",Consolas,monospace'};
const fontChoices=Object.keys(fontStacks) as FontChoice[];
const fontLabels: Record<FontChoice,{en:string;es:string}> = {system:{en:"System default",es:"Predeterminada del sistema"},segoe:{en:"Segoe UI",es:"Segoe UI"},sans:{en:"Sans-serif",es:"Sans-serif"},serif:{en:"Serif",es:"Serif"},mono:{en:"Monospace",es:"Monoespaciada"}};
const BASE_FONT_PX=14, MIN_SCALE=85, MAX_SCALE=115, DEFAULT_SCALE=100;
function readScale(){const n=Number(localStorage.getItem("department-ui-scale"));return Number.isFinite(n)&&n>=MIN_SCALE&&n<=MAX_SCALE?Math.round(n):DEFAULT_SCALE}
function readFont():FontChoice{const v=localStorage.getItem("department-font") as FontChoice;return fontChoices.includes(v)?v:"system"}
export function useSettings(){
  const [language,setLanguage]=useState<Language>(()=>localStorage.getItem("department-language")==="es"?"es":"en");
  useEffect(()=>{document.documentElement.lang=language;localStorage.setItem("department-language",language)},[language]);
  const [themePref,setThemePref]=useState<ThemePref>(()=>parseThemePref(localStorage.getItem(THEME_KEY)));
  const [systemDark,setSystemDark]=useState(()=>window.matchMedia("(prefers-color-scheme: dark)").matches);
  useEffect(()=>{const query=window.matchMedia("(prefers-color-scheme: dark)");const sync=()=>setSystemDark(query.matches);sync();query.addEventListener("change",sync);return()=>query.removeEventListener("change",sync)},[]);
  const theme=resolveTheme(themePref,systemDark);
  useEffect(()=>{document.documentElement.dataset.theme=theme},[theme]);
  useEffect(()=>{localStorage.setItem(THEME_KEY,themePref)},[themePref]);
  const [showNerdMetrics,setShowNerdMetrics]=useState(()=>localStorage.getItem("department-nerd-metrics")!=="false");
  useEffect(()=>{localStorage.setItem("department-nerd-metrics",String(showNerdMetrics))},[showNerdMetrics]);
  const [uiScale,setUiScale]=useState(readScale);
  useEffect(()=>{document.documentElement.style.fontSize=`${(BASE_FONT_PX*uiScale/100).toFixed(2)}px`;localStorage.setItem("department-ui-scale",String(uiScale))},[uiScale]);
  const [fontChoice,setFontChoice]=useState<FontChoice>(readFont);
  useEffect(()=>{document.documentElement.style.fontFamily=fontStacks[fontChoice];localStorage.setItem("department-font",fontChoice)},[fontChoice]);
  return {language,setLanguage,theme,themePref,setThemePref,showNerdMetrics,setShowNerdMetrics,uiScale,setUiScale,fontChoice,setFontChoice};
}
export type SettingsSection="general"|"personalization"|"permissions"|"notifications"|"agents"|"coordinator"|"providers"|"mcps";
export function Settings({permissionFlow,permissionDepartment,permissionBusy,t,language,onChange,theme,themePref,onThemeChange,showNerdMetrics,onNerdMetricsChange,uiScale,onUiScaleChange,fontChoice,onFontChoiceChange,section,onSectionChange,agentsLoading,providers,onSaveProvider,catalog,onRefreshModels,catalogLoading,catalogError,onReplayTour,ollama,...agentProps}:{permissionFlow:FlowState;permissionDepartment:string;permissionBusy:boolean;ollama:ReturnType<typeof useOllamaStatus>;t:UIStrings;language:Language;onChange:(language:Language)=>void;theme:Theme;themePref:ThemePref;onThemeChange:(theme:ThemePref)=>void;showNerdMetrics:boolean;onNerdMetricsChange:(show:boolean)=>void;uiScale:number;onUiScaleChange:(scale:number)=>void;fontChoice:FontChoice;onFontChoiceChange:(font:FontChoice)=>void;section:SettingsSection;onSectionChange:(section:SettingsSection)=>void;agentsLoading:boolean;providers:ProviderSettings[];onSaveProvider:(settings:ProviderSettings)=>Promise<void>;catalog:Record<Provider,ModelChoice[]>;onRefreshModels:(provider:Provider)=>void;catalogLoading:Partial<Record<Provider,boolean>>;catalogError:Partial<Record<Provider,string>>;onReplayTour:()=>void}&AgentsManagerProps) {
  const [agyStatus,setAgyStatus]=useState<"checking"|"ok"|"none"|"running">("checking");
  const [claudeStatus,setClaudeStatus]=useState<ClaudeLogin|null>(null);
  const [claudeBusy,setClaudeBusy]=useState(false);
  const [claudeError,setClaudeError]=useState("");
  const claudeEnabled=providers.some(p=>p.id==="claude"&&p.enabled);
  async function refreshClaude(action:"status"|"login"){
    if(action==="login")setClaudeBusy(true);
    try{const result=await claudeLogin(action);setClaudeStatus(result);setClaudeError("")}
    catch{setClaudeStatus({signedIn:false,available:false,running:false,url:null,error:null});setClaudeError(language==="es"?"No se pudo conectar con Claude. Reinicia la app si acabas de actualizarla y revisa la ruta del programa.":"Could not connect to Claude. If you just updated the app, restart it and check the program path.")}
    finally{if(action==="login")setClaudeBusy(false)}
  }
  useEffect(()=>{if(section==="providers"&&claudeEnabled)void refreshClaude("status")},[section,claudeEnabled]);
  useEffect(()=>{if(!claudeStatus?.running)return;const timer=setInterval(()=>void refreshClaude("status"),3000);return()=>clearInterval(timer)},[claudeStatus?.running]);
  const [codexStatus,setCodexStatus]=useState<CodexLogin|null>(null);
  const [codexBusy,setCodexBusy]=useState(false);
  const [codexError,setCodexError]=useState("");
  const codexEnabled=providers.some(p=>p.id==="codex"&&p.enabled&&!p.personalConfig);
  useEffect(()=>{if(section!=="providers"||!codexEnabled)return;let active=true;
    const check=()=>void codexLogin("status").then(v=>{if(active)setCodexStatus(v)}).catch(()=>{});
    check();const timer=setInterval(check,5000);return()=>{active=false;clearInterval(timer)};
  },[section,codexEnabled]);
  async function signInCodex(){setCodexBusy(true);try{setCodexStatus(await codexLogin("login"));setCodexError("")}catch{setCodexError(language==="es"?"No se pudo iniciar sesión en Codex.":"Could not start Codex sign-in.")}finally{setCodexBusy(false)}}

  const setSection=onSectionChange;
  const content=useRef<HTMLDivElement>(null);
  useLayoutEffect(()=>{if(content.current)content.current.scrollTop=0},[section]);
  return <div className="settings-layout">
    <nav className="settings-nav" aria-label={t.settings}>
      <strong className="settings-nav-title"><img src={logoMark} alt="" width="22" height="22"/>{t.settings}</strong>
      <button type="button" aria-current={section==="general"?"page":undefined} onClick={()=>setSection("general")}><NavIcon d="M12 3v2m0 14v2M3 12h2m14 0h2M5.6 5.6 7 7m10 10 1.4 1.4m0-12.8L17 7M7 17l-1.4 1.4M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0Z"/>General</button>
      <button type="button" aria-current={section==="providers"?"page":undefined} onClick={()=>setSection("providers")}><NavIcon d="M4 7h16M4 12h16M4 17h16M8 5v4m8 1v4m-5 1v4"/>{language==="es"?"Proveedores":"Providers"}</button>
      <button type="button" aria-current={section==="agents"?"page":undefined} onClick={()=>setSection("agents")}><NavIcon d="M16 21v-2a4 4 0 0 0-4-4H8a4 4 0 0 0-4 4v2m6-10a4 4 0 1 0 0-8 4 4 0 0 0 0 8Zm7-3h5m-2.5-2.5v5"/>{language==="es"?"Agentes":"Agents"}</button>
      <button type="button" aria-current={section==="coordinator"?"page":undefined} onClick={()=>setSection("coordinator")}><NavIcon d="M12 3l2.5 5.5L20 9l-4 4 1 6-5-3-5 3 1-6-4-4 5.5-.5z"/>{language==="es"?"Coordinador":"Coordinator"}</button>
      <button type="button" aria-current={section==="permissions"?"page":undefined} onClick={()=>setSection("permissions")}><NavIcon d="M12 2l8 3v6c0 5-4 9-8 11-4-2-8-6-8-11V5z M8 12l3 3 5-6"/>{language==="es"?"Permisos":"Permissions"}</button>
      <button type="button" aria-current={section==="mcps"?"page":undefined} onClick={()=>setSection("mcps")}><McpIcon className="settings-nav-icon"/>MCPs</button>
      <button type="button" aria-current={section==="personalization"?"page":undefined} onClick={()=>setSection("personalization")}><NavIcon d="M4 4h16v16H4zM8 8h8m-8 4h5m-5 4h8"/>{language==="es"?"Personalización":"Personalization"}</button>
      <button type="button" aria-current={section==="notifications"?"page":undefined} onClick={()=>setSection("notifications")}><NavIcon d="M18 9a6 6 0 0 0-12 0c0 7-3 7-3 9h18c0-2-3-2-3-9m-8 12h4"/>{language==="es"?"Notificaciones":"Notifications"}</button>
      <div className="settings-nav-footer"><ReportBugButton language={language} compact/></div>
    </nav>
    <div ref={content} className="settings-content">
      <header className="settings-content-header"><span>{t.settings}</span><span aria-hidden="true">/</span><strong>{section==="general"?"General":section==="providers"?(language==="es"?"Proveedores":"Providers"):section==="permissions"?(language==="es"?"Permisos":"Permissions"):section==="mcps"?"MCPs":section==="personalization"?(language==="es"?"Personalización":"Personalization"):section==="notifications"?(language==="es"?"Notificaciones":"Notifications"):section==="coordinator"?(language==="es"?"Coordinador":"Coordinator"):(language==="es"?"Agentes":"Agents")}</strong></header>
      {section==="general"?<div className="settings-section">
        <h2>General</h2>
        <div className="settings-row"><label htmlFor="language-setting">{t.language}</label><select id="language-setting" value={language} onChange={e=>onChange(e.target.value as Language)}><option value="en">English</option><option value="es">Español</option></select></div>
        <div className="settings-row"><label htmlFor="theme-setting">{language==="es"?"Tema":"Theme"}</label><select id="theme-setting" value={themePref} onChange={e=>onThemeChange(e.target.value as ThemePref)}><option value="light">{language==="es"?"Claro":"Light"}</option><option value="dark">{language==="es"?"Oscuro":"Dark"}</option><option value="system">{language==="es"?"Sistema":"System"}</option></select></div>
        <div className="settings-row"><label htmlFor="font-setting">{language==="es"?"Tipo de letra":"Font"}</label><select id="font-setting" value={fontChoice} onChange={e=>onFontChoiceChange(e.target.value as FontChoice)}>{fontChoices.map(f=><option key={f} value={f}>{fontLabels[f][language]}</option>)}</select></div>
        <div className="settings-row"><label htmlFor="scale-setting">{language==="es"?"Tamaño de la interfaz":"Interface size"}</label><span className="settings-scale"><input id="scale-setting" type="range" min={MIN_SCALE} max={MAX_SCALE} step={5} value={uiScale} onChange={e=>onUiScaleChange(Number(e.target.value))} aria-valuetext={`${uiScale}%`}/><output htmlFor="scale-setting">{uiScale}%</output><button type="button" className="alt compact" onClick={()=>onUiScaleChange(DEFAULT_SCALE)} disabled={uiScale===DEFAULT_SCALE}>{language==="es"?"Restablecer":"Reset"}</button></span></div>
        <section className="settings-help" aria-label={helpTitle(language)}><h3>{helpTitle(language)}</h3><div className="settings-help-actions"><button type="button" className="alt compact" onClick={onReplayTour}>{language==="es"?"Ver el recorrido de nuevo":"Replay the app tour"}</button><ReportBugButton language={language}/></div></section>
        <AboutLegal language={language}/>
        <CheckUpdatesButton language={language}/>
      </div>:section==="personalization"?<div className="settings-section"><h2>{language==="es"?"Personalización":"Personalization"}</h2><div className="settings-row"><label htmlFor="metrics-setting">{t.nerdMetrics}</label><input id="metrics-setting" className="theme-switch" type="checkbox" role="switch" checked={showNerdMetrics} onChange={e=>onNerdMetricsChange(e.target.checked)}/></div></div>
      :section==="permissions"?<Permissions key={agentProps.activeDepartmentId} departmentId={agentProps.activeDepartmentId} name={permissionDepartment} flow={permissionFlow} language={language} busy={permissionBusy||agentsLoading}/>
      :section==="notifications"?<div className="settings-section"><h2>{language==="es"?"Notificaciones":"Notifications"}</h2><NotificationSettings language={language}/></div>
      :section==="providers"?<div className="settings-section"><h2 data-tour="providers-heading">{language==="es"?"Proveedores":"Providers"}</h2>
        <div data-tour="provider-list" className="provider-list">{providers.map(p=><div key={p.id} className="provider-card">
          <details className={`provider-details ${providerStyles.details}`}><summary className="provider-summary">
            <span className="provider-mark" aria-hidden="true"><img src={providerIcons[p.id]} alt=""/></span>
            <span className="provider-identity"><strong>{providerNames[p.id]}</strong>
              <small>{!p.enabled?(language==="es"?"Deshabilitado":"Disabled"):
                p.id==="claude"?(claudeStatus?.running?(language==="es"?"Habilitado · Esperando autorización":"Enabled · Waiting for authorization"):claudeStatus?.signedIn?(language==="es"?"Habilitado · Sesión iniciada":"Enabled · Signed in"):claudeStatus?.available?(language==="es"?"Habilitado · Requiere iniciar sesión":"Enabled · Sign-in required"):(language==="es"?"Habilitado · Sesión sin verificar":"Enabled · Sign-in unverified")):
                p.id==="codex"&&!p.personalConfig?(codexStatus?.loginRunning?(language==="es"?"Habilitado · Esperando autorización":"Enabled · Waiting for authorization"):codexStatus?.loggedIn?(language==="es"?"Habilitado · Sesión iniciada":"Enabled · Signed in"):codexStatus?(language==="es"?"Habilitado · Requiere iniciar sesión":"Enabled · Sign-in required"):(language==="es"?"Habilitado · Sesión sin verificar":"Enabled · Sign-in unverified")):
                p.id==="antigravity"?(agyStatus==="ok"?(language==="es"?"Habilitado · Sesión iniciada":"Enabled · Signed in"):agyStatus==="running"?(language==="es"?"Habilitado · Esperando autorización":"Enabled · Waiting for authorization"):agyStatus==="none"?(language==="es"?"Habilitado · Requiere iniciar sesión":"Enabled · Sign-in required"):(language==="es"?"Habilitado · Comprobando sesión…":"Enabled · Checking sign-in…")):
                (language==="es"?"Habilitado":"Enabled")}</small>
            </span>
          </summary>
          <div className={`provider-config ${providerStyles.config}`}>
            {p.id==="claude"&&p.enabled&&<section className={accountStyles.account}>
              <h3>{language==="es"?"Cuenta de Claude":"Claude account"}</h3>
              <p>{claudeStatus?.signedIn?(language==="es"?"Sesión iniciada con una suscripción compatible.":"Signed in with a supported subscription."):(language==="es"?"Autoriza tu cuenta para usar Claude con una suscripción compatible.":"Authorize your account to use Claude with a supported subscription.")}</p>
              {!claudeStatus?.signedIn&&<button type="button" className={accountStyles.primary} disabled={claudeBusy||claudeStatus?.running} onClick={()=>void refreshClaude("login")}>{claudeBusy||claudeStatus?.running?(language==="es"?"Esperando autorización…":"Waiting for authorization…"):(language==="es"?"Iniciar sesión":"Sign in")}</button>}
              {claudeStatus?.running&&claudeStatus.url&&<a href={claudeStatus.url} target="_blank" rel="noreferrer">{language==="es"?"Abrir autorización":"Open authorization"}</a>}
              {claudeError&&<p role="alert">{claudeError}</p>}
            </section>}
            {!p.enabled?<p>{language==="es"?"Activa el proveedor para configurar los modelos.":"Enable the provider to configure models."}</p>:<><section className={providerStyles.modelSection}><div className="provider-config-heading"><div><strong>{language==="es"?"Modelos":"Models"}</strong><p>{language==="es"?"Elige los modelos que aparecerán al seleccionar.":"Choose which models appear in selectors."}</p></div><button type="button" className="alt compact" onClick={()=>onRefreshModels(p.id)} disabled={catalogLoading[p.id]}>{catalogLoading[p.id]?(language==="es"?"Consultando…":"Loading…"):(language==="es"?"Actualizar":"Refresh")}</button></div>
            {catalogError[p.id]&&<p role="alert" className="provider-error">{catalogError[p.id]}</p>}
            <label className="provider-model"><input type="checkbox" checked={p.selectedModels===null} onChange={e=>void onSaveProvider({...p,selectedModels:e.target.checked?null:catalog[p.id].map(m=>m.id)})}/><span>{language==="es"?"Todos los modelos":"All models"}</span></label>
            {p.selectedModels!==null&&catalog[p.id].map(m=><label className="provider-model" key={m.id}><input type="checkbox" checked={p.selectedModels!.includes(m.id)} onChange={e=>void onSaveProvider({...p,selectedModels:e.target.checked?[...p.selectedModels!,m.id]:p.selectedModels!.filter(x=>x!==m.id)})}/><span>{m.label}</span></label>)}</section></>}
            {p.id==="claude"&&p.enabled&&(claudeError||claudeStatus?.error)&&<p role="alert" className="provider-error">{claudeError||claudeStatus?.error}</p>}
            {p.id==="codex"&&<CodexPersonalConfig onLoginStatus={setCodexStatus} provider={p} language={language} onSave={settings=>void onSaveProvider(settings)}/>}
            {p.id==="antigravity"&&<AntigravityPersonalConfig provider={p} language={language} onSave={settings=>void onSaveProvider(settings)}/>}
            {p.id==="antigravity"&&p.enabled&&<AntigravityAccount language={language} onStatus={setAgyStatus}/>}
            <ProviderExecutable provider={p} language={language} onSaved={settings=>{void onSaveProvider(settings);if(p.id==="claude")void refreshClaude("status")}}/>
          </div></details>
          <label className="provider-switch"><input type="checkbox" role="switch" checked={p.enabled} aria-label={`${language==="es"?"Permitir uso de":"Allow use of"} ${providerNames[p.id]}`} onChange={e=>void onSaveProvider({...p,enabled:e.target.checked})}/><span aria-hidden="true"/></label>
        </div>)}
        <OllamaProviderCard language={language} ollama={ollama}/>
        </div>
        <ComingSoonProviders language={language}/>
      </div>:section==="coordinator"?<CoordinatorSettings language={language} departments={agentProps.departments} agents={agentProps.agents} activeDepartmentId={agentProps.activeDepartmentId}/>:section==="mcps"?<><McpServers language={language}/><div className="settings-section ib-wrap"><InboundSettings language={language} departments={agentProps.departments}/><MigrationPreviews language={language}/></div></>:<AgentsManager key={agentProps.activeDepartmentId} language={language} t={t} busy={agentsLoading} ollamaEnabled={ollama.status.enabled} ollamaPlatform={ollama.status.platform} {...agentProps}/>}
    </div>
  </div>;
}
