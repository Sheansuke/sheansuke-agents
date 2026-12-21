import {TabIcon,tabStrip} from "../../../web/SectionTabs";
import React,{useId,useRef} from "react";
import {tabAfterKey} from "./taskTabNavigation";
import styles from "./TaskTabs.module.css";

/** Aligns a panel's content with the drawer's own gutter. */
export function Gutter({children}:{children:React.ReactNode}){return <div className={styles.gutter}>{children}</div>}

export type TabSpec<T extends string>={id:T;label:string;/** Short extra text such as a count; read as part of the tab's name. */badge?:string};

/** Native-pattern tabs (roving tabindex, arrow/Home/End keys). Every panel stays mounted and only the active one is shown,
 *  so what a panel loaded or the user selected in it survives switching tabs and the task's own refreshes. */
export function TaskTabs<T extends string>({tabs,active,onChange,label,panels,focusRef,header}:{tabs:readonly TabSpec<T>[];active:T;onChange:(tab:T)=>void;label:string;panels:Record<T,React.ReactNode>;header:React.ReactNode;
  /** Filled with a function that moves focus to a tab, for a link elsewhere that opens one. */
  focusRef?:React.RefObject<((tab:T)=>void)|null>}){
  const base=useId();
  const refs=useRef(new Map<T,HTMLButtonElement>());
  if(focusRef)focusRef.current=tab=>refs.current.get(tab)?.focus();
  const ids=tabs.map(t=>t.id);
  const move=(event:React.KeyboardEvent)=>{
    const next=tabAfterKey(ids,active,event.key);
    if(!next)return;
    event.preventDefault();onChange(next);refs.current.get(next)?.focus();
  };
  return <div className={styles.tabs}>
    <div className={styles.sticky}>
    {header}
    <div className={styles.list+" "+tabStrip} role="tablist" aria-label={label} onKeyDown={move}>
      {tabs.map(tab=><button key={tab.id} ref={node=>{if(node)refs.current.set(tab.id,node);else refs.current.delete(tab.id)}} type="button" role="tab" id={`${base}-tab-${tab.id}`} aria-selected={active===tab.id} aria-controls={`${base}-panel-${tab.id}`}
        tabIndex={active===tab.id?0:-1} className={active===tab.id?styles.on:undefined} onClick={()=>onChange(tab.id)}><TabIcon name={tab.id}/>{tab.label}{tab.badge&&<span className={styles.badge}>{tab.badge}</span>}</button>)}
    </div>
    </div>
    {tabs.map(tab=><div key={tab.id} role="tabpanel" id={`${base}-panel-${tab.id}`} aria-labelledby={`${base}-tab-${tab.id}`} hidden={active!==tab.id} data-tab={tab.id} className={styles.panel}>{panels[tab.id]}</div>)}
  </div>;
}
