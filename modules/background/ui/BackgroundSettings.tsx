import React,{useEffect,useState} from "react";
import {invoke,isTauri} from "@tauri-apps/api/core";
import type {Language} from "../../../web/types";
import {CLOSE_VALUES,parseClose,selectableClose,type CloseValue} from "./closeSetting";

const copy={
  es:{
    title:"Al cerrar la ventana",
    label:"Qué hace cerrar la ventana",
    options:{quit:"Salir de la aplicación",smart:"Seguir en segundo plano si hay trabajo o el MCP entrante está activo",always:"Seguir siempre en segundo plano"} satisfies Record<CloseValue,string>,
    hint:"En segundo plano la app queda en la bandeja: se abre con un clic en su icono y «Salir por completo» la detiene (pide confirmación si hay un flujo en marcha). No inicia flujos ni aprueba nada: lo que necesita tu respuesta se rechaza a los 10 minutos como siempre, y te avisa cuando hace falta o cuando termina.",
    noTray:"En este sistema no hay icono de bandeja disponible, así que cerrar la ventana siempre sale de la aplicación.",
    error:"No se pudo guardar el ajuste.",
  },
  en:{
    title:"When the window closes",
    label:"What closing the window does",
    options:{quit:"Quit the app",smart:"Keep running in the background if there is work or the inbound MCP is on",always:"Always keep running in the background"} satisfies Record<CloseValue,string>,
    hint:"In the background the app stays in the tray: one click on its icon opens it and “Quit completely” stops it (it asks first if a flow is running). It never starts flows or approves anything: what needs your answer is refused after 10 minutes as always, and it notifies you when something needs you or ends.",
    noTray:"This system has no tray icon available, so closing the window always quits the app.",
    error:"The setting could not be saved.",
  },
};

/** Settings › General, desktop app only: what closing the window does. The web version has no window to hide. */
export function BackgroundSettings({language}:{language:Language}){
  const c=copy[language];
  const [value,setValue]=useState<CloseValue>("smart");
  const [tray,setTray]=useState(true);
  const [error,setError]=useState(false);
  useEffect(()=>{
    if(!isTauri())return;
    let alive=true;
    void invoke<{close:string;trayAvailable:boolean}>("background_settings").then(s=>{if(alive){setValue(parseClose(s.close));setTray(s.trayAvailable)}}).catch(()=>{});
    return()=>{alive=false};
  },[]);
  if(!isTauri())return null;
  const shown=selectableClose(tray);
  async function change(next:CloseValue){
    setError(false);
    try{setValue(parseClose(await invoke<string>("set_background_close",{value:next})))}catch{setError(true)}
  }
  return <section className="notify-settings" aria-labelledby="background-title">
    <h3 id="background-title">{c.title}</h3>
    <div className="settings-row"><label htmlFor="background-close">{c.label}</label>
      <select id="background-close" value={tray?value:"quit"} disabled={!tray} onChange={e=>void change(parseClose(e.target.value))}>
        {CLOSE_VALUES.filter(v=>shown.includes(v)).map(v=><option key={v} value={v}>{c.options[v]}</option>)}
      </select></div>
    <p className="notify-hint">{tray?c.hint:c.noTray}</p>
    {error&&<p role="alert" className="notify-warning">{c.error}</p>}
  </section>;
}
