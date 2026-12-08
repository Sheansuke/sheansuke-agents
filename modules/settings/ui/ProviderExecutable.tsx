import React,{useEffect,useState} from "react";
import type {Language} from "../../../web/types";
import {updateProviderSettings,type ProviderSettings} from "../../../web/transport";

/** Codex/Claude/Antigravity (agy): optional full path of the program, for when the app does not find it by itself (typically a
 *  macOS/Linux app opened from Finder or a menu, which does not get the terminal's PATH). Empty = search. */
export function ProviderExecutable({provider,language,onSaved}:{provider:ProviderSettings;language:Language;onSaved:(settings:ProviderSettings)=>void}){
  const es=language==="es";
  const saved=provider.executable??"";
  const [value,setValue]=useState(saved);
  const [problem,setProblem]=useState("");
  const [busy,setBusy]=useState(false);
  useEffect(()=>setValue(saved),[saved]);
  const name=provider.id==="claude"?"claude":provider.id==="antigravity"?"agy":"codex";
  async function save(path:string){
    const next={...provider,executable:path.trim()};
    setBusy(true);
    try{await updateProviderSettings(next);setProblem("");onSaved(next)}
    catch(e){
      const text=String(e instanceof Error?e.message:e);
      setProblem(/executableInvalid|Invalid provider/.test(text)?(es?"Ruta no válida: escribe la ruta completa de un archivo que exista (o déjalo vacío).":"Invalid path: enter the full path of an existing file (or leave it empty)."):text);
    }
    finally{setBusy(false)}
  }
  return <div className="provider-executable">
    <label htmlFor={`exec-${provider.id}`}><strong>{es?"Ruta del programa (opcional)":"Program path (optional)"}</strong></label>
    <p>{es?<>Déjalo vacío para que la app busque <code>{name}</code> sola. Úsalo si dice que no lo encuentra: en una terminal ejecuta <code>{`which ${name}`}</code> (macOS/Linux) o <code>{`where ${name}`}</code> (Windows) y pega aquí la ruta.</>:<>Leave it empty and the app finds <code>{name}</code> by itself. Use it if the app says it can't find it: run <code>{`which ${name}`}</code> (macOS/Linux) or <code>{`where ${name}`}</code> (Windows) in a terminal and paste the path here.</>}</p>
    <div className="provider-executable-row">
      <input id={`exec-${provider.id}`} type="text" spellCheck={false} value={value} placeholder={es?"Automático":"Automatic"} maxLength={1024}
        onChange={e=>setValue(e.target.value)} onKeyDown={e=>{if(e.key==="Enter"){e.preventDefault();void save(value)}}}/>
      <button type="button" className="alt compact" disabled={busy||value.trim()===saved} onClick={()=>void save(value)}>{es?"Guardar":"Save"}</button>
      {saved&&<button type="button" className="alt compact" disabled={busy} onClick={()=>void save("")}>{es?"Quitar":"Clear"}</button>}
    </div>
    {problem&&<p role="alert" className="provider-error">{problem}</p>}
  </div>;
}
