/** Model choice rules of the add-agent forms. Pure, so they are tested without React or Ollama. */
export const LAST_MODEL_KEY="ollama-last-model";

/** Embedding models cannot chat; they are only picked when nothing else is installed. */
const isEmbedding=(id:string)=>/embed/i.test(id);

/** The model a new local agent starts with: the one last used when it is still installed, else the first model that can chat
 * (Ollama lists them most recently modified first), else the first one. "" when nothing is installed. */
export function pickOllamaModel(ids:readonly string[],remembered?:string|null):string{
  if(remembered&&ids.includes(remembered))return remembered;
  return ids.find(id=>!isEmbedding(id))??ids[0]??"";
}

export function lastOllamaModel():string|null{try{return localStorage.getItem(LAST_MODEL_KEY)}catch{return null}}
export function rememberOllamaModel(model:string){try{if(model)localStorage.setItem(LAST_MODEL_KEY,model)}catch{/* Remembering is a convenience; storage may be unavailable. */}}

/** Whether the model currently shown should be kept after the list changed (it is still installed) or replaced by a pick. */
export function nextOllamaModel(current:string,ids:readonly string[],remembered?:string|null):string{
  return current&&ids.includes(current)?current:pickOllamaModel(ids,remembered);
}

/** What the add-agent forms send to create an agent. A local-model agent keeps its platform as `provider` and carries the
 * `ollama` runtime and its model; sending only the provider would create a plain Claude/Codex agent (that needs the
 * provider enabled and lists the provider's models). */
export type NewAgentDraft={provider:string;runtime?:"ollama";model?:string};
export function newAgentDraft(f:{local:boolean;ollamaEnabled?:boolean;provider:string;platform:string;model:string}):NewAgentDraft{
  return f.local&&f.ollamaEnabled?{provider:f.platform,runtime:"ollama",model:f.model||undefined}:{provider:f.provider};
}
/** The form cannot create a local agent until a model is picked. */
export const canCreateLocal=(f:{local:boolean;ollamaEnabled?:boolean;model:string})=>!(f.local&&f.ollamaEnabled)||!!f.model;
