import {useRef,useState} from "react";
import type {DragEvent} from "react";

/** True only for a drag that carries files from the computer (not text, links or the app's own drags such as the flow order). */
const carriesFiles=(e:DragEvent)=>Array.from(e.dataTransfer?.types??[]).includes("Files");

/**
 * Makes an element accept files dropped from the computer. `over` is true while a file is dragged above it (for the
 * highlight). Spread `props` on the element. Nested enter/leave events are counted so the highlight does not flicker over
 * children. Dropping is always cancelled here (the page must never navigate to the dropped file), `onFiles` runs only when
 * `enabled`. The click-to-choose button stays the keyboard alternative: a drag needs a pointer.
 */
export function useFileDrop({enabled=true,onFiles}:{enabled?:boolean;onFiles:(files:File[])=>void}){
  const [over,setOver]=useState(false);
  const depth=useRef(0);
  const props={
    onDragEnter:(e:DragEvent)=>{if(!carriesFiles(e))return;e.preventDefault();depth.current++;if(enabled)setOver(true)},
    onDragOver:(e:DragEvent)=>{if(!carriesFiles(e))return;e.preventDefault();e.dataTransfer.dropEffect=enabled?"copy":"none"},
    onDragLeave:(e:DragEvent)=>{if(!carriesFiles(e))return;depth.current=Math.max(0,depth.current-1);if(depth.current===0)setOver(false)},
    onDrop:(e:DragEvent)=>{
      if(!carriesFiles(e))return;
      e.preventDefault();e.stopPropagation();depth.current=0;setOver(false);
      if(enabled)onFiles(Array.from(e.dataTransfer.files));
    },
  };
  return {over:over&&enabled,props};
}
