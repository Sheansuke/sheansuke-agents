/** What closing the window of the desktop app does (stored by the engine, see modules/background/state.rs). */
export const CLOSE_VALUES=["quit","smart","always"] as const;
export type CloseValue=typeof CLOSE_VALUES[number];
export const DEFAULT_CLOSE:CloseValue="smart";

/** Anything the engine does not know reads as the default, never as "always". */
export function parseClose(value:unknown):CloseValue{
  return CLOSE_VALUES.includes(value as CloseValue)?value as CloseValue:DEFAULT_CLOSE;
}

/** Only the desktop app has a window to hide; without a tray (Linux) the window never hides, so only "quit" applies. */
export function selectableClose(trayAvailable:boolean):readonly CloseValue[]{
  return trayAvailable?CLOSE_VALUES:["quit"];
}
