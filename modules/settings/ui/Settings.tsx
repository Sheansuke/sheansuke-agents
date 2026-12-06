import React,{useState,useEffect} from "react";
import claudeIcon from "../../../web/assets/claude.png";
import openaiIcon from "../../../web/assets/openai.png";
import type {ModelChoice,Language,Provider} from "../../../web/types";
import {AgentsManager,type AgentsManagerProps} from "./AgentsManager";
import {CodexPersonalConfig} from "./CodexPersonalConfig";
import {ProviderExecutable} from "./ProviderExecutable";
import {ComingSoonProviders} from "./ComingSoonProviders";
import type {ProviderSettings} from "../../../web/transport";
import type {UIStrings} from "../../../web/i18n";
import {McpServers} from "../../app-mcps";
import {NotificationSettings} from "../../notifications";
const providerNames: Record<Provider,string> = {codex:"Codex",claude:"Claude"};
const providerIcons: Record<Provider,string> = {codex:openaiIcon,claude:claudeIcon};
type Theme = "light" | "dark";
export function useSettings(){
  const [language,setLanguage]=useState<Language>(()=>localStorage.getItem("department-language")==="es"?"es":"en");
  useEffect(()=>{document.documentElement.lang=language;localStorage.setItem("department-language",language)},[language]);
  const [theme,setTheme]=useState<Theme>(()=>localStorage.getItem("department-theme")==="dark"?"dark":"light");
  useEffect(()=>{document.documentElement.dataset.theme=theme;localStorage.setItem("department-theme",theme)},[theme]);
  const [showNerdMetrics,setShowNerdMetrics]=useState(()=>localStorage.getItem("department-nerd-metrics")!=="false");
  useEffect(()=>{localStorage.setItem("department-nerd-metrics",String(showNerdMetrics))},[showNerdMetrics]);
  return {language,setLanguage,theme,setTheme,showNerdMetrics,setShowNerdMetrics};
}
export type SettingsSection="general"|"agents"|"providers"|"mcps";
export function Settings({t,language,onChange,theme,onThemeChange,showNerdMetrics,onNerdMetricsChange,section,onSectionChange,agentsLoading,providers,onSaveProvider,catalog,onRefreshModels,catalogLoading,catalogError,...agentProps}:{t:UIStrings;language:Language;onChange:(language:Language)=>void;theme:Theme;onThemeChange:(theme:Theme)=>void;showNerdMetrics:boolean;onNerdMetricsChange:(show:boolean)=>void;section:SettingsSection;onSectionChange:(section:SettingsSection)=>void;agentsLoading:boolean;providers:ProviderSettings[];onSaveProvider:(settings:ProviderSettings)=>Promise<void>;catalog:Record<Provider,ModelChoice[]>;onRefreshModels:(provider:Provider)=>void;catalogLoading:Partial<Record<Provider,boolean>>;catalogError:Partial<Record<Provider,string>>}&AgentsManagerProps) {
  const setSection=onSectionChange;
  return <div className="settings-layout">
    <nav className="settings-nav" aria-label={t.settings}>
      <strong>{t.settings}</strong>
      <button type="button" aria-current={section==="general"?"page":undefined} onClick={()=>setSection("general")}>{language==="es"?"General":"General"}</button>
      <button type="button" aria-current={section==="providers"?"page":undefined} onClick={()=>setSection("providers")}>{language==="es"?"Proveedores":"Providers"}</button>
      <button type="button" aria-current={section==="agents"?"page":undefined} onClick={()=>setSection("agents")}>{language==="es"?"Agentes":"Agents"}</button>
      <button type="button" aria-current={section==="mcps"?"page":undefined} onClick={()=>setSection("mcps")}>MCPs</button>
    </nav>
    <div className="settings-content">
      <header className="settings-content-header"><span>{t.settings}</span><span aria-hidden="true">/</span><strong>{section==="general"?"General":section==="providers"?(language==="es"?"Proveedores":"Providers"):section==="mcps"?"MCPs":(language==="es"?"Agentes":"Agents")}</strong></header>
      {section==="general"?<div className="settings-section">
        <h2>General</h2>
        <div className="settings-row"><label htmlFor="language-setting">{t.language}</label><select id="language-setting" value={language} onChange={e=>onChange(e.target.value as Language)}><option value="en">English</option><option value="es">Español</option></select></div>
        <div className="settings-row"><label htmlFor="theme-setting">{t.theme}</label><select id="theme-setting" value={theme} onChange={e=>onThemeChange(e.target.value as Theme)}><option value="light">{t.lightTheme}</option><option value="dark">{t.darkTheme}</option></select></div>
        <div className="settings-row"><label htmlFor="metrics-setting">{t.nerdMetrics}</label><input id="metrics-setting" type="checkbox" checked={showNerdMetrics} onChange={e=>onNerdMetricsChange(e.target.checked)}/></div>
        <NotificationSettings language={language}/>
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
            {(p.id==="codex"||p.id==="claude")&&<ProviderExecutable provider={p} language={language} onSaved={settings=>void onSaveProvider(settings)}/>}
          </div></details>
          <label className="provider-switch"><input type="checkbox" role="switch" checked={p.enabled} aria-label={`${language==="es"?"Permitir uso de":"Allow use of"} ${providerNames[p.id]}`} onChange={e=>void onSaveProvider({...p,enabled:e.target.checked})}/><span aria-hidden="true"/></label>
        </div>)}</div>
        <ComingSoonProviders language={language}/>
      </div>:section==="mcps"?<McpServers language={language}/>:<AgentsManager key={agentProps.activeDepartmentId} language={language} t={t} busy={agentsLoading} {...agentProps}/>}
    </div>
  </div>;
}
