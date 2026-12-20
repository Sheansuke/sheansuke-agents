import React from "react";
import type {Language} from "../../../web/types";
import {shortPath} from "../../agent-files";
import type {FileChange,TaskGitContext} from "./types";
import styles from "./TaskDelivery.module.css";

/** Read-only snapshot. File operations are recorded separately by the app's file tools. */
export function TaskDelivery({context,files,language,onChanges}:{context?:TaskGitContext|null;files:FileChange[];language:Language;onChanges:()=>void}){
  const es=language==="es";
  const location=context?.location;
  if(!location)return <section className={styles.card}>
    <h3>{es?"Contexto Git":"Git context"}</h3>
    <p>{es?"No se pudo identificar el checkout al iniciar la tarea.":"The checkout could not be identified when the task started."}</p>
  </section>;
  const current=files.filter(f=>!f.undone);
  const undone=files.length-current.length;
  const fields=[
    [es?"Repositorio":"Repository",location.repoName],
    [es?"Checkout":"Checkout",location.worktreeName??(es?"Principal":"Main checkout")],
    [es?"Rama":"Branch",location.branch??(location.detached?(es?"HEAD separado":"Detached HEAD"):(es?"Sin rama registrada":"No branch recorded"))],
    [es?"HEAD al iniciar":"HEAD at start",location.baseCommit?.slice(0,12)??(es?"Sin commit":"No commit")],
  ];
  return <section className={styles.card} aria-labelledby="task-delivery-title">
    <header><h3 id="task-delivery-title">{es?"Contexto de entrega":"Delivery context"}</h3>
      <p>{es?"Checkout seleccionado al iniciar esta tarea.":"Checkout selected when this task started."}</p></header>
    <dl className={styles.fields}>{fields.map(([label,value])=><div key={label}><dt>{label}</dt><dd><code>{value}</code></dd></div>)}</dl>
    <div className={styles.path}>
      <span>{es?"Ruta del checkout":"Checkout path"}</span>
      <code title={location.worktreePath}>{shortPath(location.worktreePath)}</code>
      <details><summary>{es?"Ver detalles completos":"View full details"}</summary>
        <dl className={styles.fullPaths}>
          {location.baseCommit&&<div><dt>{es?"HEAD completo al iniciar":"Full HEAD at start"}</dt><dd><code>{location.baseCommit}</code></dd></div>}
          <div><dt>{es?"Repositorio":"Repository"}</dt><dd><code>{location.repoRoot}</code></dd></div>
          <div><dt>{es?"Checkout":"Checkout"}</dt><dd><code>{location.worktreePath}</code></dd></div>
        </dl>
      </details>
    </div>
    <div className={styles.footer}>
      <p>{es?`${current.length} operaciones de archivos vigentes`:`${current.length} current file operations`}{undone>0&&(es?` · ${undone} deshechas`:` · ${undone} undone`)}</p>
      {files.length>0&&<button type="button" className="alt compact" onClick={onChanges}>{es?"Ver cambios":"View changes"}</button>}
    </div>
    <p className={styles.note}>{es?"El contexto conserva el estado inicial. Las operaciones registradas no incluyen cambios externos ni prueban que todos los cambios del checkout pertenezcan a esta tarea.":"The context preserves the starting state. Recorded operations exclude external changes and do not establish ownership of every change in the checkout."}</p>
  </section>;
}
