import React,{useEffect,useRef,useState} from "react";
import {invoke,isTauri} from "@tauri-apps/api/core";
import type {Language} from "../../../web/types";
import "./updates.css";

type UpdateInfo={configured:boolean;version:string|null;notes:string|null};
const SNOOZE="app-update-remind-after";
const CHECK_EVENT="app-check-updates";
const copy={
  es:{title:"Nueva actualización",now:"Actualizar ahora",later:"Recordarme después",checking:"Buscando actualizaciones…",current:"Tienes la versión más reciente.",unconfigured:"Las actualizaciones automáticas aún no están disponibles.",error:"No se pudo comprobar o instalar la actualización. Finaliza las tareas activas e inténtalo de nuevo.",installing:"Descargando y verificando…",warning:"La app se reiniciará al terminar. Finaliza tus tareas y guarda tu trabajo.",check:"Buscar actualizaciones",close:"Cerrar"},
  en:{title:"New update available",now:"Update now",later:"Remind me later",checking:"Checking for updates…",current:"You have the latest version.",unconfigured:"Automatic updates are not available yet.",error:"Could not check or install the update. Finish active work and try again.",installing:"Downloading and verifying…",warning:"The app will restart when finished. Complete tasks and save your work first.",check:"Check for updates",close:"Close"}
};

export function CheckUpdatesButton({language}:{language:Language}){
  if(!isTauri())return null;
  return <button type="button" onClick={()=>window.dispatchEvent(new Event(CHECK_EVENT))}>{copy[language].check}</button>;
}

export function AppUpdates({language}:{language:Language}){
  const t=copy[language];
  const dialog=useRef<HTMLDialogElement>(null);
  const [info,setInfo]=useState<UpdateInfo|null>(null);
  const [message,setMessage]=useState("");
  const [open,setOpen]=useState(false);
  const [busy,setBusy]=useState(false);
  const lock=useRef(false);
  useEffect(()=>{
    if(!isTauri())return;
    let alive=true;
    async function check(manual:boolean){
      if(lock.current)return;
      if(!manual){try{if(Number(localStorage.getItem(SNOOZE))>Date.now())return}catch{/* storage unavailable */}}
      lock.current=true;
      if(manual){setMessage(t.checking);setInfo(null);setOpen(true)}
      try{
        const result=await invoke<UpdateInfo>("check_update");
        if(!alive)return;
        if(result.version){setInfo(result);setMessage("");setOpen(true)}
        else if(manual)setMessage(result.configured?t.current:t.unconfigured);
      }catch{if(alive&&manual)setMessage(t.error)}
      finally{lock.current=false}
    }
    const manual=()=>void check(true);
    window.addEventListener(CHECK_EVENT,manual);
    const timer=window.setTimeout(()=>void check(false),5000);
    return()=>{alive=false;window.clearTimeout(timer);window.removeEventListener(CHECK_EVENT,manual)};
  },[t]);
  useEffect(()=>{
    const el=dialog.current;
    if(open&&!el?.open)el?.showModal();
    if(!open&&el?.open)el.close();
  },[open]);
  function close(){
    if(busy)return;
    if(info?.version){try{localStorage.setItem(SNOOZE,String(Date.now()+86400000))}catch{/* storage unavailable */}}
    setOpen(false);
  }
  async function install(){
    if(!info?.version||lock.current)return;
    lock.current=true;setBusy(true);setMessage("");
    try{await invoke("install_update",{version:info.version})}
    catch{setMessage(t.error)}
    finally{lock.current=false;setBusy(false)}
  }
  if(!isTauri())return null;
  return <dialog ref={dialog} className="app-update-dialog" onCancel={e=>{e.preventDefault();close()}} aria-labelledby="app-update-title">
    <h2 id="app-update-title">{info?.version?`${t.title} · ${info.version}`:t.check}</h2>
    {info?.notes&&<pre className="app-update-notes">{info.notes}</pre>}
    {info?.version&&<p>{t.warning}</p>}
    {(message||busy)&&<p role="status">{busy?t.installing:message}</p>}
    <div className="app-update-actions">
      {info?.version&&<button type="button" disabled={busy} onClick={()=>void install()}>{t.now}</button>}
      <button type="button" disabled={busy} onClick={close}>{info?.version?t.later:t.close}</button>
    </div>
  </dialog>;
}
