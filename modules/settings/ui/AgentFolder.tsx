import React,{useState} from "react";
import type {DepartmentAgent,Language} from "../../../web/types";
import {openAgentFolder} from "../../../web/transport";

const copy={
  en:{title:"Agent folder",hint:"Its skills and settings live here. The folder is named after the agent's id (it does not change when you rename the agent); agent.json inside it and agents\\_agentes.txt say whose folder each one is.",
    open:"Open folder",openError:"The folder could not be opened.",id:"Id",copyId:"Copy id",copied:"Copied",copyFailed:"Select the id and copy it by hand.",unknown:"Restart the app to see the folder path."},
  es:{title:"Carpeta del agente",hint:"Aquí viven sus skills y ajustes. La carpeta se llama con el id del agente (no cambia al renombrarlo); dentro, agent.json, y en agents\\_agentes.txt, dicen de quién es cada carpeta.",
    open:"Abrir carpeta",openError:"No se pudo abrir la carpeta.",id:"Id",copyId:"Copiar id",copied:"Copiado",copyFailed:"Selecciona el id y cópialo a mano.",unknown:"Reinicia la app para ver la ruta de la carpeta."},
};

/** Where an agent's files are and which id it has, so its folder can be found in the file explorer. */
export function AgentFolder({agent,language,className=""}:{agent:DepartmentAgent;language:Language;className?:string}){
  const c=copy[language];
  const [openError,setOpenError]=useState(false);
  const [copied,setCopied]=useState<""|"ok"|"failed">("");
  async function open(){setOpenError(false);try{await openAgentFolder(agent.id)}catch{setOpenError(true)}}
  async function copyId(){try{await navigator.clipboard.writeText(agent.id);setCopied("ok")}catch{setCopied("failed")}setTimeout(()=>setCopied(""),2500)}
  return <div className={"agent-folder "+className} role="group" aria-label={`${c.title}: ${agent.name}`}>
    <span className="agent-menu-section">{c.title}</span>
    {agent.folder?<code className="agent-folder-path" title={agent.folder}>{agent.folder}</code>:<small>{c.unknown}</small>}
    <small className="agent-folder-hint">{c.hint}</small>
    <span className="agent-folder-id"><small>{c.id}:</small> <code>{agent.id}</code></span>
    <span className="agent-folder-actions">
      <button type="button" className="alt compact" onClick={()=>void open()}>{c.open}</button>
      <button type="button" className="alt compact" onClick={()=>void copyId()}>{copied==="ok"?`✓ ${c.copied}`:c.copyId}</button>
    </span>
    {openError&&<small className="error" role="alert">{c.openError}</small>}
    {copied==="failed"&&<small className="error" role="alert">{c.copyFailed}</small>}
  </div>;
}
