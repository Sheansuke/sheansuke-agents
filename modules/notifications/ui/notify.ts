import {isTauri} from "@tauri-apps/api/core";
import faviconUrl from "../../../web/assets/favicon.png?inline";
import {NATIVE_SOUNDS,NOTIFICATION_EVENTS,desktopOs,enabledEventNames,parsePrefs,soundToPlay,type NotificationEvent,type NotificationPrefs} from "./prefs";
import {playTone} from "./sound";
export {NOTIFICATION_EVENTS,enabledEventNames,type NotificationEvent,type NotificationPrefs};

/** Desktop notifications: the browser's Notification API in local web mode; in the desktop app the Tauri notification
 * plugin replaces window.Notification with a bridge to the system notifications, so the same calls work in both. */
const KEY="department-notifications";
const listeners=new Set<()=>void>();
let cached:NotificationPrefs|null=null;

export function notificationPrefs():NotificationPrefs{
  if(cached)return cached;
  let raw:string|null=null;
  try{raw=localStorage.getItem(KEY)}catch{/* no storage: defaults */}
  // Nothing saved: the desktop app starts with everything on, the browser with notifications off. The default is not written.
  cached=parsePrefs(raw,isTauri());
  return cached;
}
export function saveNotificationPrefs(next:NotificationPrefs){
  cached=next;
  try{localStorage.setItem(KEY,JSON.stringify(next))}catch{/* not kept: applies until the page closes */}
  for(const listener of listeners)listener();
}
export function onNotificationPrefs(listener:()=>void):()=>void{listeners.add(listener);return()=>{listeners.delete(listener)}}

export type PermissionState="granted"|"denied"|"default"|"unsupported";
export function notificationSupport():PermissionState{
  if(typeof window==="undefined"||!("Notification" in window))return "unsupported";
  // Web mode needs a secure context (http://127.0.0.1 and localhost are; a LAN address is not).
  if(!isTauri()&&!window.isSecureContext)return "unsupported";
  const p=window.Notification.permission;
  // Desktop app: the bridge reports "denied" until it is asked once per launch, and asking always grants it (Windows
  // itself can still mute the app in its notification settings), so it is never shown as blocked.
  if(isTauri())return p==="granted"?"granted":"default";
  return p==="granted"||p==="denied"?p:"default";
}
/** Browsers only show their permission prompt after a click: call this from a click handler. The desktop app grants it
 * without a prompt (Windows decides in its own notification settings). */
export async function requestNotificationPermission():Promise<PermissionState>{
  if(notificationSupport()==="unsupported")return "unsupported";
  try{const r=await window.Notification.requestPermission();return r==="granted"||r==="denied"?r:"default"}catch{return notificationSupport()}
}
/** Desktop app: asks the bridge once per launch (no prompt) so notifications work without opening the settings. */
let primed=false;
export function primeDesktopPermission(){
  if(primed||!isTauri()||!notificationPrefs().enabled||notificationSupport()==="granted")return;
  primed=true;void requestNotificationPermission();
}

/** True while the user is looking at the app: then nothing is notified (the bubbles and the chat already show it). */
export function appInFocus():boolean{return document.visibilityState==="visible"&&document.hasFocus()}

/** Polling hooks normally pause while the page is hidden; with notifications on they keep checking so an event can be
 * notified. Browsers still slow timers in hidden tabs (Chrome: about once a minute after 5 minutes hidden). */
export function backgroundPollAllowed():boolean{
  if(document.visibilityState==="visible")return true;
  return notificationPrefs().enabled&&notificationSupport()==="granted";
}

/** Browser-tab indicator: the title gets an unread counter "(2) Title" and the icon a dot (red when something needs the
 * user: an approval, a plan or a failure; blue for normal notices). It clears when the tab is visible and focused again.
 * It rides on the same events and checks as notify(), so it adds no polling. */
const TAB_PREFIX=/^\(\d+\)\s/;
let tabCount=0,tabAlert=false,tabBase="",tabIcon:HTMLLinkElement|null=null,tabListening=false;
const ALERT_EVENTS:NotificationEvent[]=["approval","flowFailed"];
function tabIconHref(alert:boolean):string{
  const dot=alert?"#e5484d":"#3b82f6";
  return "data:image/svg+xml,"+encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><image href="${faviconUrl}" width="64" height="64"/><circle cx="48" cy="16" r="13" fill="${dot}" stroke="#fff" stroke-width="4"/></svg>`);
}
export function clearTabIndicator(){
  if(!tabCount&&!tabIcon)return;
  tabCount=0;tabAlert=false;
  if(tabBase)document.title=tabBase;
  tabIcon?.remove();tabIcon=null;
}
function markTab(event:NotificationEvent){
  if(typeof document==="undefined"||!notificationPrefs().tab||appInFocus())return;
  if(!tabCount)tabBase=document.title.replace(TAB_PREFIX,"");
  tabCount++;tabAlert=tabAlert||ALERT_EVENTS.includes(event);
  try{
    document.title=`(${tabCount}) ${tabBase}`;
    if(!tabIcon){tabIcon=document.createElement("link");tabIcon.rel="icon";tabIcon.type="image/svg+xml";document.head.appendChild(tabIcon)}
    tabIcon.href=tabIconHref(tabAlert);
  }catch{/* the tab keeps its normal look */}
  if(!tabListening){
    tabListening=true;
    const check=()=>{if(appInFocus())clearTabIndicator()};
    document.addEventListener("visibilitychange",check);window.addEventListener("focus",check);
  }
}
onNotificationPrefs(()=>{if(!notificationPrefs().enabled||!notificationPrefs().tab)clearTabIndicator()});

/** What the last call to notify() did, for the diagnostic in Settings (the tab indicator moves before the permission is
 * checked, so a changing tab alone does not prove the system notification is allowed). */
export type NotifyOutcome="shown"|"sent"|"off"|"event-off"|"in-focus"|"engine"|"no-permission"|"error";
export type NotifyAttempt={at:number;event:NotificationEvent;outcome:NotifyOutcome;detail?:string};
let lastAttempt:NotifyAttempt|null=null;
export const lastNotifyAttempt=()=>lastAttempt;
const record=(event:NotificationEvent,outcome:NotifyOutcome,detail?:string)=>{lastAttempt={at:Date.now(),event,outcome,detail}};

/** Shows a notification when enabled for that event, permitted, with same-department replies suppressed in focus. force skips the focus and
 * event checks (the settings' "Send a test" button). Clicking it brings the app's tab or window forward. */
export function notify(event:NotificationEvent,title:string,body:string,options:{tag?:string;force?:boolean;
  /** The event belongs to a department the user is not looking at: notified even while the app is in focus, since
   * nothing on screen shows it (only the small badges of the switcher). */
  otherDepartment?:boolean}={}):boolean{
  const prefs=notificationPrefs();
  if(!options.force){
    if(!prefs.enabled){record(event,"off");return false}
    if(!prefs.events[event]){record(event,"event-off");return false}
    if(event==="reply"&&appInFocus()&&!options.otherDepartment){record(event,"in-focus");return false}
    // Desktop app with the window hidden to the tray or minimized: the engine notifies approvals and flow ends itself
    // (src-tauri/src/background.rs), so the page stays quiet and nothing shows twice.
    if(isTauri()&&document.visibilityState==="hidden"){record(event,"engine");return false}
  }
  if(!options.force)markTab(event);
  if(notificationSupport()!=="granted"){record(event,"no-permission",String(typeof window!=="undefined"&&"Notification" in window?window.Notification.permission:"unsupported"));return false}
  try{
    const tag=options.tag??event;
    // A same-tag notification replaces the previous one silently unless renotify is set. The previous one is NOT closed
    // by hand: Chrome derives the notification id from origin + tag, so a late close() could dismiss the new toast.
    // Sound only for the end of a flow, a failure and an approval. Desktop app: the OS notification plays its own system
    // sound (the plugin passes `sound` on). Browser: the notification is made silent and a generated tone plays instead.
    const kind=options.force?null:soundToPlay(prefs,event);
    const sound=kind&&isTauri()?{sound:NATIVE_SOUNDS[desktopOs(navigator.userAgent)][kind]}:{};
    // Tauri resolves the installed app icon. Only browsers accept the inline PNG.
    const n=new window.Notification(title||"Sheansuke Agents",{...(!isTauri()?{icon:faviconUrl}:{}),body:body.slice(0,240),tag,renotify:true,...(kind&&!isTauri()?{silent:true}:{}),...sound} as unknown as NotificationOptions) as Notification|undefined;
    if(kind&&!isTauri())playTone(kind);
    if(n){
      n.onshow=()=>{console.debug("[notify] shown",tag);record(event,"shown")};
      n.onerror=()=>{console.warn("[notify] the browser or the OS refused to show",tag,"permission:",window.Notification.permission);record(event,"error","the browser or the system refused it")};
      if("onclick" in n)n.onclick=()=>{try{window.focus();n.close?.()}catch{/* already gone */}};
    }
    record(event,"sent");
    return true;
  }catch(error){console.warn("[notify] could not create the notification",error);record(event,"error",error instanceof Error?error.message:String(error));return false}
}

/** The settings' test: asks the permission first when it was never decided (call it from a click), then shows a notification
 * with a tag of its own (so nothing replaces it) and waits briefly to learn whether the browser really showed it.
 * "unconfirmed": created without error but no "show" event: the system may be muting it (Focus assist / Do not disturb). */
export async function sendTestNotification(title:string,body:string):Promise<"shown"|"unconfirmed"|"error"|"denied"|"unsupported">{
  if(notificationSupport()==="unsupported")return "unsupported";
  if(notificationSupport()==="default"&&await requestNotificationPermission()!=="granted")return notificationSupport()==="denied"?"denied":"unsupported";
  if(notificationSupport()!=="granted")return "denied";
  return new Promise(resolve=>{
    let done=false;const finish=(result:"shown"|"unconfirmed"|"error")=>{if(!done){done=true;resolve(result)}};
    try{
      const withSound=notificationPrefs().sound;
      const n=new window.Notification(title,{...(!isTauri()?{icon:faviconUrl}:{}),body,tag:`test-${Date.now()}`,...(withSound&&isTauri()?{sound:NATIVE_SOUNDS[desktopOs(navigator.userAgent)].done}:{}),...(withSound&&!isTauri()?{silent:true}:{})} as NotificationOptions);
      if(withSound&&!isTauri())playTone("done");
      n.onshow=()=>{record("reply","shown","test");finish("shown")};
      n.onerror=()=>{record("reply","error","test");finish("error")};
      window.setTimeout(()=>finish("unconfirmed"),3000);
    }catch(error){record("reply","error",error instanceof Error?error.message:String(error));finish("error")}
  });
}

/** One line of plain text from chat Markdown, for a notification body. */
export function plainExcerpt(text:string,language:"es"|"en",max=160):string{
  const flat=text.replace(/```[\s\S]*?```/g,language==="es"?" [código] ":" [code] ").replace(/`([^`]*)`/g,"$1").replace(/!?\[([^\]]*)\]\([^)]*\)/g,"$1").replace(/[*_>#~|]+/g,"").replace(/\s+/g," ").trim();
  return flat.length>max?flat.slice(0,max-1).trimEnd()+"…":flat;
}
