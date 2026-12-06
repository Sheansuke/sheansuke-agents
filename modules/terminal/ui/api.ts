import {Channel,invoke,isTauri} from "@tauri-apps/api/core";

/** A shell detected on this machine (PowerShell, cmd, Git Bash, a WSL distribution…). */
export type Shell={id:string;name:string};
/** A terminal the engine keeps running until the user closes it or the app ends. */
export type TerminalInfo={id:string;name:string;shellId:string;shellName:string;cwd:string;createdAt:number;running:boolean;exitCode?:number|null};
/** What a view receives: output text, the shell's end, or "lag" (it fell behind: reattach to redraw from the history). */
export type TerminalEvent={t:"o";d:string}|{t:"x";code:number|null}|{t:"lag"};

/** Errors carry a "terminal.*" code from both transports. */
const headers={"Content-Type":"application/json","X-Sheansuke-UI":"v1"};
async function fail(r:Response):Promise<Error>{return Error((await r.text()).trim()||"terminal.unknown")}
const asError=(e:unknown)=>e instanceof Error?e:Error(String(e));

export async function shells():Promise<Shell[]>{
  if(isTauri())return invoke("terminal_shells");
  const r=await fetch("/api/terminals/shells");if(!r.ok)throw await fail(r);return r.json();
}
export async function terminals():Promise<TerminalInfo[]>{
  if(isTauri())return invoke("terminals");
  const r=await fetch("/api/terminals");if(!r.ok)throw await fail(r);return r.json();
}
/** Every terminal with its scrollback and screen as plain text (for the .log and copy). May contain secrets. */
export async function terminalTexts():Promise<(TerminalInfo&{text:string})[]>{
  if(isTauri())return invoke<(TerminalInfo&{text:string})[]>("terminal_texts").catch(e=>{throw asError(e)});
  const r=await fetch("/api/terminals/text",{method:"POST",headers});if(!r.ok)throw await fail(r);return r.json();
}
/** Opens a shell in the department's folder (the user folder when there is none). */
export async function createTerminal(shellId:string,departmentId:string|null,cols:number,rows:number):Promise<TerminalInfo>{
  const body={shellId,departmentId,cols,rows};
  if(isTauri())return invoke<TerminalInfo>("terminal_create",{body}).catch(e=>{throw asError(e)});
  const r=await fetch("/api/terminals",{method:"POST",headers,body:JSON.stringify(body)});if(!r.ok)throw await fail(r);return r.json();
}
export async function renameTerminal(id:string,name:string):Promise<TerminalInfo>{
  if(isTauri())return invoke<TerminalInfo>("terminal_rename",{id,name}).catch(e=>{throw asError(e)});
  const r=await fetch("/api/terminals/"+encodeURIComponent(id),{method:"PUT",headers,body:JSON.stringify({name})});if(!r.ok)throw await fail(r);return r.json();
}
export async function closeTerminal(id:string):Promise<void>{
  if(isTauri())return invoke<void>("terminal_close",{id}).catch(e=>{throw asError(e)});
  const r=await fetch("/api/terminals/"+encodeURIComponent(id),{method:"DELETE",headers});if(!r.ok&&r.status!==404)throw await fail(r);
}

/** Live link to one terminal: history first, then output; send() types, resize() reports the view's size. */
export type TerminalLink={send(data:string):void;resize(cols:number,rows:number):void;close():void};

let socketToken:Promise<string>|null=null;
function token():Promise<string>{
  socketToken??=fetch("/api/terminals/token",{method:"POST",headers}).then(async r=>{if(!r.ok)throw await fail(r);return (await r.json()).token as string}).catch(e=>{socketToken=null;throw e});
  return socketToken;
}

/** onClosed: the link ended without close() being called (the engine stopped, the connection dropped). */
/** size: the view's size when it is laid out, so the engine draws the screen for it; null keeps the current size. */
export function connect(id:string,size:{cols:number;rows:number}|null,onEvent:(event:TerminalEvent)=>void,onClosed:()=>void):TerminalLink{
  let closed=false;
  if(isTauri()){
    const channel=new Channel<TerminalEvent>();
    channel.onmessage=event=>{if(!closed)onEvent(event)};
    const attach=invoke<string>("terminal_attach",{id,cols:size?.cols??null,rows:size?.rows??null,onEvent:channel}).catch(()=>{if(!closed)onClosed();return null});
    return {
      send:data=>void invoke("terminal_input",{id,data}).catch(()=>{}),
      resize:(cols,rows)=>void invoke("terminal_resize",{id,cols,rows}).catch(()=>{}),
      close:()=>{closed=true;void attach.then(a=>{if(a)void invoke("terminal_detach",{attach:a})})},
    };
  }
  let socket:WebSocket|null=null;
  const queue:string[]=[];
  const post=(message:object)=>{const text=JSON.stringify(message);if(socket?.readyState===WebSocket.OPEN)socket.send(text);else queue.push(text)};
  token().then(value=>{
    if(closed)return;
    const scheme=location.protocol==="https:"?"wss:":"ws:";
    socket=new WebSocket(`${scheme}//${location.host}/api/terminals/${encodeURIComponent(id)}/socket?token=${encodeURIComponent(value)}${size?`&cols=${size.cols}&rows=${size.rows}`:""}`);
    socket.onopen=()=>{for(const text of queue.splice(0))socket?.send(text)};
    socket.onmessage=e=>{if(!closed&&typeof e.data==="string")onEvent(JSON.parse(e.data) as TerminalEvent)};
    socket.onclose=()=>{if(!closed)onClosed()};
  }).catch(()=>{if(!closed)onClosed()});
  return {
    send:data=>post({t:"i",d:data}),
    resize:(cols,rows)=>post({t:"r",cols,rows}),
    close:()=>{closed=true;socket?.close()},
  };
}
