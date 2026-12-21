import React,{useState} from "react";
import type {Language} from "../../../web/types";
import {simulationAvailable} from "../../../web/simulation";
import type {InboundMode,InboundToken} from "./types";
import styles from "./TokenBacklog.module.css";

/** What one token may do with the backlog and the queue (engine: modules/inbound-mcp/backlog.rs). Off by default. A higher level includes the lower ones. */
export type BacklogLevel="none"|"read"|"edit"|"queue";
export type BacklogAccess={level:BacklogLevel;mode:InboundMode;language:Language};
const copy={
  es:{
    summary:"Backlog y cola",badge:{none:"sin backlog",read:"lee el backlog",edit:"edita el backlog",queue:"encola"} as Record<BacklogLevel,string>,
    legend:"Qué puede hacer con el backlog y la cola",
    none:"Nada",noneHint:"No ve ninguna herramienta del backlog.",
    read:"Leer",readHint:"Ver los borradores y el estado de la cola (list_backlog, get_queue_status).",
    edit:"Leer y editar borradores",editHint:"Crear y editar borradores. Un borrador solo guarda datos: no inicia nada ni gasta cuota.",
    queue:"Leer, editar y encolar",queueHint:"Enviar borradores a la cola y retirar los que aún esperan. La cola los ejecuta de uno en uno con el coordinador del departamento.",
    warn:"Atención: una llave con «encolar» puede hacer que el departamento empiece trabajo sin que tú pulses nada. Aun así, el plan sigue esperando TU aprobación, los permisos de archivos y comandos se piden como siempre y la cola se pausa ante cualquier fallo.",
    modeLabel:"Las tareas que encole esta llave se ejecutan",simulated:"Simuladas (sin gastar tu cuota)",live:"Reales (usan tu cuota de Claude/Codex)",
    save:"Guardar acceso",
  },
  en:{
    summary:"Backlog and queue",badge:{none:"no backlog",read:"reads the backlog",edit:"edits the backlog",queue:"can queue"} as Record<BacklogLevel,string>,
    legend:"What it may do with the backlog and the queue",
    none:"Nothing",noneHint:"It sees no backlog tools.",
    read:"Read",readHint:"See the drafts and the queue's state (list_backlog, get_queue_status).",
    edit:"Read and edit drafts",editHint:"Create and edit drafts. A draft only stores data: it starts nothing and spends no quota.",
    queue:"Read, edit and queue",queueHint:"Send drafts to the queue and take out the ones still waiting. The queue runs them one at a time through the department's coordinator.",
    warn:"Heads up: a token with “queue” can make the department start work without you pressing anything. The plan still waits for YOUR approval, file and command permissions are asked as always, and the queue pauses on any failure.",
    modeLabel:"Tasks this token queues run",simulated:"Simulated (no quota used)",live:"Live (uses your Claude/Codex quota)",
    save:"Save access",
  },
};
export const backlogBadge=(language:Language,access:BacklogAccess|undefined)=>copy[language].badge[access?.level??"none"];

export function TokenBacklog({token,access,language,busy,onSet}:{token:InboundToken;access:BacklogAccess|undefined;language:Language;busy:boolean;onSet:(level:BacklogLevel,mode:InboundMode)=>void}){
  const c=copy[language];
  const current:BacklogAccess=access??{level:"none",mode:"simulated",language};
  const [level,setLevel]=useState<BacklogLevel>(current.level);
  const [mode,setMode]=useState<InboundMode>(current.mode);
  const id=`ib-backlog-${token.id}`;
  const changed=level!==current.level||(level==="queue"&&mode!==current.mode);
  return <details className="ib-examples"><summary>{c.summary} · {c.badge[current.level]}</summary>
    <div className={styles.box}>
      <fieldset className={styles.levels}><legend>{c.legend}</legend>
        {(["none","read","edit","queue"] as const).map(v=><label key={v} className={styles.level}><input type="radio" name={`${id}-level`} value={v} checked={level===v} disabled={busy} onChange={()=>setLevel(v)}/><span>{c[v]}</span><small>{c[`${v}Hint` as const]}</small></label>)}
      </fieldset>
      {level==="queue"&&<>
        <p className={styles.warn} role="note">⚠ {c.warn}</p>
        {simulationAvailable?<div className={styles.pick}><label htmlFor={`${id}-mode`}>{c.modeLabel}</label><select id={`${id}-mode`} value={mode} disabled={busy} onChange={e=>setMode(e.target.value as InboundMode)}><option value="simulated">{c.simulated}</option><option value="live">{c.live}</option></select></div>:<small>{c.modeLabel}: {c.live}</small>}
      </>}
      <div className={styles.actions}><button type="button" className="compact" disabled={busy||!changed} onClick={()=>onSet(level,simulationAvailable?mode:"live")}>{c.save}</button></div>
    </div>
  </details>;
}
