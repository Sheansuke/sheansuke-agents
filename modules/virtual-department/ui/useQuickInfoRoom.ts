import {useEffect,useRef,useState} from "react";
import type {RefObject} from "react";

/** Height assumed for the Quick info panel before it has been shown once (two compact cards plus the gap above them). */
const ESTIMATE=150;
const WIDE="(min-width: 761px)";
const HYSTERESIS=16;
const px=(value:string)=>Number.parseFloat(value)||0;

/** Is there room left over under the scene for the Quick info panel? It only reads sizes: it never changes the scene's minimum height or its resizing.
 *  Room = what the office column has beyond the scene's own content (the desks with their notices) and its other parts. A scene the person sized
 *  by hand keeps the height they chose, so only the space below it counts. Narrow windows never show the panel: the office comes first. */
export function useQuickInfoRoom({office,scene,quickRef,enabled,sized}:{office:HTMLElement|null;scene:HTMLElement|null;quickRef:RefObject<HTMLElement|null>;enabled:boolean;sized:boolean}):boolean{
  const [fits,setFits]=useState(false);
  const shown=useRef(false);
  const tallest=useRef(ESTIMATE);
  useEffect(()=>{
    const floor=scene?.querySelector<HTMLElement>(".department-floor")??null;
    if(!enabled||!office||!scene||!floor){shown.current=false;setFits(false);return}
    const wide=window.matchMedia(WIDE);
    let frame=0;
    const measure=()=>{
      frame=0;
      if(!wide.matches){shown.current=false;setFits(false);return}
      const quick=quickRef.current;
      if(quick&&quick.offsetHeight)tallest.current=Math.max(tallest.current,quick.offsetHeight+px(getComputedStyle(quick).marginTop));
      const style=getComputedStyle(office);
      const inner=office.clientHeight-px(style.paddingTop)-px(style.paddingBottom);
      // The scene counts as its natural size (wall plus the lowest desk) unless the person sized it.
      const floorBox=floor.getBoundingClientRect();
      let lowest=0;
      floor.querySelectorAll<HTMLElement>(":scope > :is(.department-desks) > *").forEach(el=>{lowest=Math.max(lowest,el.getBoundingClientRect().bottom)});
      const floorPad=px(getComputedStyle(floor.querySelector(".department-desks:not(.coordinator-desks)")??floor).paddingBottom);
      const slack=sized||!lowest?0:Math.max(0,floorBox.height-(lowest-floorBox.top+floorPad));
      let used=0;
      for(const child of Array.from(office.children) as HTMLElement[]){
        if(child===quick)continue;
        const box=getComputedStyle(child);
        used+=child.getBoundingClientRect().height+px(box.marginTop)+px(box.marginBottom);
      }
      const spare=inner-(used-slack);
      const next=spare>=tallest.current+(shown.current?0:HYSTERESIS);
      shown.current=next;
      setFits(next);
    };
    const schedule=()=>{if(!frame)frame=requestAnimationFrame(measure)};
    const sizes=new ResizeObserver(schedule);
    sizes.observe(office);sizes.observe(scene);sizes.observe(floor);
    if(quickRef.current)sizes.observe(quickRef.current);
    const changes=new MutationObserver(schedule);
    changes.observe(floor,{childList:true,subtree:true});
    wide.addEventListener("change",schedule);
    schedule();
    return()=>{if(frame)cancelAnimationFrame(frame);sizes.disconnect();changes.disconnect();wide.removeEventListener("change",schedule)};
  },[office,scene,quickRef,enabled,sized,fits]);
  return fits;
}
