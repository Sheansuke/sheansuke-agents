import React from "react";
import styles from "./Migration.module.css";
import type {MigrationCopy} from "./copy";
import {needsAttention} from "./logic";
import {MigrationRow} from "./MigrationRow";
import type {MigrationItem,MigrationSection as Section} from "./types";

/** A collapsible group of rows. Sections with a problem or detector flag open by themselves. */
export function MigrationSection({section,items,selected,disabled,onToggle,c,confirmed,onConfirm}:{section:Section;items:MigrationItem[];selected:string[];disabled:boolean;onToggle:(id:string)=>void;c:MigrationCopy;confirmed:string[];onConfirm:(id:string)=>void}){
  const ticked=items.filter(i=>i.selectable&&selected.includes(i.id)).length,total=items.filter(i=>i.selectable).length;
  return <details className={styles.section} open={items.some(needsAttention)||section==="department"}>
    <summary>{c.sections[section]??section}<span className={styles.count}>{total>0?`${ticked}/${total}`:items.length}</span></summary>
    <ul className={styles.rows}>{items.map(i=><MigrationRow key={i.id} item={i} checked={selected.includes(i.id)} disabled={disabled} onToggle={()=>onToggle(i.id)} c={c} confirmed={confirmed.includes(i.id)} onConfirm={()=>onConfirm(i.id)}/>)}</ul>
  </details>;
}
