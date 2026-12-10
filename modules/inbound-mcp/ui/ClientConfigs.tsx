import React,{useState} from "react";
import type {Language} from "../../../web/types";
import {testInbound} from "./api";
import type {InboundCheck} from "./api";
import {SERVER_NAME,TOKEN_PLACEHOLDER,clientExamples,maskSecret} from "./logic";
import type {InboundConfig} from "./types";

const copy={
  es:{
    title:"Conectar una herramienta (configuración lista para copiar)",
    copy:"Copiar",copied:"Copiado",
    tabs:{claude:"Claude Code",codex:"Codex",antigravity:"Antigravity",desktop:"Claude Desktop",generic:"Otro (JSON)"},
    where:{
      claude:"Pégalo en una terminal. Añade el servidor a Claude Code con la llave en una cabecera.",
      codex:"Guarda la llave en una variable de entorno (así no queda en config.toml), abre una terminal NUEVA y reinicia Codex. O pega el bloque TOML en ~/.codex/config.toml.",
      antigravity:"Pégalo en ~/.gemini/config/mcp_config.json (o en .agents/mcp_config.json de un proyecto) y reinicia Antigravity.",
      desktop:"Claude Desktop no puede usar una dirección local directamente: usa el puente mcp-remote (necesita Node.js). Pégalo en claude_desktop_config.json (Windows: %APPDATA%\\Claude, macOS: ~/Library/Application Support/Claude) y reinicia Claude Desktop.",
      generic:"Para cualquier cliente MCP con transporte HTTP y cabeceras: dirección y cabecera Authorization.",
    },
    unconfirmed:"Sin confirmar: las opciones de mcp-remote salen del README del proyecto (de terceros) y no se probaron de punta a punta con Claude Desktop. Si falla, prueba primero «Probar la conexión» de abajo: eso verifica el servidor, no el puente.",
    tomlNote:"Codex (TOML)",
    psNote:"Windows PowerShell",unixNote:"macOS / Linux",
    placeholder:(n:string)=>`Esta llave ya existe y la app no guarda su texto: reemplaza ${n} por tu llave, o renuévala para ver una nueva.`,
    masked:"En pantalla la llave aparece tapada; el botón Copiar copia la llave real.",
    access:{none:"Acceso de esta llave: solo tareas. Puede listar departamentos y dejar peticiones en la bandeja; no ve agentes ni flujos.",read:"Acceso de esta llave: lectura. Además de las tareas, puede leer agentes, instrucciones, flujo y coordinador. No cambia nada.",write:"Acceso de esta llave: escritura. Puede crear departamentos/agentes VACÍOS y proponer cambios; nada se aplica hasta que pulses Aplicar en Tareas."} as Record<string,string>,
    test:"Probar la conexión",testing:"Probando…",
    ok:(n:number,ms:number)=>`Conexión correcta: el servidor aceptó la llave y ofrece ${n} herramientas (${ms} ms). Esto prueba el servidor, no la configuración de cada herramienta.`,
    down:"Nadie escucha en ese puerto: enciende el interruptor y revisa el puerto.",
    results:{unauthorized:"El servidor respondió 401: la llave no es válida (revocada o renovada).",stopped:"El servidor está parado (503). Vuelve a encender el interruptor.",refused:"El servidor rechazó la petición (403: dirección u origen no permitidos).",badAnswer:"El servidor respondió algo que no es MCP.",unreachable:"No se pudo conectar con el servidor (tiempo agotado o error de red)."} as Record<string,string>,
    testNeedsToken:"Para probar con una llave, pruébalo justo después de crearla o renovarla (la app no guarda su texto).",
    portOnly:"Probar el puerto",portOk:(ms:number)=>`El puerto responde (${ms} ms), pero sin llave no se probó el acceso.`,
  },
  en:{
    title:"Connect a tool (copy-ready configuration)",
    copy:"Copy",copied:"Copied",
    tabs:{claude:"Claude Code",codex:"Codex",antigravity:"Antigravity",desktop:"Claude Desktop",generic:"Other (JSON)"},
    where:{
      claude:"Paste it in a terminal. It adds the server to Claude Code with the token in a header.",
      codex:"Save the token in an environment variable (so it is not in config.toml), open a NEW terminal and restart Codex. Or paste the TOML block into ~/.codex/config.toml.",
      antigravity:"Paste it into ~/.gemini/config/mcp_config.json (or a project's .agents/mcp_config.json) and restart Antigravity.",
      desktop:"Claude Desktop cannot use a local address directly: it uses the mcp-remote bridge (needs Node.js). Paste it into claude_desktop_config.json (Windows: %APPDATA%\\Claude, macOS: ~/Library/Application Support/Claude) and restart Claude Desktop.",
      generic:"For any MCP client with HTTP transport and headers: the address and an Authorization header.",
    },
    unconfirmed:"Unconfirmed: the mcp-remote options come from the project's README (third party) and were not tested end to end with Claude Desktop. If it fails, run “Test the connection” below first: it checks the server, not the bridge.",
    tomlNote:"Codex (TOML)",
    psNote:"Windows PowerShell",unixNote:"macOS / Linux",
    placeholder:(n:string)=>`This token already exists and the app does not keep its text: replace ${n} with your token, or rotate it to see a new one.`,
    masked:"On screen the token is hidden; the Copy button copies the real token.",
    access:{none:"This token's access: tasks only. It can list departments and leave requests in the Inbox; it cannot see agents or flows.",read:"This token's access: read. Besides tasks, it can read agents, instructions, flow and coordinator. It changes nothing.",write:"This token's access: write. It can create EMPTY departments/agents and propose changes; nothing is applied until you press Apply in Tasks."} as Record<string,string>,
    test:"Test the connection",testing:"Testing…",
    ok:(n:number,ms:number)=>`Connection OK: the server accepted the token and offers ${n} tools (${ms} ms). This tests the server, not each tool's own configuration.`,
    down:"Nothing is listening on that port: turn the switch on and check the port.",
    results:{unauthorized:"The server answered 401: the token is not valid (revoked or rotated).",stopped:"The server is stopped (503). Turn the switch on again.",refused:"The server refused the request (403: address or origin not allowed).",badAnswer:"The server answered something that is not MCP.",unreachable:"Could not reach the server (timeout or network error)."} as Record<string,string>,
    testNeedsToken:"To test with a token, do it right after creating or rotating it (the app does not keep its text).",
    portOnly:"Test the port",portOk:(ms:number)=>`The port answers (${ms} ms), but without a token access was not tested.`,
  },
};
type Tab="claude"|"codex"|"antigravity"|"desktop"|"generic";
const TABS:Tab[]=["claude","codex","antigravity","desktop","generic"];

function CopyBlock({label,text,shown,c}:{label:string;text:string;shown:string;c:typeof copy.es}){
  const [done,setDone]=useState(false);
  return <div className="ib-example"><span className="ib-example-head"><b>{label}</b>
    <button type="button" className="alt compact" aria-label={`${c.copy}: ${label}`} onClick={()=>{void navigator.clipboard?.writeText(text).then(()=>{setDone(true);window.setTimeout(()=>setDone(false),1800)}).catch(()=>{})}}>{done?c.copied:c.copy}</button></span>
    <pre tabIndex={0}>{shown}</pre></div>;
}

/** Copy-ready connection snippets per client for the inbound MCP. `secret` is the token text only right after creating or rotating a token (then the
 *  snippets carry the real token, shown masked, and "Test the connection" can use it); otherwise a placeholder stands in and the test only checks the port. */
export function ClientConfigs({language,url,secret,config}:{language:Language;url:string;secret:string|null;config:InboundConfig}){
  const c=copy[language];
  const [tab,setTab]=useState<Tab>("claude");
  const [busy,setBusy]=useState(false);
  const [message,setMessage]=useState<{text:string;ok:boolean}|null>(null);
  const real=secret??TOKEN_PLACEHOLDER;
  const ex=clientExamples(url,real);
  const toml=`[mcp_servers.${SERVER_NAME}]\nurl = "${url}"\nbearer_token_env_var = "SHEANSUKE_MCP_TOKEN"`;
  const show=(t:string)=>maskSecret(t,secret??"");
  const blocks:Record<Tab,{label:string;text:string}[]>={
    claude:[{label:"Claude Code",text:ex.claude}],
    codex:[{label:`Codex · ${c.psNote}`,text:ex.codexWindows},{label:`Codex · ${c.unixNote}`,text:ex.codexUnix},{label:c.tomlNote,text:toml}],
    antigravity:[{label:"mcp_config.json",text:ex.antigravity}],
    desktop:[{label:"claude_desktop_config.json",text:ex.claudeDesktop}],
    generic:[{label:"JSON",text:ex.json},{label:c.psNote,text:ex.testWindows},{label:c.unixNote,text:ex.testUnix}],
  };
  async function run(){
    setBusy(true);setMessage(null);
    try{
      const r=await testInbound(secret??undefined);
      if(!r.listening)setMessage({text:c.down,ok:false});
      else if(!r.check)setMessage({text:`${c.portOk(r.ms)} ${c.testNeedsToken}`,ok:false});
      else if((r.check as InboundCheck).result==="ok")setMessage({text:c.ok(r.check.tools??0,r.ms),ok:true});
      else setMessage({text:c.results[r.check.result]??c.results.badAnswer,ok:false});
    }catch{setMessage({text:c.results.unreachable,ok:false})}
    finally{setBusy(false)}
  }
  return <section className="ib-clients" aria-label={c.title}>
    <strong>{c.title}</strong>
    <div role="tablist" aria-label={c.title} className="ib-tabs">
      {TABS.map(t=><button key={t} type="button" role="tab" id={`ib-tab-${t}`} aria-selected={tab===t} aria-controls="ib-tabpanel" className={"alt compact"+(tab===t?" is-active":"")} onClick={()=>setTab(t)}>{c.tabs[t]}</button>)}
    </div>
    <div role="tabpanel" id="ib-tabpanel" aria-labelledby={`ib-tab-${tab}`}>
      <small>{c.where[tab]}</small>
      {tab==="desktop"&&<p className="mcp-warning" role="note">⚠ {c.unconfirmed}</p>}
      {blocks[tab].map(b=><CopyBlock key={b.label} label={b.label} text={b.text} shown={show(b.text)} c={c}/>)}
    </div>
    <small className="mcp-note">{secret?`🔒 ${c.masked}`:c.placeholder(TOKEN_PLACEHOLDER)}</small>
    <small className="mcp-note" role="note">{c.access[config]??c.access.none}</small>
    <span className="inline-actions"><button type="button" className="alt compact" disabled={busy} onClick={()=>void run()}>{busy?c.testing:secret?c.test:c.portOnly}</button>{message&&<small role="status" className={message.ok?"":"error"}>{message.text}</small>}</span>
  </section>;
}
