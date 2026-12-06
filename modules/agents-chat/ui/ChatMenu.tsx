import {useEffect,useRef,useState,type ReactNode} from "react";

/** checked: a choice (menuitemradio) of the group named by `group`; done: note shown after a successful action. */
export type ChatMenuItem={id:string;label:string;disabled?:boolean;run:()=>Promise<boolean>|boolean;done?:string;checked?:boolean;group?:string};

/** The chat's "⋯" menu (first item: copy the whole chat). Closes on Escape, outside click or after an action. */
export function ChatMenu({label,items,footer}:{label:string;items:ChatMenuItem[];footer?:ReactNode}){
  const [open,setOpen]=useState(false);
  const [note,setNote]=useState("");
  const box=useRef<HTMLDivElement>(null);
  const button=useRef<HTMLButtonElement>(null);
  const first=useRef<HTMLButtonElement>(null);
  useEffect(()=>{
    if(!open)return;
    first.current?.focus();
    const away=(e:PointerEvent)=>{if(box.current&&!box.current.contains(e.target as Node))setOpen(false)};
    document.addEventListener("pointerdown",away);
    return ()=>document.removeEventListener("pointerdown",away);
  },[open]);
  useEffect(()=>{if(!note)return;const timer=window.setTimeout(()=>setNote(""),2000);return ()=>clearTimeout(timer)},[note]);
  return <div className="chat-menu" ref={box} onKeyDown={e=>{if(e.key==="Escape"&&open){e.preventDefault();setOpen(false);button.current?.focus()}}}>
    <button ref={button} type="button" className="chat-menu-button" aria-haspopup="menu" aria-expanded={open} aria-label={label} title={label} onClick={()=>setOpen(!open)}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="5" cy="12" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="19" cy="12" r="1.8"/></svg>
    </button>
    <span className="chat-menu-note" role="status" aria-live="polite">{note}</span>
    {open&&<div className="chat-menu-list" role="menu" aria-label={label}
      onKeyDown={e=>{if(e.key!=="ArrowDown"&&e.key!=="ArrowUp")return;e.preventDefault();const all=[...e.currentTarget.querySelectorAll<HTMLButtonElement>("[role^=menuitem]:not(:disabled)")];const at=all.indexOf(document.activeElement as HTMLButtonElement);all[(at+(e.key==="ArrowDown"?1:-1)+all.length)%all.length]?.focus()}}>
      {items.map((item,i)=><div key={item.id} className="chat-menu-entry">
        {item.group&&item.group!==items[i-1]?.group&&<div className="chat-menu-group" role="presentation">{item.group}</div>}
        {!item.group&&i>0&&items[i-1].group&&<div className="chat-menu-separator" role="separator"/>}
        <button ref={i===0?first:undefined} type="button" role={item.checked===undefined?"menuitem":"menuitemradio"} aria-checked={item.checked} disabled={item.disabled}
          onClick={async()=>{setOpen(false);button.current?.focus();const ok=await item.run();if(ok&&item.done)setNote(item.done)}}>
          {item.checked!==undefined&&<span className="chat-menu-check" aria-hidden="true">{item.checked?"●":"○"}</span>}{item.label}
        </button>
      </div>)}
      {footer&&<div className="chat-menu-footer">{footer}</div>}
    </div>}
  </div>;
}
