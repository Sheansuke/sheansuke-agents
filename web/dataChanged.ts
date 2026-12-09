import {useEffect,useRef} from "react";

/** The engine reported that agents, departments, flows or skills changed (an outside tool through the MCP, an Apply, another window).
 *  Lists that hold their own copy listen to it and reload, so nothing needs a manual refresh. */
const EVENT="sheansuke-data-changed";
export const announceDataChanged=()=>window.dispatchEvent(new Event(EVENT));
export function useDataChanged(onChange:()=>void){
  const latest=useRef(onChange);latest.current=onChange;
  useEffect(()=>{const handler=()=>latest.current();window.addEventListener(EVENT,handler);return()=>window.removeEventListener(EVENT,handler)},[]);
}
