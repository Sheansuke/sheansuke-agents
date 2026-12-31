import React,{useEffect,useRef,useState} from "react";
import {createPortal} from "react-dom";
import {departmentDeletePreview,type DepartmentDeletePreview} from "../../../web/transport";
import type {Language} from "../../../web/types";

export function DeleteDepartmentDialog({id,language,onClose,onDelete}:{id:string;language:Language;onClose:()=>void;onDelete:(mode:"lobby"|"delete")=>Promise<boolean>}){
  const es=language==="es";
  const dialog=useRef<HTMLDialogElement>(null);
  const [preview,setPreview]=useState<DepartmentDeletePreview|null>(null);
  const [mode,setMode]=useState<"lobby"|"delete">("lobby");
  const [typed,setTyped]=useState("");
  const [error,setError]=useState("");
  const [working,setWorking]=useState(false);
  useEffect(()=>{dialog.current?.showModal();let alive=true;
    departmentDeletePreview(id).then(p=>{if(alive)setPreview(p)}).catch(()=>{if(alive)setError(es?"No se pudo revisar el departamento.":"Could not inspect the department.")});
    return()=>{alive=false};
  },[id,es]);
  const blocked=!preview||preview.lastDepartment||preview.busy||(mode==="lobby"&&preview.lobbyConflicts.length>0);
  async function submit(e:React.FormEvent){
    e.preventDefault();if(blocked||!preview||typed!==preview.name||working)return;
    setWorking(true);setError("");
    try{if(await onDelete(mode)){onClose();return}setError(es?"No se pudo eliminar. Revisa la actividad y vuelve a intentarlo.":"Deletion failed. Check activity and try again.")}
    catch{setError(es?"No se pudo eliminar el departamento.":"Could not delete the department.")}
    finally{setWorking(false)}
  }
  return createPortal(<dialog ref={dialog} className="delete-agent-dialog" aria-labelledby="delete-department-title" onCancel={e=>{e.preventDefault();if(!working)onClose()}}>
    <form className="delete-agent-body" onSubmit={e=>void submit(e)}>
      <h2 className="panel-head" id="delete-department-title">⚠ {es?"Eliminar departamento":"Delete department"}</h2>
      {preview&&<>
        <p><strong>{preview.name}</strong> · {preview.agents} {es?"agentes":"agents"} · {preview.conversations} {es?"conversaciones":"conversations"}</p>
        <fieldset disabled={working}>
          <legend>{es?"Qué hacer con los agentes":"What to do with agents"}</legend>
          <label><input type="radio" name="department-delete-mode" checked={mode==="lobby"} onChange={()=>{setMode("lobby");setTyped("")}}/> {es?"Mover al lobby":"Move to lobby"}</label>
          <p><small>{es?"Conserva los agentes y sus chats privados. Se eliminan los chats compartidos, tareas y configuración del departamento.":"Keeps agents and their private chats. Shared chats, tasks and department settings are removed."}</small></p>
          <label><input type="radio" name="department-delete-mode" checked={mode==="delete"} onChange={()=>{setMode("delete");setTyped("")}}/> {es?"Eliminar también los agentes":"Delete agents too"}</label>
          <p><small>{es?"Se eliminan los agentes, sus chats privados y los datos del departamento. Las carpetas propias se mueven a la papelera.":"Removes agents, their private chats and department data. Owned folders move to the trash."}</small></p>
        </fieldset>
        <p><small>{es?"Las carpetas externas vinculadas se conservan.":"Linked external folders are kept."}</small></p>
        {preview.lastDepartment&&<p role="alert">{es?"Debe quedar al menos un departamento.":"At least one department must remain."}</p>}
        {preview.busy&&<p role="alert">{es?"Espera a que termine la actividad pendiente.":"Wait for pending activity to finish."}</p>}
        {mode==="lobby"&&preview.lobbyConflicts.length>0&&<p role="alert">{es?"Nombres duplicados en el lobby":"Duplicate lobby names"} · {preview.lobbyConflicts.join(", ")}</p>}
        <label className="delete-agent-confirm">{es?"Escribe el nombre para confirmar":"Type the name to confirm"}<input value={typed} disabled={working||blocked} onChange={e=>setTyped(e.target.value)} autoComplete="off"/></label>
      </>}
      {!preview&&!error&&<p role="status">{es?"Cargando…":"Loading…"}</p>}
      {error&&<p className="error" role="alert">{error}</p>}
      <div className="delete-agent-actions"><button type="button" className="alt" autoFocus disabled={working} onClick={onClose}>{es?"Cancelar":"Cancel"}</button>
        <button type="submit" className="danger" disabled={blocked||typed!==preview?.name||working}>{working?(es?"Eliminando…":"Deleting…"):(es?"Eliminar departamento":"Delete department")}</button></div>
    </form>
  </dialog>,document.body);
}
