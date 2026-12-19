import React from "react";
import {MAX_CRITERIA,MAX_CRITERION_CHARS,moveCriterion,type CriterionDraft} from "./criteria";
import styles from "./CriteriaEditor.module.css";

export type CriteriaCopy={criteria:string;criteriaCount:(n:number)=>string;criteriaHelp:string;criteriaNone:string;criteriaItem:(n:number)=>string;criteriaAdd:string;
  criteriaUp:(n:number)=>string;criteriaDown:(n:number)=>string;criteriaRemove:(n:number)=>string;criteriaLimit:(n:number)=>string;criteriaActions:(n:number)=>string;criteriaChars:(used:number,max:number)=>string};

/** The acceptance criteria of a draft plan while it is edited: add, reword, remove and reorder. Blank lines are dropped when saving.
 *  Each text has a roomy field; reorder and remove sit together in a labelled group of that criterion. */
export function CriteriaEditor({items,c,onChange}:{items:CriterionDraft[];c:CriteriaCopy;onChange:(items:CriterionDraft[])=>void}){
  const full=items.length>=MAX_CRITERIA;
  const set=(i:number,text:string)=>onChange(items.map((x,j)=>j===i?{...x,text}:x));
  return <fieldset className={styles.editor}>
    <legend>{c.criteriaCount(items.length)}</legend>
    <p className={styles.help}>{c.criteriaHelp}</p>
    {items.length===0&&<p className={styles.help}>{c.criteriaNone}</p>}
    {items.length>0&&<ol className={styles.list}>{items.map((item,i)=><li key={item.id??`new-${i}`} className={styles.row}>
      <span className={styles.number} aria-hidden="true">{i+1}</span>
      <div className={styles.field}>
        <textarea rows={2} value={item.text} maxLength={MAX_CRITERION_CHARS} aria-label={c.criteriaItem(i+1)} onChange={e=>set(i,e.target.value)}/>
        {item.text.length>MAX_CRITERION_CHARS*0.8&&<small className={styles.count}>{c.criteriaChars(item.text.length,MAX_CRITERION_CHARS)}</small>}
      </div>
      <div className={styles.tools} role="group" aria-label={c.criteriaActions(i+1)}>
        <button type="button" className="alt compact icon-only" disabled={i===0} aria-label={c.criteriaUp(i+1)} title={c.criteriaUp(i+1)} onClick={()=>onChange(moveCriterion(items,i,-1))}><span aria-hidden="true">↑</span></button>
        <button type="button" className="alt compact icon-only" disabled={i===items.length-1} aria-label={c.criteriaDown(i+1)} title={c.criteriaDown(i+1)} onClick={()=>onChange(moveCriterion(items,i,1))}><span aria-hidden="true">↓</span></button>
        <button type="button" className="alt compact icon-only" aria-label={c.criteriaRemove(i+1)} title={c.criteriaRemove(i+1)} onClick={()=>onChange(items.filter((_,j)=>j!==i))}><span aria-hidden="true">✕</span></button>
      </div>
    </li>)}</ol>}
    <div className={styles.footer}><button type="button" className="alt compact" disabled={full} onClick={()=>onChange([...items,{text:""}])}>+ {c.criteriaAdd}</button>{full&&<small className={styles.help}>{c.criteriaLimit(MAX_CRITERIA)}</small>}</div>
  </fieldset>;
}
