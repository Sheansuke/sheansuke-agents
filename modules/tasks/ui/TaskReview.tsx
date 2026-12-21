import React from "react";
import type {Language} from "../../../web/types";
import {reviewEvidence} from "./logic";
import type {TaskTab} from "./taskTabNavigation";
import type {TaskDetail} from "./types";
import styles from "./TaskReview.module.css";

/** Whether the task has reached a point where its recorded evidence can be reviewed. */
export const reviewable=(detail:TaskDetail)=>!!detail.task.flowId&&["done","paused","stopped"].includes(detail.task.status);

/** The summary of the evidence already in the task, with a way to the tab that holds each original record. */
export function TaskReview({detail,language,onOpenTab}:{detail:TaskDetail;language:Language;onOpenTab:(tab:TaskTab)=>void}){
  const es=language==="es";
  const e=reviewEvidence(detail.steps,detail.files);
  if(!reviewable(detail))return null;
  return <section className={styles.review} aria-labelledby="tk-review">
    <h3 id="tk-review">{es?"Resumen para revisar":"Review summary"}</h3>
    <ul className={styles.list}>
      <li><button type="button" className={styles.link} onClick={()=>onOpenTab("execution")}>{es?"Pasos registrados":"Recorded steps"}</button><strong>{e.done} / {detail.steps.length}</strong>{es?`${e.done} terminados, ${e.failed} fallidos, ${e.skipped} omitidos o detenidos, ${e.remaining} pendientes`:`${e.done} done, ${e.failed} failed, ${e.skipped} skipped or stopped, ${e.remaining} remaining`}</li>
      {detail.files.length>0?<li><button type="button" className={styles.link} onClick={()=>onOpenTab("changes")}>{es?"Cambios de archivos":"File changes"}</button><strong>{e.fileActions}</strong>{es?`${e.fileActions} operaciones vigentes, ${e.undone} deshechas`:`${e.fileActions} current operations, ${e.undone} undone`}</li>:<li>{es?"Sin cambios de archivos registrados.":"No file changes recorded."}</li>}
    </ul>
    <p className={styles.note}>{es?"Las pruebas mencionadas por un agente no se verifican automáticamente.":"Tests mentioned by an agent are not automatically verified."}</p>
    {detail.task.mode==="simulated"&&<p className={styles.note}>{es?"Ejecución simulada.":"Simulated execution."}</p>}
  </section>;
}
