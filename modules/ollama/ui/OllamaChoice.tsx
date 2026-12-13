import type {Language,Provider} from "../../../web/types";

/** Platforms (CLIs) that can run a local Ollama model. Same list as the engine (`ollama::PLATFORMS`). */
export const OLLAMA_PLATFORMS:readonly Provider[]=["claude","codex"];
const platformNames:Record<string,string>={claude:"Claude Code",codex:"Codex CLI"};

const copy={
  es:{platform:"Plataforma",
    warning:"La calidad depende del modelo local que uses. Los modelos pequeños fallan más con herramientas y archivos.",
    needs:"Necesitas Ollama y el CLI de la plataforma instalados. Se usa el modelo local, sin iniciar sesión; el equipo del modelo hace el trabajo, no la nube.",
    pickModel:"Elige el modelo local en el menú del agente (escritorio) o con @ en el chat.",
    notRunning:"No encuentro Ollama. Instálalo y ábrelo para ver tus modelos.",none:"Ollama no tiene modelos instalados. Descarga uno con `ollama pull`.",
    noTools:"Si un modelo no admite herramientas, el agente no podrá usar archivos y se avisará al enviar el mensaje."},
  en:{platform:"Platform",
    warning:"Quality depends on the local model you use. Small models fail more often with tools and files.",
    needs:"You need Ollama and the platform's CLI installed. The local model is used with no sign-in; your computer does the work, not the cloud.",
    pickModel:"Pick the local model in the agent's menu (desktop) or with @ in the chat.",
    notRunning:"I can't find Ollama. Install it and start it to see your models.",none:"Ollama has no models installed. Download one with `ollama pull`.",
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

/** Platform selector and the notes shown when a new agent runs a local Ollama model. */
export function OllamaChoice({language,platform,onPlatform,disabled}:{language:Language;platform:Provider;onPlatform:(platform:Provider)=>void;disabled?:boolean}){
  const c=copy[language];
  return <div className="ollama-choice" data-testid="ollama-choice">
    <label className="ollama-platform">{c.platform}<select value={platform} disabled={disabled} onChange={e=>onPlatform(e.target.value as Provider)}>{OLLAMA_PLATFORMS.map(id=><option key={id} value={id}>{platformName(id)}</option>)}</select></label>
    <small className="ollama-warning" role="note"><strong>{c.warning}</strong></small>
    <small>{c.needs}</small>
    <small>{c.pickModel}</small>
  </div>;
}

/** The short warning alone, for the agent's menu and the model picker. */
export function OllamaWarning({language}:{language:Language}){return <small className="ollama-warning" role="note">{copy[language].warning}</small>}
