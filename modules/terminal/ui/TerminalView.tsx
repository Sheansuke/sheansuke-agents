import {useEffect,useRef,useState} from "react";
import {Terminal,type ITheme} from "@xterm/xterm";
import {FitAddon} from "@xterm/addon-fit";
import "@xterm/xterm/css/xterm.css";
import {connect,type TerminalInfo,type TerminalLink} from "./api";
import type {TerminalText} from "./text";

const LIGHT:ITheme={background:"#f8fafb",foreground:"#202d3a",cursor:"#087887",cursorAccent:"#f8fafb",selectionBackground:"#087887",selectionForeground:"#ffffff",
  black:"#202d3a",red:"#b42318",green:"#2c7a3f",yellow:"#8a6100",blue:"#1d5fae",magenta:"#8b3a9e",cyan:"#087887",white:"#d5dde3",
  brightBlack:"#536574",brightRed:"#d92d20",brightGreen:"#3a9b52",brightYellow:"#a87a00",brightBlue:"#2f75cc",brightMagenta:"#a44db8",brightCyan:"#0a96a8",brightWhite:"#ffffff"};
const DARK:ITheme={background:"#0b1222",foreground:"#e2e8f0",cursor:"#22d3ee",cursorAccent:"#0b1222",selectionBackground:"#155e75",
  black:"#1e293b",red:"#f87171",green:"#4ade80",yellow:"#facc15",blue:"#60a5fa",magenta:"#c084fc",cyan:"#22d3ee",white:"#cbd5e1",
  brightBlack:"#64748b",brightRed:"#fca5a5",brightGreen:"#86efac",brightYellow:"#fde047",brightBlue:"#93c5fd",brightMagenta:"#d8b4fe",brightCyan:"#67e8f9",brightWhite:"#f8fafc"};
const windows=typeof navigator!=="undefined"&&/win/i.test(navigator.userAgent)&&!/darwin|mac/i.test(navigator.userAgent);

/** One terminal's screen. It stays mounted while hidden (other terminal or tab selected) so its scrollback and
 * connection survive; `visible` tells it when to measure and take focus. */
export function TerminalView({terminal,visible,dark,text,label,onEnded}:{terminal:TerminalInfo;visible:boolean;dark:boolean;text:TerminalText;label:string;onEnded:()=>void}){
  const ended=useRef(onEnded);ended.current=onEnded;
  const host=useRef<HTMLDivElement>(null);
  const xterm=useRef<Terminal|null>(null);
  const fit=useRef<FitAddon|null>(null);
  const link=useRef<TerminalLink|null>(null);
  const [lost,setLost]=useState(false);
  // connection: bumped to reconnect; retries: failed reconnections in a row (reset when output arrives).
  const [connection,setConnection]=useState(0);
  const [retries,setRetries]=useState(0);
  const visibleRef=useRef(visible);visibleRef.current=visible;

  // The xterm instance lives as long as the view.
  useEffect(()=>{
    const term=new Terminal({fontFamily:'"Cascadia Mono", Consolas, "DejaVu Sans Mono", monospace',fontSize:13,lineHeight:1.15,scrollback:5000,cursorBlink:!window.matchMedia("(prefers-reduced-motion: reduce)").matches,
      theme:dark?DARK:LIGHT,allowProposedApi:false,...(windows?{windowsPty:{backend:"conpty" as const}}:{})});
    const addon=new FitAddon();
    term.loadAddon(addon);
    term.open(host.current!);
    if(visibleRef.current&&host.current?.offsetParent)try{addon.fit()}catch{/* not laid out yet */}
    // Ctrl+C copies when there is a selection (otherwise it interrupts, as in any terminal); Ctrl+V pastes via the browser.
    term.attachCustomKeyEventHandler(event=>{
      if(event.type==="keydown"&&event.ctrlKey&&!event.shiftKey&&event.key.toLowerCase()==="c"&&term.hasSelection()){void navigator.clipboard?.writeText(term.getSelection()).catch(()=>{});term.clearSelection();return false}
      if(event.type==="keydown"&&event.ctrlKey&&!event.shiftKey&&event.key.toLowerCase()==="v")return false;
      return true;
    });
    term.onData(data=>link.current?.send(data));
    term.onResize(({cols,rows})=>link.current?.resize(cols,rows));
    xterm.current=term;fit.current=addon;
    const observer=new ResizeObserver(()=>{if(visibleRef.current&&host.current?.offsetParent)try{addon.fit()}catch{/* not laid out yet */}});
    observer.observe(host.current!);
    return ()=>{observer.disconnect();term.dispose();xterm.current=null;fit.current=null};
  },[]);

  useEffect(()=>{if(xterm.current)xterm.current.options.theme=dark?DARK:LIGHT},[dark]);

  // (Re)attaches: the engine sends the history first, so the screen is reset before it.
  useEffect(()=>{
    const term=xterm.current;if(!term)return;
    let fresh=true;
    setLost(false);
    const size=host.current?.offsetParent?{cols:term.cols,rows:term.rows}:null;
    const current=connect(terminal.id,size,event=>{
      if(fresh){
        term.reset();fresh=false;setRetries(0);
      }
      if(event.t==="o")term.write(event.d);
      else if(event.t==="x"){term.write(`\r\n\x1b[2m${text.endedLine(event.code)}\x1b[0m\r\n`);ended.current()}
      else if(event.t==="lag"){current.close();setConnection(c=>c+1)}
    },()=>setLost(true));
    link.current=current;
    return ()=>{current.close();if(link.current===current)link.current=null};
  },[terminal.id,connection]);

  // Reconnect by itself a few times (engine restarted, socket dropped); then offer a button.
  useEffect(()=>{
    if(!lost||!terminal.running||retries>=3)return;
    const timer=setTimeout(()=>{setRetries(r=>r+1);setConnection(c=>c+1)},1000*(retries+1));
    return ()=>clearTimeout(timer);
  },[lost,retries,terminal.running]);

  useEffect(()=>{
    if(!visible)return;
    const frame=requestAnimationFrame(()=>{try{fit.current?.fit()}catch{/* hidden */}xterm.current?.focus()});
    return ()=>cancelAnimationFrame(frame);
  },[visible]);

  return <div className="terminal-view" hidden={!visible}>
    {lost&&terminal.running&&<p className="terminal-lost" role="status">{retries<3?text.reconnecting:text.disconnected}{retries>=3&&<button type="button" className="compact" onClick={()=>{setRetries(0);setConnection(c=>c+1)}}>{text.retry}</button>}</p>}
    <div ref={host} className="terminal-screen" role="region" aria-label={label}/>
  </div>;
}
