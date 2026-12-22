import {useEffect,useId,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import type {FlowState} from "./Flow";
import {PlanCard} from "./Coordinator";
import styles from "./DraftPlanDock.module.css";

export function DraftPlanDock({state,language,departmentId}:{state:FlowState;language:Language;departmentId:string}){
  const plan=state.coordinator?.plan;
  return plan?.status==="draft"?<DraftDock key={plan.id} state={state} language={language} departmentId={departmentId}/>:null;
}

function DraftDock({state,language,departmentId}:{state:FlowState;language:Language;departmentId:string}){
  const [open,setOpen]=useState(true);
  const root=useRef<HTMLDivElement>(null);
  const toggle=useRef<HTMLButtonElement>(null);
  const id=useId();
  const es=language==="es";
  const plan=state.coordinator!.plan!;
  function close(){setOpen(false);toggle.current?.focus({preventScroll:true})}
  useEffect(()=>{
    const reveal=()=>setOpen(true);
    const el=root.current;
    el?.addEventListener("reveal-plan",reveal);
    return()=>el?.removeEventListener("reveal-plan",reveal);
  },[]);
  return <div ref={root} className={styles.dock} onKeyDown={e=>{if(e.key==="Escape"&&!e.defaultPrevented&&open){e.preventDefault();close()}}}>
    <div id={id} className={styles.panel} hidden={!open}>
      <PlanCard state={state} language={language} departmentId={departmentId} onMinimize={close}/>
    </div>
    <button ref={toggle} type="button" className={styles.toggle} aria-expanded={open} aria-controls={id} onClick={()=>open?close():setOpen(true)}>
      <span className={styles.title}>{es?"Plan":"Plan"}: {plan.goal}</span>
      <span className={styles.action}>{open?(es?"Minimizar":"Minimize"):(es?"Ver plan":"Show plan")}</span>
    </button>
  </div>;
}
