import {useCallback,useEffect,useId,useState} from "react";
import type {Language,Provider} from "../../../web/types";
import * as transport from "../../../web/transport";
import {lastOllamaModel,nextOllamaModel} from "./model";

/** Platforms (CLIs) that can run a local Ollama model. Same list as the engine (`ollama::PLATFORMS`). */
export const OLLAMA_PLATFORMS:readonly Provider[]=["claude","codex"];
const platformNames:Record<string,string>={claude:"Claude Code",codex:"Codex CLI"};

const copy={
  es:{platform:"Plataforma",
    warning:"La calidad depende del modelo local que uses. Los modelos pequeños fallan más con herramientas y archivos.",
    needs:"Necesitas Ollama y el CLI de la plataforma instalados. Se usa el modelo local, sin iniciar sesión; el equipo del modelo hace el trabajo, no la nube.",
    model:"Modelo local",loading:"Buscando tus modelos de Ollama…",refresh:"Actualizar",refreshing:"Actualizando…",
    modelHint:"El agente empieza con este modelo. Puedes cambiarlo después en el menú del agente o con @ en el chat.",
    notRunningHere:"Ollama no responde. Ábrelo y pulsa Actualizar para ver tus modelos.",noneHere:"Ollama no tiene modelos instalados. Descarga uno con `ollama pull` y pulsa Actualizar.",
    otherError:"No se pudo leer la lista de modelos de Ollama. Pulsa Actualizar para reintentar.",needModel:"Elige un modelo para crear el agente.",
    noToolsModel:"Este modelo no admite herramientas: el agente no podrá usar archivos ni herramientas con él. Elige otro con soporte de herramientas.",
    notRunning:"El servidor de Ollama configurado no responde. Inicia el servidor y actualiza para consultar los modelos. Esta comprobación no indica si Ollama está instalado.",none:"Ollama no tiene modelos instalados. Descarga uno con `ollama pull`.",
    noTools:"Si un modelo no admite herramientas, el agente no podrá usar archivos y se avisará al enviar el mensaje."},
  en:{platform:"Platform",
    warning:"Quality depends on the local model you use. Small models fail more often with tools and files.",
    needs:"You need Ollama and the platform's CLI installed. The local model is used with no sign-in; your computer does the work, not the cloud.",
    model:"Local model",loading:"Looking for your Ollama models…",refresh:"Refresh",refreshing:"Refreshing…",
    modelHint:"The agent starts with this model. You can change it later in the agent's menu or with @ in the chat.",
    notRunningHere:"Ollama is not responding. Start it and press Refresh to see your models.",noneHere:"Ollama has no models installed. Download one with `ollama pull` and press Refresh.",
    otherError:"Could not read Ollama's model list. Press Refresh to try again.",needModel:"Pick a model to create the agent.",
    noToolsModel:"This model does not support tools: the agent could not use files or tools with it. Pick another one with tool support.",
    notRunning:"The configured Ollama server is not responding. Start the server and refresh to check for models. This check does not tell whether Ollama is installed.",none:"Ollama has no models installed. Download one with `ollama pull`.",
    noTools:"If a model does not support tools, the agent cannot use files and you will be told when you send the message."},
};
export const platformName=(platform:string)=>platformNames[platform]??platform;

/** Message for an error code of the engine's Ollama checks (`ollama.notRunning`, `ollama.noTools`…), or null for an unknown one. */
export function ollamaErrorText(code:string|null|undefined,language:Language):string|null{
  const c=copy[language];
  if(!code)return null;
  if(code==="ollama.notRunning")return c.notRunning;
  if(code==="ollama.noModels")return c.none;
  return null;
}

/** Installed local models for the form: the same engine list the Providers card shows (desktop command or `/api/ollama/models` in
 * web mode). Stale answers are dropped, so a slow earlier refresh never overwrites a newer one. */
export function useLocalModels(){
  const [state,setState]=useState<{loading:boolean;models:string[];error:string|null}>({loading:true,models:[],error:null});
  const [seq,setSeq]=useState(0);
  const refresh=useCallback(()=>{setSeq(n=>n+1)},[]);
  useEffect(()=>{
    let alive=true;
    setState(s=>({...s,loading:true}));
    transport.ollamaModels()
      .then(r=>{if(alive)setState({loading:false,models:r.error?[]:r.models.map(m=>m.id),error:r.error})})
      .catch(()=>{if(alive)setState({loading:false,models:[],error:"ollama.notRunning"})});
    return()=>{alive=false};
  },[seq]);
  return {...state,refresh};
}

/** Platform and model selectors, and the notes shown when a new agent runs a local Ollama model. `model` is "" until one is
 * available; the parent keeps Create disabled while it is empty. */
export function OllamaChoice({language,platform,onPlatform,model,onModel,disabled}:{language:Language;platform:Provider;onPlatform:(platform:Provider)=>void;model:string;onModel:(model:string)=>void;disabled?:boolean}){
  const c=copy[language];
  const id=useId();
  const list=useLocalModels();
  // Keep the choice valid: preselect the last used model, and replace one that is no longer installed.
  useEffect(()=>{if(!list.loading)onModel(nextOllamaModel(model,list.models,lastOllamaModel()))},[list.loading,list.models]);
  const [tools,setTools]=useState<boolean|null>(null);
  useEffect(()=>{
    setTools(null);
    if(!model)return;
    let alive=true;
    transport.ollamaModelTools(model).then(r=>{if(alive)setTools(r.tools)}).catch(()=>{});
    return()=>{alive=false};
  },[model]);
  const down=!list.loading&&list.error!==null;
  const none=!list.loading&&!down&&list.models.length===0;
  const problem=down?(list.error==="ollama.notRunning"?c.notRunningHere:c.otherError):none?c.noneHere:"";
  return <div className="ollama-choice" data-testid="ollama-choice">
    <label className="ollama-platform">{c.platform}<select value={platform} disabled={disabled} onChange={e=>onPlatform(e.target.value as Provider)}>{OLLAMA_PLATFORMS.map(p=><option key={p} value={p}>{platformName(p)}</option>)}</select></label>
    <div className="ollama-model" data-testid="ollama-model">
      <label htmlFor={`${id}-model`}>{c.model}</label>
      <span className="ollama-model-row">
        <select id={`${id}-model`} value={model} disabled={disabled||list.loading||list.models.length===0} aria-describedby={`${id}-model-note`} onChange={e=>onModel(e.target.value)}>
          {list.models.length===0&&<option value="">{list.loading?c.loading:"—"}</option>}
          {list.models.map(m=><option key={m} value={m}>{m}</option>)}
        </select>
        <button type="button" className="alt compact" disabled={disabled||list.loading} onClick={list.refresh}>{list.loading?c.refreshing:c.refresh}</button>
      </span>
      <small id={`${id}-model-note`} role={problem?"alert":undefined} className={problem?"error":undefined}>{problem||(list.loading?c.loading:c.modelHint)}</small>
      {!problem&&!list.loading&&!model&&<small className="error">{c.needModel}</small>}
      {tools===false&&<small className="ollama-warning" role="alert"><strong>{c.noToolsModel}</strong></small>}
    </div>
    <small className="ollama-warning" role="note"><strong>{c.warning}</strong></small>
    <small>{c.needs}</small>
  </div>;
}

/** The short warning alone, for the agent's menu and the model picker. */
export function OllamaWarning({language}:{language:Language}){return <small className="ollama-warning" role="note">{copy[language].warning}</small>}
