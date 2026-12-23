/** Notification preferences and sound choice: pure logic (no DOM, no Tauri), so it is unit tested with node --test. */
export type NotificationEvent="reply"|"flowDone"|"flowFailed"|"approval"|"inbound";
export const NOTIFICATION_EVENTS:NotificationEvent[]=["reply","flowDone","flowFailed","approval","inbound"];
export type NotificationPrefs={enabled:boolean;events:Record<NotificationEvent,boolean>;
  /** Show an excerpt of the reply or of the operation; off shows only who and what happened. */
  excerpt:boolean;
  /** Also mark the browser tab (unread counter in the title and a dot on the icon) while the app is not in focus. */
  tab:boolean;
  /** A short distinct tone when a flow finishes, a flow fails or something needs approval (never per step). */
  sound:boolean};

/** Defaults when the user never saved anything: everything on in the desktop app; the browser stays off because it needs
 * a permission prompt the user should start on purpose. */
export function defaultPrefs(desktop:boolean):NotificationPrefs{
  return {enabled:desktop,events:{reply:true,flowDone:true,flowFailed:true,approval:true,inbound:true},excerpt:true,tab:true,sound:true};
}
/** Reads what was saved. Nothing saved (or unreadable) gives the defaults; a saved choice is never overridden, and a field
 * added later (sound) takes its default only when it is missing. */
export function parsePrefs(raw:string|null|undefined,desktop:boolean):NotificationPrefs{
  const base=defaultPrefs(desktop);
  if(!raw)return base;
  try{
    const saved=JSON.parse(raw) as Partial<NotificationPrefs>|null;
    if(!saved||typeof saved!=="object")return base;
    return {enabled:saved.enabled===true,events:{...base.events,...(saved.events??{})},excerpt:saved.excerpt!==false,tab:saved.tab!==false,sound:saved.sound!==false};
  }catch{return base}
}

/** The kinds of notice the user left on, as the engine mirrors them for its own toasts while the window is hidden. */
export function enabledEventNames(prefs:NotificationPrefs):NotificationEvent[]{return NOTIFICATION_EVENTS.filter(e=>prefs.events[e])}

export type SoundKind="done"|"failed"|"approval";
/** Only the end of a flow, a failure and an approval make a sound; replies and notices from other tools stay silent. */
export function soundKindForEvent(event:NotificationEvent):SoundKind|null{
  return event==="flowDone"?"done":event==="flowFailed"?"failed":event==="approval"?"approval":null;
}
/** The tone to play for an event, or null: needs notifications and sound on, and that kind of notice on. */
export function soundToPlay(prefs:NotificationPrefs,event:NotificationEvent):SoundKind|null{
  if(!prefs.enabled||!prefs.sound||!prefs.events[event])return null;
  return soundKindForEvent(event);
}

export type DesktopOs="windows"|"macos"|"linux";
export function desktopOs(userAgent:string):DesktopOs{
  return /Windows/i.test(userAgent)?"windows":/Mac/i.test(userAgent)?"macos":"linux";
}
/** System sounds the OS notification plays in the desktop app (same table as the engine's, modules/background/state.rs). */
export const NATIVE_SOUNDS:Record<DesktopOs,Record<SoundKind,string>>={
  windows:{done:"Mail",failed:"SMS",approval:"Reminder"},
  macos:{done:"Glass",failed:"Basso",approval:"Ping"},
  linux:{done:"complete",failed:"dialog-error",approval:"message-new-instant"},
};
/** Browser tones: [frequency Hz, start s, length s]. Done rises, failed falls and is low, approval is two equal beeps. */
export const TONES:Record<SoundKind,[number,number,number][]>={
  done:[[659,0,0.16],[880,0.17,0.28]],
  failed:[[330,0,0.2],[220,0.22,0.34]],
  approval:[[784,0,0.12],[784,0.2,0.12]],
};
/** Volume-safe default: a quarter of full scale, with a short fade so it does not click. */
export const TONE_VOLUME=0.2;
