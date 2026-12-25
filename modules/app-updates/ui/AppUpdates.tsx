import React,{useEffect,useRef,useState} from "react";
import {invoke,isTauri} from "@tauri-apps/api/core";
import type {Language} from "../../../web/types";
import "./updates.css";

/** `available` without `version`: the Microsoft Store has an update but did not tell which one. */
type UpdateInfo={configured:boolean;available:boolean;version:string|null;notes:string|null;store:boolean};
const SNOOZE="app-update-remind-after";
const CHECK_EVENT="app-check-updates";
/** The Store answers from its last result when asked again within 30 minutes. */
const STORE_RECHECK=30*60_000;
/** Same texts as in modules/app-updates/store.rs. Canceled: the user said no in the Store's own dialog. */
const CANCELED="Update canceled";
const STORE_FAILED="Microsoft Store update failed";
const copy={
  es:{title:"Nueva actualización",now:"Actualizar ahora",later:"Recordarme después",checking:"Buscando actualizaciones…",current:"Tienes la versión más reciente.",unconfigured:"Las actualizaciones automáticas aún no están disponibles.",error:"No se pudo comprobar o instalar la actualización. Finaliza las tareas activas e inténtalo de nuevo.",installing:"Descargando y verificando…",warning:"La app se reiniciará al terminar. Finaliza tus tareas y guarda tu trabajo.",check:"Buscar actualizaciones",close:"Cerrar",storeWarning:"La Microsoft Store te pedirá confirmación y cerrará la app para actualizarla. Finaliza tus tareas y guarda tu trabajo.",storeError:"La Microsoft Store no pudo comprobar o instalar la actualización. Finaliza las tareas activas, revisa la conexión y la batería, e inténtalo de nuevo.",canceled:"Actualización cancelada.",installed:"Actualización instalada. Si la app no se reinicia sola, ciérrala por completo y vuelve a abrirla."},
  en:{title:"New update available",now:"Update now",later:"Remind me later",checking:"Checking for updates…",current:"You have the latest version.",unconfigured:"Automatic updates are not available yet.",error:"Could not check or install the update. Finish active work and try again.",installing:"Downloading and verifying…",warning:"The app will restart when finished. Complete tasks and save your work first.",check:"Check for updates",close:"Close",storeWarning:"Microsoft Store will ask you to confirm and will close the app to update it. Complete tasks and save your work first.",storeError:"Microsoft Store could not check or install the update. Finish active work, check your connection and battery, and try again.",canceled:"Update canceled.",installed:"Update installed. If the app does not restart by itself, quit it completely and open it again."}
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
  /** This build gets its updates from the Microsoft Store (known after the first answer). */
  const store=useRef(false);
  const lastCheck=useRef(0);
  useEffect(()=>{
    if(!isTauri())return;
    let alive=true;
    async function check(manual:boolean){
      if(lock.current)return;
      if(!manual){try{if(Number(localStorage.getItem(SNOOZE))>Date.now())return}catch{/* storage unavailable */}}
      lock.current=true;lastCheck.current=Date.now();
      if(manual){setMessage(t.checking);setInfo(null);setOpen(true)}
      try{
        const result=await invoke<UpdateInfo>("check_update");
        store.current=result.store;
        if(!alive)return;
        if(result.available){setInfo(result);setMessage("");setOpen(true)}
        else if(manual)setMessage(result.configured?t.current:t.unconfigured);
      }catch(error){if(String(error)===STORE_FAILED)store.current=true;if(alive&&manual)setMessage(store.current?t.storeError:t.error)}
      finally{lock.current=false}
    }
    const manual=()=>void check(true);
    window.addEventListener(CHECK_EVENT,manual);
    const timer=window.setTimeout(()=>void check(false),5000);
    // Closing the window only hides it to the tray, so opening the app again is usually this and not a new start.
    const shown=()=>{if(store.current&&!document.hidden&&!dialog.current?.open&&Date.now()-lastCheck.current>STORE_RECHECK)void check(false)};
    document.addEventListener("visibilitychange",shown);
    return()=>{alive=false;window.clearTimeout(timer);document.removeEventListener("visibilitychange",shown);window.removeEventListener(CHECK_EVENT,manual)};
  },[t]);
  useEffect(()=>{
    const el=dialog.current;
    if(open&&!el?.open)el?.showModal();
    if(!open&&el?.open)el.close();
  },[open]);
  function close(){
    if(busy)return;
    if(info?.available){try{localStorage.setItem(SNOOZE,String(Date.now()+86400000))}catch{/* storage unavailable */}}
    setOpen(false);
  }
  async function install(){
    if(!info?.available||lock.current)return;
    lock.current=true;setBusy(true);setMessage("");
    try{await invoke("install_update",{version:info.version});if(info.store){setInfo(null);setMessage(t.installed)}}
    catch(error){setMessage(String(error)===CANCELED?t.canceled:info.store?t.storeError:t.error)}
    finally{lock.current=false;setBusy(false)}
  }
  if(!isTauri())return null;
  return <dialog ref={dialog} className="app-update-dialog" onCancel={e=>{e.preventDefault();close()}} aria-labelledby="app-update-title">
    <h2 id="app-update-title">{info?.available?(info.version?`${t.title} · ${info.version}`:t.title):t.check}</h2>
    {info?.notes&&<pre className="app-update-notes">{info.notes}</pre>}
    {info?.available&&<p>{info.store?t.storeWarning:t.warning}</p>}
    {(message||busy)&&<p role="status">{busy?t.installing:message}</p>}
    <div className="app-update-actions">
      {info?.available&&<button type="button" disabled={busy} onClick={()=>void install()}>{t.now}</button>}
      <button type="button" disabled={busy} onClick={close}>{info?.available?t.later:t.close}</button>
    </div>
  </dialog>;
}
