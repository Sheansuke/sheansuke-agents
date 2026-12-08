import React,{useEffect,useState} from "react";
import {isTauri} from "@tauri-apps/api/core";
import type {Language} from "../../../web/types";
import {NOTIFICATION_EVENTS,notificationPrefs,notificationSupport,notify,onNotificationPrefs,requestNotificationPermission,saveNotificationPrefs,type NotificationEvent,type PermissionState} from "./notify";

const copy={
  es:{
    title:"Notificaciones de escritorio",enable:"Avisarme cuando la app no está en primer plano",
    hint:"Solo avisan si la ventana o pestaña no tiene el foco: lo que ves en la app no se repite. Se vigila el departamento activo.",
    events:{reply:"Un agente responde en el chat (o no pudo responder)",flowDone:"Un flujo termina y entrega el resultado",flowFailed:"Un flujo se detiene por un fallo",approval:"Un agente espera tu aprobación (archivos, MCP o un paso del flujo)"} satisfies Record<NotificationEvent,string>,
    excerpt:"Mostrar un extracto (respuesta, ruta o herramienta)",tab:"Marcar la pestaña: contador en el título y un punto en el icono (rojo si necesita tu atención)",test:"Enviar una de prueba",testTitle:"Sheansuke Agents",testBody:"Las notificaciones de escritorio funcionan.",
    denied:isTauri()?"Windows bloquea las notificaciones de esta app: actívalas en Configuración de Windows › Sistema › Notificaciones.":"El navegador bloqueó las notificaciones de este sitio. Permítelas en el candado de la barra de direcciones (Configuración del sitio › Notificaciones) y recarga.",
    unsupported:"Este navegador no permite notificaciones aquí. Abre la app en http://127.0.0.1:4380 o localhost (no por la IP de la red).",
    asking:"Acepta el permiso que muestra el navegador.",granted:"Permiso concedido.",testSent:"Enviada. Si no la ves, revisa el modo «No molestar» o el Asistente de concentración de Windows.",testFailed:"No se pudo mostrar.",
  },
  en:{
    title:"Desktop notifications",enable:"Notify me when the app is not in the foreground",
    hint:"They only appear when the window or tab is not focused: what you see in the app is not repeated. The active department is watched.",
    events:{reply:"An agent replies in the chat (or could not reply)",flowDone:"A flow finishes and delivers its result",flowFailed:"A flow stops on a failure",approval:"An agent waits for your approval (files, MCP or a flow step)"} satisfies Record<NotificationEvent,string>,
    excerpt:"Show an excerpt (reply, path or tool)",tab:"Mark the tab: unread counter in the title and a dot on the icon (red when it needs your attention)",test:"Send a test one",testTitle:"Sheansuke Agents",testBody:"Desktop notifications work.",
    denied:isTauri()?"Windows blocks this app's notifications: turn them on in Windows Settings › System › Notifications.":"The browser blocked notifications for this site. Allow them from the padlock in the address bar (Site settings › Notifications) and reload.",
    unsupported:"This browser does not allow notifications here. Open the app at http://127.0.0.1:4380 or localhost (not through the network IP).",
    asking:"Accept the permission the browser shows.",granted:"Permission granted.",testSent:"Sent. If you do not see it, check Windows Do not disturb / Focus assist.",testFailed:"It could not be shown.",
  },
};

/** Settings › General: master switch (it asks the browser's permission on click), event types, excerpt and a test. */
export function NotificationSettings({language}:{language:Language}){
  const c=copy[language];
  const [prefs,setPrefs]=useState(notificationPrefs);
  const [permission,setPermission]=useState<PermissionState>(notificationSupport);
  const [status,setStatus]=useState("");
  useEffect(()=>onNotificationPrefs(()=>setPrefs(notificationPrefs())),[]);
  // The user may change the permission in the browser while the page is open.
  useEffect(()=>{const check=()=>setPermission(notificationSupport());window.addEventListener("focus",check);return()=>window.removeEventListener("focus",check)},[]);
  async function toggle(enabled:boolean){
    setStatus("");
    if(enabled&&permission!=="granted"){
      if(permission==="unsupported")return;
      if(!isTauri()&&permission==="default")setStatus(c.asking);
      const result=await requestNotificationPermission();
      setPermission(result);
      if(result!=="granted"){setStatus("");return}
      setStatus(c.granted);
    }
    saveNotificationPrefs({...notificationPrefs(),enabled});
  }
  function test(){setStatus(notify("reply",c.testTitle,c.testBody,{force:true,tag:"test"})?c.testSent:c.testFailed)}
  const on=prefs.enabled&&permission==="granted";
  const blocked=permission==="denied"||permission==="unsupported";
  return <section className="notify-settings" aria-labelledby="notify-title">
    <h3 id="notify-title">{c.title}</h3>
    <div className="settings-row"><label htmlFor="notify-enabled">{c.enable}</label><input id="notify-enabled" type="checkbox" checked={on} disabled={permission==="unsupported"} onChange={e=>void toggle(e.target.checked)}/></div>
    <p className="notify-hint">{c.hint}</p>
    {blocked&&<p role="alert" className="notify-warning">{permission==="denied"?c.denied:c.unsupported}</p>}
    {status&&!blocked&&<p role="status" className="notify-hint">{status}</p>}
    <fieldset className="notify-events" disabled={!on}>
      {NOTIFICATION_EVENTS.map(event=><label key={event}><input type="checkbox" checked={prefs.events[event]} onChange={e=>saveNotificationPrefs({...notificationPrefs(),events:{...notificationPrefs().events,[event]:e.target.checked}})}/><span>{c.events[event]}</span></label>)}
      <label><input type="checkbox" checked={prefs.excerpt} onChange={e=>saveNotificationPrefs({...notificationPrefs(),excerpt:e.target.checked})}/><span>{c.excerpt}</span></label>
      <label><input type="checkbox" checked={prefs.tab} onChange={e=>saveNotificationPrefs({...notificationPrefs(),tab:e.target.checked})}/><span>{c.tab}</span></label>
      <button type="button" className="alt compact" onClick={test}>{c.test}</button>
    </fieldset>
  </section>;
}
