import styles from "./CoordinatorPolicy.module.css";
import React,{useState} from "react";
import type {DepartmentAgent,DepartmentInfo,Language} from "../../../web/types";
import {departmentDisplayName} from "../../../web/i18n";
import {CoordinatorPolicyEditor} from "./CoordinatorPolicyEditor";

const copy={
  en:{intro:"Choose how your coordinator plans work and assigns tasks.",department:"Department",noCoordinator:"This department has no coordinator yet. The policy you save will apply when you assign one.",noDepartments:"There are no departments yet.",coordinator:"Coordinator"},
  es:{intro:"Elige cómo planifica y reparte las tareas tu coordinador.",department:"Departamento",noCoordinator:"Este departamento aún no tiene coordinador. La política que guardes se aplicará cuando asignes uno.",noDepartments:"Aún no hay departamentos.",coordinator:"Coordinador"},
};

/** Settings > Coordinator: the coordinator's policy of the chosen department (or of every department without its own). */
export function CoordinatorSettings({language,departments,agents,activeDepartmentId}:{language:Language;departments:DepartmentInfo[];agents:DepartmentAgent[];activeDepartmentId:string}){
  const c=copy[language];
  const [selected,setSelected]=useState(activeDepartmentId);
  const department=departments.find(item=>item.id===selected)??departments.find(item=>item.id===activeDepartmentId)??departments[0];
  if(!department)return <div className="settings-section"><h2>{c.coordinator}</h2><p>{c.noDepartments}</p></div>;
  const coordinator=agents.find(agent=>agent.isCoordinator&&agent.departmentId===department.id);
  const name=departmentDisplayName(department,language);
  return <div className={`settings-section ${styles.settings}`}>
    <h2>{c.coordinator}</h2>
    <p className="agent-instructions-hint">{c.intro}</p>
    <div className={`settings-row ${styles.department}`}><label htmlFor="coordinator-settings-department">{c.department}</label>
      <select id="coordinator-settings-department" value={department.id} onChange={e=>setSelected(e.target.value)}>{departments.map(item=><option key={item.id} value={item.id}>{departmentDisplayName(item,language)}</option>)}</select></div>
    {!coordinator&&<small role="note">ℹ {c.noCoordinator}</small>}
    <CoordinatorPolicyEditor key={department.id} departmentId={department.id} subject={coordinator?`${coordinator.name} · ${name}`:name} language={language}/>
  </div>;
}
