import React,{useEffect,useState} from "react";
import {isTauri} from "@tauri-apps/api/core";
import type {Language} from "../../../web/types";
import {NOTIFICATION_EVENTS,lastNotifyAttempt,notificationPrefs,notificationSupport,onNotificationPrefs,requestNotificationPermission,saveNotificationPrefs,sendTestNotification,type NotificationEvent,type NotifyOutcome,type PermissionState} from "./notify";

const isMac=typeof navigator!=="undefined"&&/Mac/i.test(navigator.userAgent);
const copy={
  es:{
    title:"Notificaciones de escritorio",enable:"Activar avisos de escritorio",
    hint:"Los avisos también llegan con la app activa, salvo las respuestas del departamento que estás viendo.",
    events:{reply:"Un agente o el coordinador responde en el chat",flowDone:"Un flujo termina y entrega el resultado",flowFailed:"Falla algo que requiere atención: un flujo se detiene o un agente (o el coordinador) no puede responder",approval:"Un agente espera tu aprobación (archivos, MCP o un paso del flujo) o llega una petición de otra herramienta a la bandeja",inbound:"Otra herramienta (MCP entrante) crea agentes o envía tareas y cambios que se aplican solos"} satisfies Record<NotificationEvent,string>,
    sound:"Sonido corto al terminar un flujo, al fallar y al pedir aprobación (no por cada paso)",
    soundHint:isTauri()?"El sonido es el de las notificaciones del sistema; en Windows, si ya suena el aviso por defecto, ese lo controlas en Configuración › Sistema › Notificaciones.":"En el navegador el sonido se genera aquí y solo suena si ya interactuaste con la página.",
    excerpt:"Mostrar un extracto (respuesta, ruta o herramienta)",tab:"Marcar la pestaña: contador en el título y un punto en el icono (rojo si necesita tu atención)",test:"Enviar una de prueba",testTitle:"Sheansuke Agents",testBody:"Las notificaciones de escritorio funcionan.",
    denied:isTauri()?(isMac?"macOS bloquea las notificaciones de esta app: actívalas en Ajustes del Sistema › Notificaciones › Sheansuke Agents.":"Windows bloquea las notificaciones de esta app: actívalas en Configuración de Windows › Sistema › Notificaciones."):"El navegador bloqueó las notificaciones de este sitio. Permítelas en el candado de la barra de direcciones (Configuración del sitio › Notificaciones) y recarga.",
    unsupported:"Este navegador no permite notificaciones aquí. Abre la app en http://127.0.0.1:4380 o localhost (no por la IP de la red).",
    asking:"Acepta el permiso que muestra el navegador.",granted:"Permiso concedido.",
    diagnostic:"Diagnóstico",testButton:"Enviar notificación de prueba",
    permissionLabel:"Permiso del navegador",permissionStates:{granted:"concedido",denied:"bloqueado",default:"sin decidir todavía",unsupported:"no disponible aquí"} satisfies Record<PermissionState,string>,
    switchLabel:"Interruptor de la app",switchOn:"activado",switchOff:"desactivado",lastLabel:"Último intento de aviso",lastNone:"ninguno todavía",
    outcomes:{shown:isTauri()?"el sistema confirmó que la mostró":"el navegador la mostró",sent:isTauri()?"solicitada al sistema (Windows/macOS no confirma si llegó a mostrarla)":"enviada al navegador (sin confirmación)",off:"omitida: las notificaciones están apagadas",["event-off"]:"omitida: ese tipo de aviso está apagado",["in-focus"]:"omitida: la app tenía el foco",engine:"omitida aquí: con la ventana oculta o tapada el motor solicita el aviso al sistema (sin confirmación de que se vea)",["no-permission"]:"omitida: el navegador no tiene permiso",error:"el navegador o el sistema la rechazó"} satisfies Record<NotifyOutcome,string>,
    mismatch:"Las notificaciones están activadas pero el navegador no tiene permiso: por eso la pestaña cambia y no sale aviso del sistema. Pulsa «Enviar notificación de prueba» y acepta el permiso.",
    testResults:{shown:"La notificación se mostró.",unconfirmed:"Se envió, pero el navegador no confirmó que se viera. Revisa el Asistente de concentración o «No molestar» de Windows y que las notificaciones de tu navegador estén activas en Configuración › Sistema › Notificaciones.",error:"El navegador o el sistema rechazó la notificación.",denied:"El navegador no tiene permiso para notificar (ver los pasos de abajo).",unsupported:"Este navegador no permite notificaciones aquí."},
    howTitle:"Cómo permitirlas en 127.0.0.1",
    howSteps:["Pulsa el icono a la izquierda de la dirección (candado o ajustes) › Configuración del sitio › Notificaciones › Permitir, y recarga la página.","En Windows: Configuración › Sistema › Notificaciones: activa las notificaciones y la de tu navegador, y desactiva el Asistente de concentración o «No molestar».","Si usas varios navegadores, el permiso es de cada uno y de cada dirección (127.0.0.1 y localhost cuentan por separado)."],
  },
  en:{
    title:"Desktop notifications",enable:"Enable desktop notifications",
    hint:"Alerts also appear in the foreground, except for replies in the department you are viewing.",
    events:{reply:"An agent or the coordinator replies in the chat",flowDone:"A flow finishes and delivers its result",flowFailed:"Something fails and needs attention: a flow stops, or an agent (or the coordinator) cannot reply",approval:"An agent waits for your approval (files, MCP or a flow step) or another tool leaves a request in the Inbox",inbound:"Another tool (inbound MCP) creates agents or sends tasks and changes that apply on their own"} satisfies Record<NotificationEvent,string>,
    sound:"Short sound when a flow finishes, fails or needs approval (not on every step)",
    soundHint:isTauri()?"The sound is the one of the system notifications; on Windows, if the default notice sound already plays, you control that one in Settings › System › Notifications.":"In the browser the sound is generated here and only plays once you have interacted with the page.",
    excerpt:"Show an excerpt (reply, path or tool)",tab:"Mark the tab: unread counter in the title and a dot on the icon (red when it needs your attention)",test:"Send a test one",testTitle:"Sheansuke Agents",testBody:"Desktop notifications work.",
    denied:isTauri()?(isMac?"macOS blocks this app's notifications: turn them on in System Settings › Notifications › Sheansuke Agents.":"Windows blocks this app's notifications: turn them on in Windows Settings › System › Notifications."):"The browser blocked notifications for this site. Allow them from the padlock in the address bar (Site settings › Notifications) and reload.",
    unsupported:"This browser does not allow notifications here. Open the app at http://127.0.0.1:4380 or localhost (not through the network IP).",
    asking:"Accept the permission the browser shows.",granted:"Permission granted.",
    diagnostic:"Diagnostics",testButton:"Send a test notification",
    permissionLabel:"Browser permission",permissionStates:{granted:"granted",denied:"blocked",default:"not decided yet",unsupported:"not available here"} satisfies Record<PermissionState,string>,
    switchLabel:"App switch",switchOn:"on",switchOff:"off",lastLabel:"Last notification attempt",lastNone:"none yet",
    outcomes:{shown:isTauri()?"the system confirmed it was shown":"the browser showed it",sent:isTauri()?"requested from the system (Windows/macOS does not confirm that it was shown)":"sent to the browser (no confirmation)",off:"skipped: notifications are off",["event-off"]:"skipped: that kind of notice is off",["in-focus"]:"skipped: the app was in focus",engine:"skipped here: with the window hidden or covered the engine requests the notice from the system (no confirmation that it was shown)",["no-permission"]:"skipped: the browser has no permission",error:"the browser or the system refused it"} satisfies Record<NotifyOutcome,string>,
    mismatch:"Notifications are on but the browser has no permission: that is why the tab changes and no system notice appears. Press “Send a test notification” and accept the permission.",
    testResults:{shown:"The notification was shown.",unconfirmed:"It was sent, but the browser did not confirm it was shown. Check Windows Focus assist or Do not disturb, and that your browser's notifications are on in Settings › System › Notifications.",error:"The browser or the system refused the notification.",denied:"The browser has no permission to notify (see the steps below).",unsupported:"This browser does not allow notifications here."},
    howTitle:"How to allow them on 127.0.0.1",
    howSteps:["Click the icon left of the address (padlock or settings) › Site settings › Notifications › Allow, then reload the page.","On Windows: Settings › System › Notifications: turn notifications on, turn on your browser's, and turn off Focus assist / Do not disturb.","With several browsers, the permission is per browser and per address (127.0.0.1 and localhost count separately)."],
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
  const [attempt,setAttempt]=useState(lastNotifyAttempt);
  const [testing,setTesting]=useState(false);
  // The last attempt changes while the page is in the background: look again when the user comes back to it.
  useEffect(()=>{const refresh=()=>{setPermission(notificationSupport());setAttempt(lastNotifyAttempt())};window.addEventListener("focus",refresh);return()=>window.removeEventListener("focus",refresh)},[]);
  async function test(){
    setTesting(true);setStatus("");
    try{const result=await sendTestNotification(c.testTitle,c.testBody);setStatus(c.testResults[result])}
    finally{setPermission(notificationSupport());setAttempt(lastNotifyAttempt());setTesting(false)}
  }
  const on=prefs.enabled&&permission==="granted";
  const blocked=permission==="denied"||permission==="unsupported";
  return <section className="notify-settings" aria-labelledby="notify-title">
    <h3 id="notify-title">{c.title}</h3>
    <div className="settings-row"><label htmlFor="notify-enabled">{c.enable}</label><input id="notify-enabled" className="theme-switch" type="checkbox" role="switch" checked={on} disabled={permission==="unsupported"} onChange={e=>void toggle(e.target.checked)}/></div>
    <p className="notify-hint">{c.hint}</p>
    {blocked&&<p role="alert" className="notify-warning">{permission==="denied"?c.denied:c.unsupported}</p>}
    {prefs.enabled&&permission!=="granted"&&permission!=="unsupported"&&<p role="alert" className="notify-warning">{c.mismatch}</p>}
    {status&&<p role="status" className="notify-hint">{status}</p>}
    <div className="notify-diagnostic" role="group" aria-label={c.diagnostic}>
      <strong>{c.diagnostic}</strong>
      <ul>
        <li>{c.permissionLabel}: <b>{c.permissionStates[permission]}</b></li>
        <li>{c.switchLabel}: <b>{prefs.enabled?c.switchOn:c.switchOff}</b></li>
        <li>{c.lastLabel}: {attempt?<b>{new Date(attempt.at).toLocaleTimeString(language,{hour:"2-digit",minute:"2-digit",second:"2-digit"})} · {c.outcomes[attempt.outcome]}</b>:c.lastNone}</li>
      </ul>
      <button type="button" className="alt compact" disabled={testing||permission==="unsupported"} onClick={()=>void test()}>{c.testButton}</button>
      {(permission==="denied"||permission==="default"||attempt?.outcome==="error")&&!isTauri()&&<details><summary>{c.howTitle}</summary><ol>{c.howSteps.map(step=><li key={step}>{step}</li>)}</ol></details>}
    </div>
    <fieldset className="notify-events" disabled={!on}>
      {NOTIFICATION_EVENTS.map(event=><label key={event}><input type="checkbox" checked={prefs.events[event]} onChange={e=>saveNotificationPrefs({...notificationPrefs(),events:{...notificationPrefs().events,[event]:e.target.checked}})}/><span>{c.events[event]}</span></label>)}
      <label><input type="checkbox" checked={prefs.excerpt} onChange={e=>saveNotificationPrefs({...notificationPrefs(),excerpt:e.target.checked})}/><span>{c.excerpt}</span></label>
      <label><input type="checkbox" checked={prefs.sound} onChange={e=>saveNotificationPrefs({...notificationPrefs(),sound:e.target.checked})}/><span>{c.sound}</span></label>
      <p className="notify-hint">{c.soundHint}</p>
      <label><input type="checkbox" checked={prefs.tab} onChange={e=>saveNotificationPrefs({...notificationPrefs(),tab:e.target.checked})}/><span>{c.tab}</span></label>
    </fieldset>
  </section>;
}
