import React,{useMemo,useState} from "react";
import styles from "./Migration.module.css";
import type {MigrationCopy} from "./copy";
import {applyBlockers,defaultSelection,groupBySection,readiness as predict,selectedCount,toggle} from "./logic";
import {MigrationActions} from "./MigrationActions";
import {MigrationSection} from "./MigrationSection";
import {MigrationSummary} from "./MigrationSummary";
import {MigrationWarnings} from "./MigrationWarnings";
import type {MigrationPreview} from "./types";

/** One migration, one card: summary, sections, warnings, actions. Selection is local; the engine plan is the only authority. */
export function MigrationCard({preview,busy,onDismiss,c}:{preview:MigrationPreview;busy:boolean;onDismiss:()=>void;c:MigrationCopy}){
  const {plan}=preview;
  const [selected,setSelected]=useState<string[]>(()=>defaultSelection(plan));
  const readiness=useMemo(()=>predict(plan,selected),[plan,selected]);
  const total=plan.items.filter(i=>i.selectable).length;
  return <li className={styles.card} aria-label={plan.source.label||plan.departmentName}>
    <MigrationSummary plan={plan} readiness={readiness} tokenName={preview.tokenName} c={c} selected={selectedCount(plan,selected)} total={total}/>
    <div className={styles.body}>
      {groupBySection(plan).map(g=><MigrationSection key={g.section} section={g.section} items={g.items} selected={selected} disabled={busy} onToggle={id=>setSelected(s=>toggle(plan,s,id))} c={c}/>)}
      <MigrationWarnings plan={plan} c={c}/>
    </div>
    <MigrationActions count={selectedCount(plan,selected)} blockers={applyBlockers(plan,selected)} busy={busy} onDismiss={onDismiss} c={c}/>
  </li>;
}
