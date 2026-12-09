import React,{useState,useEffect} from "react";
import logoMark from "../../../web/assets/logo-mark.png";
import claudeIcon from "../../../web/assets/claude.png";
import openaiIcon from "../../../web/assets/openai.png";
import antigravityIcon from "../../../web/assets/antigravity.png";
import type {ModelChoice,Language,Provider} from "../../../web/types";
import {AgentsManager,type AgentsManagerProps} from "./AgentsManager";
import {CodexPersonalConfig} from "./CodexPersonalConfig";
import {AntigravityPersonalConfig} from "./AntigravityPersonalConfig";
import {ProviderExecutable} from "./ProviderExecutable";
import {ReportBugButton,helpTitle} from "./ReportBug";
import {AboutLegal} from "./AboutLegal";
import {AntigravityAccount} from "./AntigravityAccount";
import {ComingSoonProviders} from "./ComingSoonProviders";
import type {ProviderSettings} from "../../../web/transport";
import type {UIStrings} from "../../../web/i18n";
import {McpServers} from "../../app-mcps";
import {InboundSettings} from "../../inbound-mcp";
import {NotificationSettings} from "../../notifications";
import {THEME_KEY,parseThemePref,resolveTheme,type Theme,type ThemePref} from "./theme";
const providerNames: Record<Provider,string> = {codex:"Codex",claude:"Claude",antigravity:"Antigravity"};
const providerIcons: Record<Provider,string> = {codex:openaiIcon,claude:claudeIcon,antigravity:antigravityIcon};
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
export type SettingsSection="general"|"agents"|"providers"|"mcps";
export function Settings({t,language,onChange,theme,themePref,onThemeChange,showNerdMetrics,onNerdMetricsChange,uiScale,onUiScaleChange,fontChoice,onFontChoiceChange,section,onSectionChange,agentsLoading,providers,onSaveProvider,catalog,onRefreshModels,catalogLoading,catalogError,...agentProps}:{t:UIStrings;language:Language;onChange:(language:Language)=>void;theme:Theme;themePref:ThemePref;onThemeChange:(theme:ThemePref)=>void;showNerdMetrics:boolean;onNerdMetricsChange:(show:boolean)=>void;uiScale:number;onUiScaleChange:(scale:number)=>void;fontChoice:FontChoice;onFontChoiceChange:(font:FontChoice)=>void;section:SettingsSection;onSectionChange:(section:SettingsSection)=>void;agentsLoading:boolean;providers:ProviderSettings[];onSaveProvider:(settings:ProviderSettings)=>Promise<void>;catalog:Record<Provider,ModelChoice[]>;onRefreshModels:(provider:Provider)=>void;catalogLoading:Partial<Record<Provider,boolean>>;catalogError:Partial<Record<Provider,string>>}&AgentsManagerProps) {
  const setSection=onSectionChange;
  return <div className="settings-layout">
    <nav className="settings-nav" aria-label={t.settings}>
      <strong className="settings-nav-title"><img src={logoMark} alt="" width="22" height="22"/>{t.settings}</strong>
      <button type="button" aria-current={section==="general"?"page":undefined} onClick={()=>setSection("general")}>{language==="es"?"General":"General"}</button>
      <button type="button" aria-current={section==="providers"?"page":undefined} onClick={()=>setSection("providers")}>{language==="es"?"Proveedores":"Providers"}</button>
      <button type="button" aria-current={section==="agents"?"page":undefined} onClick={()=>setSection("agents")}>{language==="es"?"Agentes":"Agents"}</button>
      <button type="button" aria-current={section==="mcps"?"page":undefined} onClick={()=>setSection("mcps")}>MCPs</button>
      <div className="settings-nav-footer"><ReportBugButton language={language} compact/></div>
    </nav>
    <div className="settings-content">
      <header className="settings-content-header"><span>{t.settings}</span><span aria-hidden="true">/</span><strong>{section==="general"?"General":section==="providers"?(language==="es"?"Proveedores":"Providers"):section==="mcps"?"MCPs":(language==="es"?"Agentes":"Agents")}</strong></header>
      {section==="general"?<div className="settings-section">
        <h2>General</h2>
        <div className="settings-row"><label htmlFor="language-setting">{t.language}</label><select id="language-setting" value={language} onChange={e=>onChange(e.target.value as Language)}><option value="en">English</option><option value="es">Español</option></select></div>
        <div className="settings-row"><label htmlFor="theme-follow-setting">{t.followSystemTheme}</label><input id="theme-follow-setting" type="checkbox" checked={themePref==="system"} onChange={e=>onThemeChange(e.target.checked?"system":theme)}/></div>
        <div className="settings-row"><label htmlFor="theme-setting">{t.darkMode}</label><input id="theme-setting" className="theme-switch" type="checkbox" role="switch" checked={theme==="dark"} disabled={themePref==="system"} onChange={e=>onThemeChange(e.target.checked?"dark":"light")}/></div>
        <div className="settings-row"><label htmlFor="font-setting">{language==="es"?"Tipo de letra":"Font"}</label><select id="font-setting" value={fontChoice} onChange={e=>onFontChoiceChange(e.target.value as FontChoice)}>{fontChoices.map(f=><option key={f} value={f}>{fontLabels[f][language]}</option>)}</select></div>
        <div className="settings-row"><label htmlFor="scale-setting">{language==="es"?"Tamaño de la interfaz":"Interface size"}</label><span className="settings-scale"><input id="scale-setting" type="range" min={MIN_SCALE} max={MAX_SCALE} step={5} value={uiScale} onChange={e=>onUiScaleChange(Number(e.target.value))} aria-valuetext={`${uiScale}%`}/><output htmlFor="scale-setting">{uiScale}%</output><button type="button" className="alt compact" onClick={()=>onUiScaleChange(DEFAULT_SCALE)} disabled={uiScale===DEFAULT_SCALE}>{language==="es"?"Restablecer":"Reset"}</button></span></div>
        <div className="settings-row"><label htmlFor="metrics-setting">{t.nerdMetrics}</label><input id="metrics-setting" className="theme-switch" type="checkbox" role="switch" checked={showNerdMetrics} onChange={e=>onNerdMetricsChange(e.target.checked)}/></div>
        <NotificationSettings language={language}/>
        <section className="settings-help" aria-label={helpTitle(language)}><h3>{helpTitle(language)}</h3><ReportBugButton language={language}/></section>
        <AboutLegal language={language}/>
      </div>:section==="providers"?<div className="settings-section"><h2>{language==="es"?"Proveedores":"Providers"}</h2>
        <div className="provider-list">{providers.map(p=><div key={p.id} className="provider-card">
          <details className="provider-details"><summary className="provider-summary">
            <span className="provider-mark" aria-hidden="true"><img src={providerIcons[p.id]} alt=""/></span>
            <span className="provider-identity"><strong>{providerNames[p.id]}</strong><small>{p.enabled?(language==="es"?"Habilitado":"Enabled"):(language==="es"?"Deshabilitado":"Disabled")}</small></span>
          </summary>
          <div className="provider-config">
            {!p.enabled?<p>{language==="es"?"Activa el proveedor para configurar los modelos.":"Enable the provider to configure models."}</p>:<><div className="provider-config-heading"><div><strong>{language==="es"?"Modelos":"Models"}</strong><p>{language==="es"?"Elige los modelos que aparecerán al seleccionar.":"Choose which models appear in selectors."}</p></div><button type="button" className="alt compact" onClick={()=>onRefreshModels(p.id)} disabled={catalogLoading[p.id]}>{catalogLoading[p.id]?(language==="es"?"Consultando…":"Loading…"):(language==="es"?"Actualizar":"Refresh")}</button></div>
            {catalogError[p.id]&&<p role="alert" className="provider-error">{catalogError[p.id]}</p>}
            <label className="provider-model"><input type="checkbox" checked={p.selectedModels===null} onChange={e=>void onSaveProvider({...p,selectedModels:e.target.checked?null:catalog[p.id].map(m=>m.id)})}/><span>{language==="es"?"Todos los modelos":"All models"}</span></label>
            {p.selectedModels!==null&&catalog[p.id].map(m=><label className="provider-model" key={m.id}><input type="checkbox" checked={p.selectedModels!.includes(m.id)} onChange={e=>void onSaveProvider({...p,selectedModels:e.target.checked?[...p.selectedModels!,m.id]:p.selectedModels!.filter(x=>x!==m.id)})}/><span>{m.label}</span></label>)}</>}
            {p.id==="codex"&&<CodexPersonalConfig provider={p} language={language} onSave={settings=>void onSaveProvider(settings)}/>}
            {p.id==="antigravity"&&<AntigravityPersonalConfig provider={p} language={language} onSave={settings=>void onSaveProvider(settings)}/>}
            {p.id==="antigravity"&&p.enabled&&<AntigravityAccount language={language}/>}
            <ProviderExecutable provider={p} language={language} onSaved={settings=>void onSaveProvider(settings)}/>
          </div></details>
          <label className="provider-switch"><input type="checkbox" role="switch" checked={p.enabled} aria-label={`${language==="es"?"Permitir uso de":"Allow use of"} ${providerNames[p.id]}`} onChange={e=>void onSaveProvider({...p,enabled:e.target.checked})}/><span aria-hidden="true"/></label>
        </div>)}</div>
        <ComingSoonProviders language={language}/>
      </div>:section==="mcps"?<><McpServers language={language}/><div className="settings-section ib-wrap"><InboundSettings language={language} departments={agentProps.departments}/></div></>:<AgentsManager key={agentProps.activeDepartmentId} language={language} t={t} busy={agentsLoading} {...agentProps}/>}
    </div>
  </div>;
}
