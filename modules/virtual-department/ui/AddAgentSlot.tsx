import React,{useEffect,useLayoutEffect,useRef,useState} from "react";
import {PROVIDERS,type Language,type Provider} from "../../../web/types";
import {createPortal} from "react-dom";
import {usePopover} from "../../../web/popover";

/** Shortcut to create an agent in the department the scene shows: one dashed, translucent frame at the end of the row of
 * desks (the same retro look as the coordinator's empty space; it reuses its classes). The form is the one of Settings, not a
 * second way of creating agents: `onAdd` is the same action. */
const providerNames:Record<Provider,string>={codex:"Codex",claude:"Claude",antigravity:"Antigravity"};
const copy={
  es:{add:"Agregar agente",hint:"Un escritorio más en este departamento",title:"Agregar un agente a este departamento",menu:"Agregar un agente",name:"Nombre",provider:"Proveedor",create:"Crear agente",cancel:"Cancelar",
    nameHelp:"1 a 24 letras, números, espacios, _ o -.",nameTaken:"Ese nombre ya se usa en este departamento",busy:"Hay un flujo sin terminar: espera a que termine para agregar agentes."},
  en:{add:"Add agent",hint:"One more desk in this department",title:"Add an agent to this department",menu:"Add an agent",name:"Name",provider:"Provider",create:"Create agent",cancel:"Cancel",
    nameHelp:"1 to 24 letters, numbers, spaces, _ or -.",nameTaken:"That name is already used in this department",busy:"A flow is unfinished: wait for it to end before adding agents."},
};

export function AddAgentSlot({language,disabled,locked,validName,nameTaken,onAdd}:{language:Language;disabled?:boolean;locked?:boolean;validName:(name:string)=>boolean;nameTaken:(name:string)=>boolean;onAdd:(name:string,provider:Provider)=>Promise<boolean>}){
  const c=copy[language];
  const menu=usePopover();
  const [name,setName]=useState("");
  const [provider,setProvider]=useState<Provider>("codex");
  const [invalid,setInvalid]=useState(false);
  const [working,setWorking]=useState(false);
  const input=useRef<HTMLInputElement>(null);
  const [place,setPlace]=useState<React.CSSProperties>({});
  const blocked=!!disabled||!!locked||working;
  // The scene clips what overflows it, so the form is fixed to the window next to the frame (below it, or above with more room).
  useLayoutEffect(()=>{
    if(!menu.open)return;
    function position(){
      const box=menu.trigger.current?.getBoundingClientRect();if(!box)return;
      const below=window.innerHeight-box.bottom-12,above=box.top-12;
      const up=below<280&&above>below;
      const left=Math.max(8,Math.min(box.left,window.innerWidth-330));
      const maxHeight=Math.max(180,Math.min(440,up?above:below));
      setPlace(up?{position:"fixed",left,top:"auto",bottom:window.innerHeight-box.top+4,maxHeight}:{position:"fixed",left,top:box.bottom+4,bottom:"auto",maxHeight});
    }
    position();window.addEventListener("resize",position);window.addEventListener("scroll",position,true);
    return()=>{window.removeEventListener("resize",position);window.removeEventListener("scroll",position,true)};
  },[menu.open]);
  useEffect(()=>{if(!menu.open){setInvalid(false)}},[menu.open]);
  useEffect(()=>{if(locked&&menu.open)menu.close(false)},[locked]);
  async function submit(e:React.FormEvent){
    e.preventDefault();if(blocked)return;
    const clean=name.trim();
    if(!validName(clean)||nameTaken(clean)){setInvalid(true);input.current?.focus();return}
    setWorking(true);
    try{if(await onAdd(clean,provider)){setName("");setInvalid(false);menu.close(false)}}finally{setWorking(false)}
  }
  return <div className="coordinator-slot add-agent-slot">
    <button ref={menu.trigger} type="button" className="coordinator-slot-button" aria-haspopup="dialog" aria-expanded={menu.open} disabled={locked} title={locked?c.busy:c.title} onClick={()=>menu.setOpen(!menu.open)}>
      <span className="coordinator-slot-plus" aria-hidden="true">+</span>
      <strong>{c.add}</strong>
      <small>{locked?c.busy:c.hint}</small>
    </button>
    {menu.open&&createPortal(<div ref={menu.panel} className="popover-menu coordinator-slot-menu" role="dialog" style={{...place,zIndex:1000}} aria-label={c.menu} onKeyDown={menu.onPanelKeyDown}>
      <form className="department-switcher-create coordinator-slot-form" onSubmit={e=>void submit(e)}>
        <label htmlFor="add-agent-name">{c.name}</label>
        <input id="add-agent-name" ref={input} data-autofocus value={name} maxLength={24} aria-invalid={invalid} aria-describedby="add-agent-help" onChange={e=>{setName(e.target.value);setInvalid(false)}}/>
        <small id="add-agent-help" className={invalid?"error":undefined}>{invalid?(nameTaken(name.trim())?c.nameTaken:c.nameHelp):c.nameHelp}</small>
        <label>{c.provider}<select value={provider} onChange={e=>setProvider(e.target.value as Provider)}>{PROVIDERS.map(id=><option key={id} value={id}>{providerNames[id]}</option>)}</select></label>
        <span className="inline-actions"><button type="submit" className="compact" disabled={blocked||!name.trim()}>{c.create}</button><button type="button" className="alt compact" onClick={()=>menu.close()}>{c.cancel}</button></span>
      </form>
    </div>,document.body)}
  </div>;
}
