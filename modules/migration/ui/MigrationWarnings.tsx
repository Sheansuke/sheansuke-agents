import React from "react";
import styles from "./Migration.module.css";
import type {MigrationCopy} from "./copy";
import type {MigrationPlan} from "./types";

/** Three separate lists: real blockers (gaps / manual steps marked blocking), manual to-dos and information, and design warnings. */
export function MigrationWarnings({plan,c}:{plan:MigrationPlan;c:MigrationCopy}){
  const gaps=plan.gaps,manual=plan.manual,assumptions=plan.assumptions,design=plan.warnings;
  if(!gaps.length&&!manual.length&&!assumptions.length&&!design.length)return null;
  return <>
    {(gaps.length>0||manual.length>0)&&<details className={styles.section} open={gaps.some(g=>g.severity==="blocking")||manual.some(m=>m.blocking)}>
      <summary>{c.gaps} / {c.manual}<span className={styles.count}>{gaps.length+manual.length}</span></summary>
      <ul className={styles.items}>
        {gaps.map((g,i)=><li key={`g${i}`}><b>{g.severity==="blocking"?<><span aria-hidden="true">⛔ </span>{c.blocking}</>:<><span aria-hidden="true">ℹ </span>{c.info}</>}</b> · {g.about}: {g.what}</li>)}
        {manual.map((m,i)=><li key={`m${i}`}><b>{m.blocking?<><span aria-hidden="true">⛔ </span>{c.blocking}</>:<><span aria-hidden="true">✋ </span>{c.manual}</>}</b> · {[m.agentRef,m.kind].filter(Boolean).join(" · ")}: {m.note}</li>)}
      </ul>
    </details>}
    {assumptions.length>0&&<details className={styles.section}>
      <summary>{c.assumptions}<span className={styles.count}>{assumptions.length}</span></summary>
      <ul className={styles.items}>{assumptions.map((a,i)=><li key={i}>{a.about}: {a.what}</li>)}</ul>
    </details>}
    {design.length>0&&<details className={styles.section}>
      <summary>{c.design}<span className={styles.count}>{design.length}</span></summary>
      <ul className={styles.items}>{design.map((w,i)=><li key={i}><span aria-hidden="true">⚠ </span>{c.warning[w.code]??w.code}{w.args.length>0&&` (${w.args.join(", ")})`}</li>)}</ul>
    </details>}
  </>;
}
