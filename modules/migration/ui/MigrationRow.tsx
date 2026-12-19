import React,{useState} from "react";
import styles from "./Migration.module.css";
import type {MigrationCopy} from "./copy";
import {needsAttention} from "./logic";
import type {MigrationItem} from "./types";

/** One change: checkbox, full text on demand, evidence, problems and detector flags (text marks, not color only). */
export function MigrationRow({item,checked,disabled,onToggle,c,confirmed,onConfirm}:{item:MigrationItem;checked:boolean;disabled:boolean;onToggle:()=>void;c:MigrationCopy;confirmed:boolean;onConfirm:()=>void}){
  const [open,setOpen]=useState(needsAttention(item));
  const id=`mig-row-${item.id.replace(/[^a-z0-9]/gi,"-")}`;
  const blocked=item.problems.length>0;
  return <li className={styles.row}>
    <div className={styles.rowHead}>
      <label>
        {item.selectable?<input type="checkbox" checked={checked} disabled={disabled||blocked} onChange={onToggle} aria-describedby={`${id}-info`}/>:<span aria-hidden="true">•</span>}
        <span id={`${id}-info`}>{item.title}</span>
      </label>
      <span className={styles.tag}>{c.actions[item.action]??item.action}</span>
    </div>
    {item.problems.map(p=><p key={p} className={styles.problem} role="alert"><span aria-hidden="true">⛔ </span>{c.problemsTitle}: {c.problem[p]??p}</p>)}
    {item.inferred&&<p className={styles.flag}><span aria-hidden="true">⚠ </span>{c.inferred}</p>}
    {item.flags.length>0&&<p className={styles.flag}><span aria-hidden="true">⚠ </span>{c.flagsTitle}: {item.flags.map(f=>c.flag[f]??f).join(", ")}</p>}
    {checked&&item.flags.length>0&&<label className={styles.confirm}><input type="checkbox" checked={confirmed} disabled={disabled} onChange={onConfirm}/> {c.confirmFlag}</label>}
    {(item.text||item.before)&&<details open={open} onToggle={e=>setOpen((e.target as HTMLDetailsElement).open)}>
      <summary>{c.showText}</summary>
      {item.before&&<><b>{c.before}</b><pre className={styles.text} tabIndex={0}>{item.before}</pre></>}
      {item.text&&<><b>{item.before?c.after:""}</b><pre className={styles.text} tabIndex={0}>{item.text}</pre></>}
    </details>}
    {item.evidence.length>0&&<p className={styles.evidence}>{c.evidence}: {item.evidence.map(e=>`${e.ref} “${e.quote}”`).join(" · ")}</p>}
  </li>;
}
