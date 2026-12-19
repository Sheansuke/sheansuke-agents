import React,{useMemo,useState} from "react";
import styles from "./Migration.module.css";
import type {MigrationCopy} from "./copy";
import {applyBlockers,defaultSelection,groupBySection,needsConfirmation,readiness as predict,selectedCount,toggle} from "./logic";
import {MigrationActions} from "./MigrationActions";
import {MigrationSection} from "./MigrationSection";
import {MigrationSummary} from "./MigrationSummary";
import {MigrationWarnings} from "./MigrationWarnings";
import {MigrationResult} from "./MigrationResult";
import type {MigrationPreview} from "./types";

export type ApplyRequest={selected:string[];confirmed:string[];acceptIncomplete:boolean};

/** One migration, one card: summary, sections, warnings, actions. Selection is local; the engine plan is the only authority. */
export function MigrationCard({preview,busy,applying,error,onApply,onDismiss,onDiscard,c}:{preview:MigrationPreview;busy:boolean;applying:boolean;error:string;onApply:(r:ApplyRequest)=>void;onDismiss:()=>void;onDiscard:()=>void;c:MigrationCopy}){
  const {plan}=preview;
  const [selected,setSelected]=useState<string[]>(()=>defaultSelection(plan));
  const [confirmed,setConfirmed]=useState<string[]>([]);
  const [acceptIncomplete,setAcceptIncomplete]=useState(false);
  const readiness=useMemo(()=>predict(plan,selected),[plan,selected]);
  if(preview.status&&preview.status!=="pending")return <MigrationResult preview={preview} busy={busy} onClose={onDismiss} c={c}/>;
  const total=plan.items.filter(i=>i.selectable).length;
  const flagged=needsConfirmation(plan,selected);
  const toggleConfirm=(id:string)=>setConfirmed(s=>s.includes(id)?s.filter(x=>x!==id):[...s,id]);
  return <li className={styles.card} aria-label={plan.source.label||plan.departmentName}>
    <MigrationSummary plan={plan} readiness={readiness} tokenName={preview.tokenName} c={c} selected={selectedCount(plan,selected)} total={total}/>
    <div className={styles.body}>
      {groupBySection(plan).map(g=><MigrationSection key={g.section} section={g.section} items={g.items} selected={selected} disabled={busy} onToggle={id=>setSelected(s=>toggle(plan,s,id))} c={c}
        confirmed={confirmed} onConfirm={toggleConfirm}/>)}
      <MigrationWarnings plan={plan} c={c}/>
      {readiness.verdict==="incomplete"&&<label className={styles.confirm}><input type="checkbox" checked={acceptIncomplete} disabled={busy} onChange={e=>setAcceptIncomplete(e.target.checked)}/> {c.acceptIncomplete}</label>}
    </div>
    <MigrationActions count={selectedCount(plan,selected)} blockers={applyBlockers(plan,selected,confirmed.filter(id=>flagged.some(f=>f.id===id)),acceptIncomplete)} busy={busy} applying={applying} error={error}
      onApply={()=>onApply({selected,confirmed:confirmed.filter(id=>flagged.some(f=>f.id===id)),acceptIncomplete})} onDismiss={onDismiss} onDiscard={preview.createdDepartment?onDiscard:undefined} c={c}/>
  </li>;
}
