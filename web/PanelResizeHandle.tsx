import React,{useEffect,useLayoutEffect,useRef,useState} from "react";

/** A visible, frame-batched resize grip for left-anchored side panels. */
export function PanelResizeHandle({panel,minWidth,maxWidth,label,panelId,expanded=false,expandedWidth,collapsedWidth}:{panel:React.RefObject<HTMLElement|null>;minWidth:number;maxWidth:number;label:string;panelId:string;expanded?:boolean;expandedWidth?:number;collapsedWidth?:number}){
  const grip=useRef<HTMLDivElement>(null);
  const drag=useRef<{pointerId:number;startX:number;startWidth:number}|null>(null);
  const frame=useRef<number|null>(null);
  const pending=useRef(0);
  const previousExpanded=useRef(expanded);
  const lastCollapsedWidth=useRef<number|null>(collapsedWidth??null);
  const [value,setValue]=useState(0);
  const limit=()=>Math.max(minWidth,Math.min(maxWidth,window.innerWidth*.96));
  const apply=(width:number)=>{
    const next=Math.round(Math.max(minWidth,Math.min(limit(),width)));
    if(panel.current)panel.current.style.width=`${next}px`;
    if(!expanded)lastCollapsedWidth.current=next;
    grip.current?.setAttribute("aria-valuenow",String(next));
    return next;
  };
  const cancelFrame=()=>{if(frame.current!==null){window.cancelAnimationFrame(frame.current);frame.current=null}};
  const stop=()=>{drag.current=null;cancelFrame();document.documentElement.classList.remove("is-resizing-panel")};
  useLayoutEffect(()=>{const width=panel.current?.getBoundingClientRect().width;if(width){setValue(Math.round(width));if(!expanded)lastCollapsedWidth.current=Math.round(width)}},[panel]);
  useLayoutEffect(()=>{
    if(expanded===previousExpanded.current)return;
    if(expanded)apply(expandedWidth??lastCollapsedWidth.current??minWidth);
    else if(lastCollapsedWidth.current!==null)apply(lastCollapsedWidth.current);
    previousExpanded.current=expanded;
  },[expanded]);
  useEffect(()=>()=>stop(),[]);
  function move(event:React.PointerEvent<HTMLDivElement>){
    const start=drag.current;if(!start||start.pointerId!==event.pointerId)return;
    pending.current=start.startWidth+event.clientX-start.startX;
    if(frame.current===null)frame.current=window.requestAnimationFrame(()=>{frame.current=null;apply(pending.current)});
  }
  function finish(event:React.PointerEvent<HTMLDivElement>){
    const start=drag.current;if(!start||start.pointerId!==event.pointerId)return;
    pending.current=start.startWidth+event.clientX-start.startX;
    cancelFrame();setValue(apply(pending.current));stop();
    if(event.currentTarget.hasPointerCapture(event.pointerId))event.currentTarget.releasePointerCapture(event.pointerId);
  }
  function keyDown(event:React.KeyboardEvent<HTMLDivElement>){
    if(event.key==="ArrowLeft"||event.key==="ArrowRight"||event.key==="Home"||event.key==="End"){
      event.preventDefault();
      const current=panel.current?.getBoundingClientRect().width??value;
      const next=event.key==="Home"?minWidth:event.key==="End"?limit():current+(event.key==="ArrowRight"?32:-32);
      setValue(apply(next));
    }
  }
  return <div ref={grip} className="panel-resize-handle" role="separator" aria-controls={panelId} aria-orientation="vertical" aria-label={label} aria-valuemin={minWidth} aria-valuemax={limit()} aria-valuenow={value||undefined} tabIndex={0}
    onPointerDown={event=>{if(event.button!==0)return;const width=panel.current?.getBoundingClientRect().width;if(!width)return;event.preventDefault();event.currentTarget.setPointerCapture(event.pointerId);drag.current={pointerId:event.pointerId,startX:event.clientX,startWidth:width};pending.current=width;document.documentElement.classList.add("is-resizing-panel")}}
    onPointerMove={move} onPointerUp={finish} onPointerCancel={finish} onLostPointerCapture={stop} onKeyDown={keyDown}/>
}
