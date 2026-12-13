import {useEffect,useMemo,useRef,useState} from "react";
import {useJoyride,type Step} from "react-joyride";
import type {Language} from "./types";

const DISMISSED_KEY="app-tour-dismissed-v1";
export type AppTourStep="departments"|"add-agent"|"coordinator"|"chats"|"tasks"|"files"|"mcp";

async function prepareMcpTourAnchor(){
  const deadline=Date.now()+2500;
  let control=document.querySelector<HTMLElement>("#ib-switch");
  while(!control&&Date.now()<deadline){
    await new Promise<void>(resolve=>window.setTimeout(resolve,100));
    control=document.querySelector<HTMLElement>("#ib-switch");
  }
  const target=control??document.querySelector<HTMLElement>("#ib-title");
  target?.scrollIntoView({block:"center",inline:"nearest",behavior:"auto"});
  await new Promise<void>(resolve=>requestAnimationFrame(()=>requestAnimationFrame(()=>resolve())));
  if(!target)return null;
  let anchor=document.getElementById("app-tour-mcp-anchor");
  if(!anchor){anchor=document.createElement("span");anchor.id="app-tour-mcp-anchor";anchor.setAttribute("aria-hidden","true");document.body.append(anchor)}
  const rect=target.getBoundingClientRect();
  Object.assign((anchor as HTMLElement).style,{position:"fixed",left:`${rect.left}px`,top:`${rect.top}px`,width:`${rect.width}px`,height:`${rect.height}px`,opacity:"0",pointerEvents:"none",zIndex:"-1"});
  return anchor as HTMLElement;
}

const copy={
  es:{
    steps:[
      ["Departamentos","Cambia de departamento para organizar equipos y proyectos distintos."],
      ["Agentes flexibles","Pulsa este espacio para agregar un agente al departamento: puedes crear uno o traerlo desde el lobby y elegir proveedor. Luego configuras modelo y nivel de pensamiento en sus opciones o en el chat."],
      ["Coordinador","El coordinador entiende tu petición, propone quién participa y cómo trabajar. Tú revisas el plan antes de empezar, salvo que el modo automático esté activado."],
      ["Chat general y privado","Habla con el coordinador en el chat general o menciona a un agente. También puedes abrir su conversación privada y elegir modelo y nivel de pensamiento."],
      ["Tasks y tablero","Sigue planes y ejecuciones en curso, pendientes o terminadas. El tablero agrupa las tareas por estado; desde aquí no se arrastran ni se crean tareas nuevas."],
      ["Archivos del departamento","Explora los archivos y abre las pestañas Cambios, Worktrees y Fuentes para revisar el trabajo y el contexto del proyecto."],
      ["MCP de Sheansuke Agents","TIP 🤫: Pídele a otra herramienta compatible que migre aquí la estructura de tu equipo por MCP: departamentos, agentes, instrucciones y skills."],
    ] as const,
    next:"Siguiente",back:"Atrás",skip:"Omitir recorrido",close:"Cerrar recorrido",last:"Listo",progress:"Siguiente · {current}/{total}",
  },
  en:{
    steps:[
      ["Departments","Switch departments to organize different teams and projects."],
      ["Flexible agents","Use this space to add an agent to the department: create one or bring one from the lobby, then choose its provider. Set its model and thinking level later in its options or in chat."],
      ["Coordinator","The coordinator reads your request and proposes who should take part and how to work. You review the plan before it starts, unless automatic mode is on."],
      ["General and private chats","Talk to the coordinator in general chat or mention an agent. You can also open a private conversation and choose the model and thinking level."],
      ["Tasks and Board","Follow plans and runs that are waiting, active, or finished. Board groups tasks by status; it does not support dragging or creating tasks."],
      ["Department files","Browse files and open Changes, Worktrees, and Sources to review project work and context."],
      ["Sheansuke Agents MCP","TIP 🤫: Ask another compatible tool to migrate your team setup here through MCP: departments, agents, instructions, and skills."],
    ] as const,
    next:"Next",back:"Back",skip:"Skip tour",close:"Close tour",last:"Done",progress:"Next · {current}/{total}",
  },
} as const;

/** A short, non-mutating walkthrough. The app owns panel navigation; Joyride only highlights controls. */
export function AppTour({language,ready,replaySignal,settingsDialog,onPrepareStep,onTourActive}:{language:Language;ready:boolean;replaySignal:number;settingsDialog:HTMLDialogElement|null;onPrepareStep:(step:AppTourStep)=>Promise<void>;onTourActive:(active:boolean)=>void}){
  const text=copy[language];
  const prepare=useRef(onPrepareStep);prepare.current=onPrepareStep;
  const tourActive=useRef(onTourActive);tourActive.current=onTourActive;
  const active=useRef(false);
  const autoAttempted=useRef(false);
  const replayedSignal=useRef(0);
  const [portalToSettings,setPortalToSettings]=useState(false);
  const steps=useMemo<Step[]>(()=>{
    const ids:AppTourStep[]=["departments","add-agent","coordinator","chats","tasks","files","mcp"];
    return ids.map((id,index)=>({id,target:id==="add-agent"?()=>document.querySelector<HTMLElement>('[data-tour="add-agent-slot"]')??document.querySelector<HTMLElement>('[data-tour="add-agent"]'):id==="mcp"?()=>document.getElementById("app-tour-mcp-anchor") as HTMLElement|null:`[data-tour="${id === "tasks" ? "tasks-board" : id === "files" ? "files-tabs" : id}"]`,title:text.steps[index][0],content:text.steps[index][1],placement:id==="mcp"?"left":"bottom",skipBeacon:true,skipScroll:id==="mcp",targetWaitTimeout:2500,before:async()=>{await prepare.current(id);if(id==="mcp")await prepareMcpTourAnchor()}}));
  },[text]);
  const {controls,on,Tour}=useJoyride({
    steps,continuous:true,scrollToFirstStep:false,
    portalElement:portalToSettings?settingsDialog?.querySelector<HTMLElement>("[data-tour-portal]")??undefined:undefined,
    onEvent:data=>setPortalToSettings(data.step?.id==="mcp"&&data.status==="running"),
    locale:{next:text.next,back:text.back,skip:text.skip,close:text.close,last:text.last,nextWithProgress:text.progress},
    options:{primaryColor:"#087b7b",backgroundColor:"var(--surface, #fffdf7)",textColor:"var(--text, #263548)",overlayColor:"#18242b80",spotlightRadius:7,spotlightPadding:7,zIndex:6000,showProgress:true,skipBeacon:true,buttons:["back","skip","primary"],closeButtonAction:"skip",overlayClickAction:false,dismissKeyAction:"close"},
  });
  useEffect(()=>on("tour:end",()=>{document.getElementById("app-tour-mcp-anchor")?.remove();try{localStorage.setItem(DISMISSED_KEY,"1")}catch{/* The tour still works when storage is unavailable. */}if(active.current){active.current=false;tourActive.current(false)}}),[on]);
  useEffect(()=>{
    if(!ready||import.meta.env.MODE==="test"||active.current||autoAttempted.current)return;
    let dismissed=false;try{dismissed=localStorage.getItem(DISMISSED_KEY)==="1"}catch{/* Start once per app session if storage is unavailable. */}
    if(dismissed)return;
    autoAttempted.current=true;active.current=true;onTourActive(true);controls.start();
  },[ready,replaySignal,controls,onTourActive]);
  useEffect(()=>{
    if(replaySignal===0||!ready||replaySignal===replayedSignal.current)return;
    replayedSignal.current=replaySignal;
    active.current=true;onTourActive(true);controls.start();
  },[replaySignal,ready,controls,onTourActive]);
  return Tour;
}
