import React from "react";
import type {Language} from "../../../web/types";
import {CommandActivity} from "../../agent-commands";
import {AutoRunToggle,ConfigWritesToggle,CoordinatorToggle,type FlowState} from "../../agent-flow";
import styles from "./Permissions.module.css";

export function Permissions({departmentId,name,flow,language,busy}:{
  departmentId:string;name:string;flow:FlowState;language:Language;busy:boolean;
}){
  const es=language==="es";
  const coordinator=flow.coordinator;
  const shared={state:flow,language,variant:"settings" as const};
  return <div className="settings-section">
    <h2>{es?"Permisos":"Permissions"}</h2>
    {!departmentId?<p>{es?"Selecciona un departamento en la oficina.":"Select a department in the office."}</p>:<div className={styles.permissions}>
      <p>{es?"Departamento activo":"Active department"} · <strong>{name}</strong></p>
      <section className={styles.card}>
        <h3>{es?"Coordinador":"Coordinator"}</h3>
        <CoordinatorToggle {...shared} disabled={busy}/>
        {!coordinator?.agentId?<p>{es?"Asigna un coordinador en la oficina para gestionar sus permisos.":"Assign a coordinator in the office to manage its permissions."}</p>
        :!coordinator.enabled?<p>{es?"Activa el coordinador para gestionar el inicio automático y las propuestas.":"Enable the coordinator to manage auto-start and configuration proposals."}</p>
        :<>
          <div><AutoRunToggle {...shared}/><p>{es?"Los planes pueden empezar sin aprobación y consumir cuota.":"Plans can start without approval and use your quota."}</p></div>
          <div><ConfigWritesToggle {...shared}/><p>{es?"Tú eliges qué cambios aplicar.":"You choose which changes to apply."}</p></div>
        </>}
      </section>
      <section className={styles.card}>
        <h3>{es?"Comandos":"Commands"}</h3>
        <CommandActivity departmentId={departmentId} language={language}/>
      </section>
    </div>}
  </div>;
}
