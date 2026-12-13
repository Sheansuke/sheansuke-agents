import {useCallback,useEffect,useState} from "react";
import type {Language,Provider} from "../../../web/types";
import * as transport from "../../../web/transport";
import {OLLAMA_PLATFORMS,OllamaWarning,ollamaErrorText,platformName} from "./OllamaChoice";

export type OllamaStatus={enabled:boolean;platform:Provider;running:boolean;models:{id:string;label:string}[];error:string|null};
const OFF:OllamaStatus={enabled:false,platform:"claude",running:false,models:[],error:null};

/** Settings state of the local-model option: switch, default platform and what the local server answers. Loaded once, refreshed on demand. */
export function useOllamaStatus(){
  const [status,setStatus]=useState<OllamaStatus>(OFF);
  const [loading,setLoading]=useState(false);
  const refresh=useCallback(async()=>{
    setLoading(true);
    try{const r=await transport.ollamaModels();setStatus({enabled:r.enabled,platform:r.platform,running:!r.error,models:r.models,error:r.error})}
    catch{setStatus(s=>({...s,running:false,error:"ollama.notRunning"}))}
    finally{setLoading(false)}
  },[]);
  useEffect(()=>{void refresh()},[refresh]);
  /** Saves the switch and the platform; the screen follows the saved values. */
  const save=useCallback(async(enabled:boolean,platform:Provider)=>{
    await transport.saveOllamaSettings(enabled,platform);
    setStatus(s=>({...s,enabled,platform}));
  },[]);
  return {status,loading,refresh,save};
}

const copy={
  es:{name:"Ollama",on:"Habilitado",off:"Deshabilitado",running:"Ollama en ejecución",down:"Ollama no responde",models:(n:number)=>n===1?"1 modelo":`${n} modelos`,
    intro:"Ejecuta agentes con un modelo local de Ollama a través de una plataforma. Elige Ollama al crear un agente.",
    platform:"Plataforma por defecto",refresh:"Comprobar Ollama",checking:"Comprobando…",installed:"Modelos instalados",
    needs:"Necesitas Ollama y el CLI de la plataforma instalados. Sin iniciar sesión en el proveedor. Aún no verificado sin conexión.",switchLabel:"Permitir el uso de Ollama"},
  en:{name:"Ollama",on:"Enabled",off:"Disabled",running:"Ollama running",down:"Ollama not responding",models:(n:number)=>n===1?"1 model":`${n} models`,
    intro:"Run agents on a local Ollama model through a platform. Choose Ollama when you create an agent.",
    platform:"Default platform",refresh:"Check Ollama",checking:"Checking…",installed:"Installed models",
    needs:"You need Ollama and the platform's CLI installed. No provider sign-in. Not verified offline yet.",switchLabel:"Allow use of Ollama"},
};

/** Settings > Providers card for Ollama, laid out like the provider cards. */
export function OllamaProviderCard({language,ollama}:{language:Language;ollama:ReturnType<typeof useOllamaStatus>}){
  const c=copy[language];
  const {status,loading,refresh,save}=ollama;
  const [error,setError]=useState("");
  const run=(enabled:boolean,platform:Provider)=>{setError("");void save(enabled,platform).catch(e=>setError(e instanceof Error?e.message:String(e)))};
  const state=status.running?`${c.running} · ${c.models(status.models.length)}`:c.down;
  return <div className="provider-card" data-testid="ollama-provider-card">
    <details className="provider-details"><summary className="provider-summary">
      <span className="provider-mark" aria-hidden="true"><svg viewBox="0 0 24 24" width="22" height="22"><circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" strokeWidth="2"/><circle cx="9" cy="10" r="1.2" fill="currentColor"/><circle cx="15" cy="10" r="1.2" fill="currentColor"/><path d="M8.5 14.5q3.5 3 7 0" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round"/></svg></span>
      <span className="provider-identity"><strong>{c.name}</strong><small>{status.enabled?c.on:c.off} · {state}</small></span>
    </summary>
    <div className="provider-config">
      <p>{c.intro}</p>
      <label className="ollama-platform">{c.platform}<select value={status.platform} onChange={e=>run(status.enabled,e.target.value as Provider)}>{OLLAMA_PLATFORMS.map(id=><option key={id} value={id}>{platformName(id)}</option>)}</select></label>
      <OllamaWarning language={language}/>
      <p>{c.needs}</p>
      {!status.running&&<p role="alert" className="provider-error">{ollamaErrorText(status.error,language)??status.error}</p>}
      <div className="provider-config-heading"><div><strong>{c.installed}</strong></div><button type="button" className="alt compact" disabled={loading} onClick={()=>void refresh()}>{loading?c.checking:c.refresh}</button></div>
      {status.models.length>0&&<ul className="ollama-models" aria-label={c.installed}>{status.models.map(m=><li key={m.id}>{m.label}</li>)}</ul>}
      {error&&<p role="alert" className="provider-error">{error}</p>}
    </div></details>
    <label className="provider-switch"><input type="checkbox" role="switch" checked={status.enabled} aria-label={c.switchLabel} onChange={e=>run(e.target.checked,status.platform)}/><span aria-hidden="true"/></label>
  </div>;
}
