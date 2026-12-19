import React from "react";
import styles from "./Migration.module.css";
import type {MigrationCopy} from "./copy";
import type {MigrationPlan,MigrationReadiness} from "./types";

/** Header: where it came from, what department it targets, and the readiness verdict for what is ticked. Never calls an incomplete migration operational. */
export function MigrationSummary({plan,readiness,tokenName,c,selected,total}:{plan:MigrationPlan;readiness:MigrationReadiness;tokenName:string;c:MigrationCopy;selected:number;total:number}){
  const v=readiness.verdict;
  const tone=v==="operational"?styles.ok:v==="blocked"||v==="incomplete"?styles.bad:styles.warn;
  const mark=v==="operational"?"✓":v==="blocked"?"⛔":v==="incomplete"?"⚠":"✋";
  return <div className={styles.head}>
    <h4>{plan.source.label||plan.departmentName}</h4>
    <span className={styles.meta}>{c.from}: “{tokenName}”{plan.source.tool?` · ${plan.source.tool}`:""} · {c.selected(selected,total)}</span>
    {plan.objective&&<span className={styles.meta}>{plan.objective}</span>}
    <p className={styles.notice} role="note">{plan.willCreateDepartment?c.createsDept(plan.departmentName):c.existingDept(plan.departmentName)}</p>
    <div className={styles.verdict} role="status">
      <span className={`${styles.badge} ${tone}`}><span aria-hidden="true">{mark}</span>{c.verdict[v]}</span>
      <span className={styles.meta}>{c.verdictHelp[v]}</span>
    </div>
    {readiness.missing.length>0&&<ul className={styles.missing}>{readiness.missing.map(m=><li key={m}>{c.missing[m]??m}</li>)}</ul>}
  </div>;
}
