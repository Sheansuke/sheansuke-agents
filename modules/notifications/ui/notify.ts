import {isTauri} from "@tauri-apps/api/core";

/** Desktop notifications: the browser's Notification API in local web mode; in the desktop app the Tauri notification
 * plugin replaces window.Notification with a bridge to the system notifications, so the same calls work in both. */
export type NotificationEvent="reply"|"flowDone"|"flowFailed"|"approval";
export const NOTIFICATION_EVENTS:NotificationEvent[]=["reply","flowDone","flowFailed","approval"];
export type NotificationPrefs={enabled:boolean;events:Record<NotificationEvent,boolean>;
  /** Show an excerpt of the reply or of the operation; off shows only who and what happened. */
  excerpt:boolean};
const KEY="department-notifications";
const DEFAULTS:NotificationPrefs={enabled:false,events:{reply:true,flowDone:true,flowFailed:true,approval:true},excerpt:true};
const listeners=new Set<()=>void>();
let cached:NotificationPrefs|null=null;

export function notificationPrefs():NotificationPrefs{
  if(cached)return cached;
  try{const saved=JSON.parse(localStorage.getItem(KEY)??"null") as Partial<NotificationPrefs>|null;
    cached=saved&&typeof saved==="object"?{enabled:saved.enabled===true,events:{...DEFAULTS.events,...(saved.events??{})},excerpt:saved.excerpt!==false}:DEFAULTS;
  }catch{cached=DEFAULTS}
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
export function primeDesktopPermission(){if(isTauri()&&notificationPrefs().enabled&&notificationSupport()!=="granted")void requestNotificationPermission()}

/** True while the user is looking at the app: then nothing is notified (the bubbles and the chat already show it). */
export function appInFocus():boolean{return document.visibilityState==="visible"&&document.hasFocus()}

/** Polling hooks normally pause while the page is hidden; with notifications on they keep checking so an event can be
 * notified. Browsers still slow timers in hidden tabs (Chrome: about once a minute after 5 minutes hidden). */
export function backgroundPollAllowed():boolean{
  if(document.visibilityState==="visible")return true;
  return notificationPrefs().enabled&&notificationSupport()==="granted";
}

/** Shows a notification when enabled for that event, permitted, and the app is not in focus (or the event is from
 * another department). force skips the focus and
 * event checks (the settings' "Send a test" button). Clicking it brings the app's tab or window forward. */
export function notify(event:NotificationEvent,title:string,body:string,options:{tag?:string;force?:boolean;
  /** The event belongs to a department the user is not looking at: notified even while the app is in focus, since
   * nothing on screen shows it (only the small badges of the switcher). */
  otherDepartment?:boolean}={}):boolean{
  const prefs=notificationPrefs();
  if(!options.force&&(!prefs.enabled||!prefs.events[event]||(appInFocus()&&!options.otherDepartment)))return false;
  if(notificationSupport()!=="granted")return false;
  try{
    const n=new window.Notification(title,{body:body.slice(0,240),tag:options.tag??event}) as Notification|undefined;
    if(n&&"onclick" in n)n.onclick=()=>{try{window.focus();n.close?.()}catch{/* already gone */}};
    return true;
  }catch{return false}
}

/** One line of plain text from chat Markdown, for a notification body. */
export function plainExcerpt(text:string,language:"es"|"en",max=160):string{
  const flat=text.replace(/```[\s\S]*?```/g,language==="es"?" [código] ":" [code] ").replace(/`([^`]*)`/g,"$1").replace(/!?\[([^\]]*)\]\([^)]*\)/g,"$1").replace(/[*_>#~|]+/g,"").replace(/\s+/g," ").trim();
  return flat.length>max?flat.slice(0,max-1).trimEnd()+"…":flat;
}
