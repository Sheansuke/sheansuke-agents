import React,{useEffect,useRef,useState} from "react";

/** Open state for a trigger button and its floating panel: closes on outside pointer or focus, and on Escape (focus returns to the trigger). */
export function usePopover<T extends HTMLElement=HTMLDivElement>({preventScroll=false}:{preventScroll?:boolean}={}){
  const [open,setOpen]=useState(false);
  const trigger=useRef<HTMLButtonElement>(null);
  const panel=useRef<T>(null);
  useEffect(()=>{
    if(!open)return;
    panel.current?.querySelector<HTMLElement>("[data-autofocus],[role^=menuitem]:not(:disabled),input,button:not(:disabled)")?.focus({preventScroll});
    function outside(e:PointerEvent|FocusEvent){const target=e.target;if(target instanceof Node&&!panel.current?.contains(target)&&!trigger.current?.contains(target))setOpen(false)}
    // Escape also closes the panel when its focused control disappeared (for example a row that was just moved).
    function escape(e:KeyboardEvent){if(e.key==="Escape"&&document.activeElement===document.body){e.preventDefault();setOpen(false);trigger.current?.focus()}}
    document.addEventListener("pointerdown",outside);document.addEventListener("focusin",outside);document.addEventListener("keydown",escape);
    return()=>{document.removeEventListener("pointerdown",outside);document.removeEventListener("focusin",outside);document.removeEventListener("keydown",escape)};
  },[open,preventScroll]);
  function close(restoreFocus=true){setOpen(false);if(restoreFocus)trigger.current?.focus()}
  /** Keeps focus inside the panel after an action removed the focused control. */
  function keepFocus(){requestAnimationFrame(()=>{if(document.activeElement===document.body)panel.current?.focus()})}
  /** Attach to the panel: Escape closes it without closing an enclosing dialog. */
  function onPanelKeyDown(e:React.KeyboardEvent){if(e.key==="Escape"){e.preventDefault();e.stopPropagation();close()}}
  return {open,setOpen,close,keepFocus,trigger,panel,onPanelKeyDown};
}

/** Arrow, Home and End keys move focus between the enabled menu items of the element handling the event. */
export function moveMenuFocus(e:React.KeyboardEvent<HTMLElement>){
  if(!["ArrowDown","ArrowUp","Home","End"].includes(e.key))return;
  const items=Array.from(e.currentTarget.querySelectorAll<HTMLElement>("[role^=menuitem]:not(:disabled)"));
  if(!items.length)return;
  e.preventDefault();
  const index=items.indexOf(document.activeElement as HTMLElement);
  const next=e.key==="Home"?0:e.key==="End"?items.length-1:e.key==="ArrowDown"?(index+1)%items.length:(index<=0?items.length-1:index-1);
  items[next].focus();
}
