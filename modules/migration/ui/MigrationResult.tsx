import React from "react";
import styles from "./Migration.module.css";
import type {MigrationCopy} from "./copy";
import type {MigrationPreview} from "./types";

/** An Apply that started: still waiting for the user's decision after an interruption, or saved. Saved is never presented as "working". */
export function MigrationResult({preview,busy,onClose,c}:{preview:MigrationPreview;busy:boolean;onClose:()=>void;c:MigrationCopy}){
  const label=preview.plan.source.label||preview.departmentName;
  if(preview.status==="applying")return <li className={styles.card} aria-label={label}>
    <div className={styles.head}><h4>{label}</h4><p className={styles.notice} role="status"><span aria-hidden="true">⚠ </span><b>{c.inProgressTitle}.</b> {preview.interrupted?c.interruptedNote:c.applying}</p></div>
  </li>;
  const r=preview.result;
  return <li className={styles.card} aria-label={label}>
    <div className={styles.head}>
      <h4>{label}</h4>
      <p className={styles.notice} role="status"><span aria-hidden="true">✓ </span><b>{c.savedTitle}.</b> {preview.createdDepartment&&c.createdDept} {c.savedNote}</p>
      {r&&<div className={styles.verdict}><span className={`${styles.badge} ${r.readiness.verdict==="operational"?styles.ok:styles.warn}`}>{c.verdict[r.readiness.verdict]}</span><span className={styles.meta}>{c.verdictHelp[r.readiness.verdict]}</span></div>}
      {r&&r.manual.length>0&&<><b>{c.pendingManual}</b><ul className={styles.items}>{r.manual.map((m,i)=><li key={i}><span aria-hidden="true">✋ </span>{[m.agentRef,m.kind].filter(Boolean).join(" · ")}: {m.note}</li>)}</ul></>}
      {r&&r.gaps.length>0&&<><b>{c.gaps}</b><ul className={styles.items}>{r.gaps.map((g,i)=><li key={i}>{g.about}: {g.what}</li>)}</ul></>}
    </div>
    <div className={styles.footer}><button type="button" disabled={busy} onClick={onClose}>{c.close}</button></div>
  </li>;
}
