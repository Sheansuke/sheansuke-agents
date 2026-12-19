import React from "react";
import type {Language} from "../../../web/types";
import {reviewEvidence} from "./logic";
import type {TaskDetail} from "./types";
import {TaskEvidence} from "./TaskEvidence";
import styles from "./TaskReview.module.css";

/** A guide to the evidence already in the task, with links to its original records. */
export function TaskReview({detail,language}:{detail:TaskDetail;language:Language}){
  const es=language==="es";
  const e=reviewEvidence(detail.steps,detail.files);
  if(!detail.task.flowId||!["done","paused","stopped"].includes(detail.task.status))return null;
  return <section className={styles.review} aria-labelledby="tk-review">
    <h3 id="tk-review">{es?"Resumen para revisar":"Review summary"}</h3>
    <ul className={styles.list}>
      <li><a href="#tk-steps">{es?"Pasos registrados":"Recorded steps"}</a> · {es?`${e.done} terminados, ${e.failed} fallidos, ${e.skipped} omitidos o detenidos, ${e.remaining} pendientes`:`${e.done} done, ${e.failed} failed, ${e.skipped} skipped or stopped, ${e.remaining} remaining`}</li>
      {detail.files.length>0?<li><a href="#tk-files">{es?"Cambios de archivos":"File changes"}</a> · {es?`${e.fileActions} operaciones vigentes, ${e.undone} deshechas`:`${e.fileActions} current operations, ${e.undone} undone`}</li>:<li>{es?"Sin cambios de archivos registrados.":"No file changes recorded."}</li>}
    </ul>
    <TaskEvidence key={detail.task.departmentId+":"+detail.task.flowId} departmentId={detail.task.departmentId} flowId={detail.task.flowId} files={detail.files} language={language}/>
    <p className={styles.note}>{es?"Las pruebas mencionadas por un agente no se verifican automáticamente.":"Tests mentioned by an agent are not automatically verified."}</p>
    {detail.task.mode==="simulated"&&<p className={styles.note}>{es?"Ejecución simulada.":"Simulated execution."}</p>}
  </section>;
}
