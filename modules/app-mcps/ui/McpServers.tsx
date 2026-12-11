import React,{useCallback,useEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import type {McpImportItem,McpOverview,McpPairInput,McpPolicy,McpServer,McpServerInput,McpTestResult,McpTransport} from "./types";
import {createMcpServer,deleteMcpServer,importMcpServers,mcpOverview,previewMcpImport,revealMcpSecrets,setMcpAllowAgents,setMcpServerEnabled,testMcpServer,updateMcpServer} from "./api";

const copy={
  es:{
    title:"MCPs",intro:"Servidores MCP que los agentes de cualquier departamento pueden usar cuando los necesiten. Solo estos: los MCPs que tengas configurados en Claude Desktop, Claude Code o Codex no se heredan.",
    warning:"Un servidor MCP de tipo comando ejecuta código en tu equipo con tus permisos. Solo añade los que confíes.",
    allow:"Permitir MCPs a los agentes",allowHint:"Apagado: ningún agente recibe estos servidores, aunque estén activados.",
    protectedDpapi:"Las variables de entorno y las cabeceras se guardan cifradas con DPAPI de Windows: solo tu usuario de Windows en este equipo puede leerlas.",
    protectedPlain:(file:string)=>`Las variables de entorno y las cabeceras se guardan sin cifrar en ${file} (el cifrado DPAPI solo está disponible en Windows).`,
    add:"Añadir servidor",importJson:"Importar JSON",empty:"Todavía no hay servidores MCP.",loading:"Cargando servidores…",loadFailed:"No se pudieron cargar los servidores.",retry:"Reintentar",
    on:"Activado",off:"Desactivado",enable:(n:string)=>`Activar ${n} para los agentes`,stdio:"Comando local",http:"HTTP remoto",
    test:"Probar conexión",testing:"Probando… (puede tardar si npx descarga el paquete)",edit:"Editar",remove:"Eliminar",cancel:"Cancelar",save:"Guardar",create:"Añadir (queda desactivado)",
    removeQuestion:(n:string)=>`¿Eliminar el servidor «${n}»? Se borra su configuración y sus secretos. No se desinstala nada.`,removeConfirm:"Eliminar",
    testOk:(n:number,ms:number)=>`Conectado en ${(ms/1000).toFixed(1)} s. Herramientas: ${n}.`,testFailed:"No se pudo conectar:",noTools:"El servidor no ofrece herramientas.",
    readOnly:"solo lectura",destructive:"destructiva",asks:"pide aprobación",free:"sin aprobación",
    policies:{auto:"Automático (recomendado): solo lectura sin preguntar, el resto pide aprobación",ask:"Preguntar siempre",allow:"Permitir siempre (sin aprobación)"} satisfies Record<McpPolicy,string>,
    policyShort:{auto:"Automático",ask:"Preguntar siempre",allow:"Permitir siempre"} satisfies Record<McpPolicy,string>,
    policyHint:"Automático: las herramientas que el servidor marca como de solo lectura se usan sin preguntar; las demás (y las desconocidas) piden tu aprobación. «Solo lectura» lo declara el propio servidor en cada herramienta (readOnlyHint). Las aprobaciones aparecen sobre el escritorio del agente y en el chat, como las de archivos.",
    formAdd:"Nuevo servidor MCP",formEdit:(n:string)=>`Editar ${n}`,name:"Nombre",nameHint:"Letras, números, - y _ (hasta 32). Los agentes verán las herramientas como mcp__<nombre>__<herramienta>.",
    type:"Tipo",command:"Comando",commandHint:"Programa a ejecutar, sin argumentos: npx, uvx, node, python o una ruta completa a un .exe.",args:"Argumentos",argsHint:"Uno por línea. Se pasan tal cual, sin shell. No pongas secretos aquí: usa variables de entorno.",
    env:"Variables de entorno",envHint:"Para claves y tokens. Se guardan protegidas y no se vuelven a mostrar salvo que pulses «Mostrar».",cwd:"Carpeta de trabajo (opcional)",cwdHint:"Ruta completa. Si la dejas vacía se usa una carpeta interna de la app.",
    url:"URL",urlHint:"Endpoint MCP «streamable HTTP», por ejemplo https://servidor/mcp. HTTP sin cifrar solo se permite en localhost. El inicio de sesión OAuth no está disponible: usa una cabecera con un token.",headers:"Cabeceras",headersHint:"Por ejemplo Authorization = Bearer <token>. Se guardan protegidas.",
    key:"Nombre",value:"Valor",addPair:"Añadir",removePair:"Quitar",keep:"•••••• (guardado; escribe para cambiarlo)",show:"Mostrar",hide:"Ocultar",
    examples:"Ejemplos:",exampleNpx:"npx (Node.js)",exampleUvx:"uvx (Python)",exampleHttp:"HTTP",policy:"Aprobación de herramientas",
    importTitle:"Importar desde JSON",importHint:"Pega el bloque «mcpServers» de Claude Desktop, Claude Code (.mcp.json) o Cursor, o «servers» de VS Code. No se ejecuta nada al importar; los servidores quedan desactivados.",
    preview:"Vista previa",importSelected:(n:number)=>`Importar ${n}`,importDone:(n:number)=>`Se importaron ${n} servidores, desactivados. Revísalos y actívalos.`,
    secretKeys:(keys:string[])=>`secretos: ${keys.join(", ")}`,
    errors:{nameInvalid:"El nombre no es válido: usa letras, números, - y _ (hasta 32), empezando por letra o número.",nameTaken:"Ya existe un servidor con ese nombre.",nameReserved:"Ese nombre está reservado por la app.",commandRequired:"Falta el comando.",commandInvalid:"El comando no es válido.",argsInvalid:"Algún argumento no es válido (texto sin saltos de línea, hasta 64).",envInvalid:"Revisa las variables de entorno: nombres con letras, números y _, sin repetir, y con valor.",cwdInvalid:"La carpeta de trabajo debe ser una ruta completa que exista.",urlInvalid:"Usa HTTPS para servidores remotos; HTTP solo se permite en localhost o una dirección loopback.",headerInvalid:"Revisa las cabeceras: nombre válido, sin repetir, y con valor de una sola línea.",tooMany:"Se admiten hasta 32 servidores.",notFound:"Ese servidor ya no existe.",secretMissing:"Falta el valor de una variable o cabecera nueva.",secretsUnavailable:"No se pudieron leer los secretos guardados (¿archivo copiado de otro usuario de Windows?). Vuelve a escribirlos.",fileInvalid:"El archivo de configuración de MCPs está dañado.",importInvalid:"El texto no es JSON válido.",importNoServers:"No encontré «mcpServers» (ni «servers») con servidores.",importTooLarge:"El texto es demasiado grande.",importNothing:"No hay servidores válidos seleccionados.",importEntryInvalid:"Entrada no válida.",importSse:"Usa el transporte SSE antiguo: se intentará como HTTP streamable; puede no funcionar.",importPlaceholders:"Tiene valores como ${VAR} o <token>: no se sustituyen; edítalos con el valor real.",invalid:"Datos no válidos.",io:"No se pudo guardar la configuración."} as Record<string,string>,
  },
  en:{
    title:"MCPs",intro:"MCP servers that agents in any department can use when they need them. Only these: MCPs you configured in Claude Desktop, Claude Code or Codex are not inherited.",
    warning:"A command-type MCP server runs code on your computer with your permissions. Only add servers you trust.",
    allow:"Allow agents to use MCPs",allowHint:"Off: no agent gets these servers, even when they are enabled.",
    protectedDpapi:"Environment variables and headers are stored encrypted with Windows DPAPI: only your Windows user on this computer can read them.",
    protectedPlain:(file:string)=>`Environment variables and headers are stored unencrypted in ${file} (DPAPI encryption is only available on Windows).`,
    add:"Add server",importJson:"Import JSON",empty:"No MCP servers yet.",loading:"Loading servers…",loadFailed:"The servers could not be loaded.",retry:"Retry",
    on:"Enabled",off:"Disabled",enable:(n:string)=>`Enable ${n} for agents`,stdio:"Local command",http:"Remote HTTP",
    test:"Test connection",testing:"Testing… (may take a while if npx downloads the package)",edit:"Edit",remove:"Delete",cancel:"Cancel",save:"Save",create:"Add (stays disabled)",
    removeQuestion:(n:string)=>`Delete the server "${n}"? Its settings and secrets are removed. Nothing is uninstalled.`,removeConfirm:"Delete",
    testOk:(n:number,ms:number)=>`Connected in ${(ms/1000).toFixed(1)} s. Tools: ${n}.`,testFailed:"Could not connect:",noTools:"The server offers no tools.",
    readOnly:"read-only",destructive:"destructive",asks:"asks for approval",free:"no approval",
    policies:{auto:"Automatic (recommended): read-only without asking, the rest ask",ask:"Always ask",allow:"Always allow (no approval)"} satisfies Record<McpPolicy,string>,
    policyShort:{auto:"Automatic",ask:"Always ask",allow:"Always allow"} satisfies Record<McpPolicy,string>,
    policyHint:"Automatic: tools the server marks as read-only run without asking; the others (and unknown ones) ask for your approval. \"Read-only\" is declared by the server itself for each tool (readOnlyHint). Approvals show over the agent's desk and in the chat, like file approvals.",
    formAdd:"New MCP server",formEdit:(n:string)=>`Edit ${n}`,name:"Name",nameHint:"Letters, digits, - and _ (up to 32). Agents see the tools as mcp__<name>__<tool>.",
    type:"Type",command:"Command",commandHint:"Program to run, without arguments: npx, uvx, node, python or a full path to an .exe.",args:"Arguments",argsHint:"One per line. Passed as they are, without a shell. Don't put secrets here: use environment variables.",
    env:"Environment variables",envHint:"For keys and tokens. Stored protected and not shown again unless you press \"Show\".",cwd:"Working folder (optional)",cwdHint:"Full path. Empty: an internal app folder is used.",
    url:"URL",urlHint:"\"Streamable HTTP\" MCP endpoint, e.g. https://server/mcp. Unencrypted HTTP is allowed only on localhost. OAuth sign-in is not available: use a header with a token.",headers:"Headers",headersHint:"E.g. Authorization = Bearer <token>. Stored protected.",
    key:"Name",value:"Value",addPair:"Add",removePair:"Remove",keep:"•••••• (saved; type to change it)",show:"Show",hide:"Hide",
    examples:"Examples:",exampleNpx:"npx (Node.js)",exampleUvx:"uvx (Python)",exampleHttp:"HTTP",policy:"Tool approval",
    importTitle:"Import from JSON",importHint:"Paste the \"mcpServers\" block from Claude Desktop, Claude Code (.mcp.json) or Cursor, or VS Code's \"servers\". Nothing runs when importing; servers stay disabled.",
    preview:"Preview",importSelected:(n:number)=>`Import ${n}`,importDone:(n:number)=>`${n} servers imported, disabled. Review them and enable them.`,
    secretKeys:(keys:string[])=>`secrets: ${keys.join(", ")}`,
    errors:{nameInvalid:"Invalid name: use letters, digits, - and _ (up to 32), starting with a letter or digit.",nameTaken:"A server with that name already exists.",nameReserved:"That server name is reserved by the app.",commandRequired:"The command is missing.",commandInvalid:"The command is not valid.",argsInvalid:"An argument is not valid (single-line text, up to 64).",envInvalid:"Check the environment variables: names with letters, digits and _, no repeats, with a value.",cwdInvalid:"The working folder must be a full path that exists.",urlInvalid:"Use HTTPS for remote servers; HTTP is allowed only on localhost or a loopback address.",headerInvalid:"Check the headers: valid name, no repeats, single-line value.",tooMany:"Up to 32 servers are allowed.",notFound:"That server no longer exists.",secretMissing:"A new variable or header has no value.",secretsUnavailable:"The saved secrets could not be read (file copied from another Windows user?). Type them again.",fileInvalid:"The MCP settings file is damaged.",importInvalid:"The text is not valid JSON.",importNoServers:"No \"mcpServers\" (or \"servers\") with servers found.",importTooLarge:"The text is too large.",importNothing:"No valid servers selected.",importEntryInvalid:"Invalid entry.",importSse:"Uses the old SSE transport: it will be tried as streamable HTTP and may not work.",importPlaceholders:"Has values like ${VAR} or <token>: they are not replaced; edit them with the real value.",invalid:"Invalid data.",io:"The settings could not be saved."} as Record<string,string>,
  },
};
type Copy=typeof copy.es;
function message(e:unknown,c:Copy){const raw=String(e instanceof Error?e.message:e).replace(/^Error:\s*/,"").trim();return c.errors[raw.startsWith("mcp.")?raw.slice(4):"io"]??raw}
const code=(raw:string,c:Copy)=>c.errors[raw.replace(/^mcp\./,"")]??raw;

type PairDraft={key:string;value:string;saved:boolean};
type Draft={name:string;transport:McpTransport;command:string;args:string;env:PairDraft[];cwd:string;url:string;headers:PairDraft[];policy:McpPolicy};
const emptyDraft=():Draft=>({name:"",transport:"stdio",command:"",args:"",env:[],cwd:"",url:"",headers:[],policy:"auto"});
const fromServer=(s:McpServer):Draft=>({name:s.name,transport:s.transport,command:s.command,args:s.args.join("\n"),env:s.env.map(p=>({key:p.key,value:"",saved:true})),cwd:s.cwd??"",url:s.url,headers:s.headers.map(p=>({key:p.key,value:"",saved:true})),policy:s.policy});
const pairsOut=(pairs:PairDraft[]):McpPairInput[]=>pairs.filter(p=>p.key.trim()).map(p=>({key:p.key.trim(),value:p.saved&&p.value===""?null:p.value}));
const toInput=(d:Draft):McpServerInput=>({name:d.name.trim(),transport:d.transport,command:d.command.trim(),args:d.args.split(/\r?\n/).map(a=>a.trim()).filter(Boolean),env:d.transport==="stdio"?pairsOut(d.env):[],cwd:d.cwd.trim()||null,url:d.url.trim(),headers:d.transport==="http"?pairsOut(d.headers):[],policy:d.policy});
const EXAMPLES={
  npx:{name:"everything",transport:"stdio",command:"npx",args:"-y\n@modelcontextprotocol/server-everything",env:[],cwd:"",url:"",headers:[],policy:"auto"},
  uvx:{name:"time",transport:"stdio",command:"uvx",args:"mcp-server-time\n--local-timezone=Europe/Madrid",env:[],cwd:"",url:"",headers:[],policy:"auto"},
  http:{name:"remoto",transport:"http",command:"",args:"",env:[],cwd:"",url:"https://example.com/mcp",headers:[{key:"Authorization",value:"Bearer <token>",saved:false}],policy:"auto"},
} satisfies Record<string,Draft>;

function Pairs({label,hint,pairs,onChange,c,idBase,disabled}:{label:string;hint:string;pairs:PairDraft[];onChange:(p:PairDraft[])=>void;c:Copy;idBase:string;disabled:boolean}){
  const [visible,setVisible]=useState<Record<number,boolean>>({});
  return <fieldset className="mcp-pairs" disabled={disabled}><legend>{label}</legend><small>{hint}</small>
    {pairs.map((p,i)=><div className="mcp-pair" key={i}>
      <label className="visually-hidden" htmlFor={`${idBase}-k-${i}`}>{c.key}</label>
      <input id={`${idBase}-k-${i}`} value={p.key} placeholder={c.key} spellCheck={false} autoComplete="off" onChange={e=>onChange(pairs.map((x,j)=>j===i?{...x,key:e.target.value,saved:x.saved&&e.target.value===x.key}:x))}/>
      <label className="visually-hidden" htmlFor={`${idBase}-v-${i}`}>{c.value}</label>
      <input id={`${idBase}-v-${i}`} type={visible[i]?"text":"password"} value={p.value} placeholder={p.saved?c.keep:c.value} spellCheck={false} autoComplete="new-password" onChange={e=>onChange(pairs.map((x,j)=>j===i?{...x,value:e.target.value}:x))}/>
      <button type="button" className="alt compact" aria-pressed={!!visible[i]} onClick={()=>setVisible(v=>({...v,[i]:!v[i]}))}>{visible[i]?c.hide:c.show}</button>
      <button type="button" className="alt compact" aria-label={`${c.removePair} ${p.key}`} onClick={()=>onChange(pairs.filter((_,j)=>j!==i))}>×</button>
    </div>)}
    <button type="button" className="alt compact" onClick={()=>onChange([...pairs,{key:"",value:"",saved:false}])}>+ {c.addPair}</button>
  </fieldset>;
}

function ServerForm({c,editing,onCancel,onSaved}:{c:Copy;editing:McpServer|null;onCancel:()=>void;onSaved:(o:McpOverview)=>void}){
  const [draft,setDraft]=useState<Draft>(()=>editing?fromServer(editing):emptyDraft());
  const [error,setError]=useState("");
  const [busy,setBusy]=useState(false);
  const first=useRef<HTMLInputElement>(null);
  useEffect(()=>{first.current?.focus()},[]);
  const set=(patch:Partial<Draft>)=>{setDraft(d=>({...d,...patch}));setError("")};
  /** "Show" in the edit form: fills the saved secret values so they can be read or changed. */
  async function reveal(){
    if(!editing)return;
    try{const r=await revealMcpSecrets(editing.id);setDraft(d=>({...d,env:d.env.map(p=>{const f=r.env.find(x=>x.key===p.key);return f&&p.saved&&!p.value?{...p,value:f.value}:p}),headers:d.headers.map(p=>{const f=r.headers.find(x=>x.key===p.key);return f&&p.saved&&!p.value?{...p,value:f.value}:p})}))}catch(e){setError(message(e,c))}
  }
  async function submit(e:React.FormEvent){
    e.preventDefault();setBusy(true);setError("");
    try{onSaved(editing?await updateMcpServer(editing.id,toInput(draft)):await createMcpServer(toInput(draft)))}catch(err){setError(message(err,c))}finally{setBusy(false)}
  }
  const id=editing?.id??"new";
  const hasSaved=draft.env.concat(draft.headers).some(p=>p.saved&&!p.value);
  return <form className="mcp-form" onSubmit={e=>void submit(e)} onKeyDown={e=>{if(e.key==="Escape"){e.stopPropagation();onCancel()}}} aria-labelledby={`mcp-form-${id}`}>
    <strong id={`mcp-form-${id}`}>{editing?c.formEdit(editing.name):c.formAdd}</strong>
    {!editing&&<div className="mcp-examples"><small>{c.examples}</small>{(["npx","uvx","http"] as const).map(k=><button key={k} type="button" className="alt compact" onClick={()=>{setDraft({...EXAMPLES[k],env:[...EXAMPLES[k].env],headers:EXAMPLES[k].headers.map(h=>({...h}))});setError("")}}>{k==="npx"?c.exampleNpx:k==="uvx"?c.exampleUvx:c.exampleHttp}</button>)}</div>}
    <label htmlFor={`mcp-name-${id}`}>{c.name}</label>
    <input ref={first} id={`mcp-name-${id}`} value={draft.name} maxLength={32} spellCheck={false} autoComplete="off" onChange={e=>set({name:e.target.value})} aria-describedby={`mcp-name-hint-${id}`}/>
    <small id={`mcp-name-hint-${id}`}>{c.nameHint}</small>
    <label htmlFor={`mcp-type-${id}`}>{c.type}</label>
    <select id={`mcp-type-${id}`} value={draft.transport} onChange={e=>set({transport:e.target.value as McpTransport})}><option value="stdio">{c.stdio} (stdio)</option><option value="http">{c.http} (streamable HTTP)</option></select>
    {draft.transport==="stdio"?<>
      <p className="mcp-warning" role="note">⚠ {c.warning}</p>
      <label htmlFor={`mcp-cmd-${id}`}>{c.command}</label>
      <input id={`mcp-cmd-${id}`} value={draft.command} spellCheck={false} placeholder="npx" onChange={e=>set({command:e.target.value})} aria-describedby={`mcp-cmd-hint-${id}`}/>
      <small id={`mcp-cmd-hint-${id}`}>{c.commandHint}</small>
      <label htmlFor={`mcp-args-${id}`}>{c.args}</label>
      <textarea id={`mcp-args-${id}`} rows={3} value={draft.args} spellCheck={false} placeholder={"-y\n@modelcontextprotocol/server-everything"} onChange={e=>set({args:e.target.value})} aria-describedby={`mcp-args-hint-${id}`}/>
      <small id={`mcp-args-hint-${id}`}>{c.argsHint}</small>
      <Pairs label={c.env} hint={c.envHint} pairs={draft.env} onChange={env=>set({env})} c={c} idBase={`mcp-env-${id}`} disabled={busy}/>
      <label htmlFor={`mcp-cwd-${id}`}>{c.cwd}</label>
      <input id={`mcp-cwd-${id}`} value={draft.cwd} spellCheck={false} placeholder={"D:\\Proyectos\\mcp"} onChange={e=>set({cwd:e.target.value})} aria-describedby={`mcp-cwd-hint-${id}`}/>
      <small id={`mcp-cwd-hint-${id}`}>{c.cwdHint}</small>
    </>:<>
      <label htmlFor={`mcp-url-${id}`}>{c.url}</label>
      <input id={`mcp-url-${id}`} value={draft.url} spellCheck={false} placeholder="https://example.com/mcp" onChange={e=>set({url:e.target.value})} aria-describedby={`mcp-url-hint-${id}`}/>
      <small id={`mcp-url-hint-${id}`}>{c.urlHint}</small>
      <Pairs label={c.headers} hint={c.headersHint} pairs={draft.headers} onChange={headers=>set({headers})} c={c} idBase={`mcp-h-${id}`} disabled={busy}/>
    </>}
    {editing&&hasSaved&&<button type="button" className="alt compact mcp-reveal" onClick={()=>void reveal()}>{c.show} ({draft.transport==="stdio"?c.env:c.headers})</button>}
    <label htmlFor={`mcp-policy-${id}`}>{c.policy}</label>
    <select id={`mcp-policy-${id}`} value={draft.policy} onChange={e=>set({policy:e.target.value as McpPolicy})} aria-describedby={`mcp-policy-hint-${id}`}>{(["auto","ask","allow"] as const).map(p=><option key={p} value={p}>{c.policies[p]}</option>)}</select>
    <small id={`mcp-policy-hint-${id}`}>{c.policyHint}</small>
    {error&&<p className="error" role="alert">{error}</p>}
    <span className="inline-actions"><button type="submit" disabled={busy||!draft.name.trim()}>{editing?c.save:c.create}</button><button type="button" className="alt" onClick={onCancel}>{c.cancel}</button></span>
  </form>;
}

function ImportPanel({c,onCancel,onDone}:{c:Copy;onCancel:()=>void;onDone:(o:McpOverview,n:number)=>void}){
  const [text,setText]=useState("");
  const [items,setItems]=useState<McpImportItem[]|null>(null);
  const [chosen,setChosen]=useState<string[]>([]);
  const [error,setError]=useState("");
  const [busy,setBusy]=useState(false);
  async function preview(){setBusy(true);setError("");try{const found=await previewMcpImport(text);setItems(found);setChosen(found.filter(i=>!i.error).map(i=>i.name))}catch(e){setItems(null);setError(message(e,c))}finally{setBusy(false)}}
  async function commit(){setBusy(true);setError("");try{onDone(await importMcpServers(text,chosen),chosen.length)}catch(e){setError(message(e,c))}finally{setBusy(false)}}
  return <section className="mcp-form mcp-import" aria-labelledby="mcp-import-title" onKeyDown={e=>{if(e.key==="Escape"){e.stopPropagation();onCancel()}}}>
    <strong id="mcp-import-title">{c.importTitle}</strong>
    <small id="mcp-import-hint">{c.importHint}</small>
    <label className="visually-hidden" htmlFor="mcp-import-text">{c.importTitle}</label>
    <textarea id="mcp-import-text" autoFocus rows={7} value={text} spellCheck={false} aria-describedby="mcp-import-hint" placeholder={'{\n  "mcpServers": {\n    "everything": { "command": "npx", "args": ["-y", "@modelcontextprotocol/server-everything"] }\n  }\n}'} onChange={e=>{setText(e.target.value);setItems(null);setError("")}}/>
    {items&&<ul className="mcp-import-list">{items.map(i=><li key={i.name} className={i.error?"is-invalid":undefined}>
      <label><input type="checkbox" disabled={!!i.error} checked={chosen.includes(i.name)} onChange={e=>setChosen(list=>e.target.checked?[...list,i.name]:list.filter(n=>n!==i.name))}/>
        <b>{i.name}</b> <span className="mcp-badge">{i.transport==="stdio"?c.stdio:c.http}</span></label>
      <code>{i.transport==="stdio"?[i.command,...i.args].join(" "):i.url}</code>
      {(i.envKeys.length>0||i.headerKeys.length>0)&&<small>{c.secretKeys([...i.envKeys,...i.headerKeys])}</small>}
      {i.error&&<small className="error">{code(i.error,c)}</small>}
      {i.warnings.map(w=><small key={w} className="mcp-note">⚠ {code(w,c)}</small>)}
    </li>)}</ul>}
    {error&&<p className="error" role="alert">{error}</p>}
    <span className="inline-actions">
      <button type="button" className={items?"alt":undefined} disabled={busy||!text.trim()} onClick={()=>void preview()}>{c.preview}</button>
      {items&&<button type="button" disabled={busy||chosen.length===0} onClick={()=>void commit()}>{c.importSelected(chosen.length)}</button>}
      <button type="button" className="alt" onClick={onCancel}>{c.cancel}</button>
    </span>
  </section>;
}

function ServerCard({server,c,busy,onToggle,onEdit,onDelete}:{server:McpServer;c:Copy;busy:boolean;onToggle:(on:boolean)=>void;onEdit:()=>void;onDelete:()=>void}){
  const [testing,setTesting]=useState(false);
  const [result,setResult]=useState<McpTestResult|null>(null);
  const [confirming,setConfirming]=useState(false);
  const cancelRef=useRef<HTMLButtonElement>(null);
  useEffect(()=>{if(confirming)cancelRef.current?.focus()},[confirming]);
  async function test(){setTesting(true);setResult(null);try{setResult(await testMcpServer(server.id))}catch(e){setResult({ok:false,ms:0,tools:[],error:message(e,c)})}finally{setTesting(false)}}
  const asks=(t:{readOnly:boolean;destructive:boolean})=>server.policy==="ask"||(server.policy==="auto"&&(!t.readOnly||t.destructive));
  return <li className={`mcp-card ${server.enabled?"is-on":"is-off"}`}>
    <div className="mcp-card-head">
      <span className="mcp-card-title"><b>{server.name}</b><span className="mcp-badge">{server.transport==="stdio"?c.stdio:c.http}</span><span className={`mcp-badge ${server.enabled?"is-on":"is-off"}`}>{server.enabled?c.on:c.off}</span></span>
      <label className="provider-switch"><input type="checkbox" role="switch" checked={server.enabled} disabled={busy} aria-label={c.enable(server.name)} onChange={e=>onToggle(e.target.checked)}/><span aria-hidden="true"/></label>
    </div>
    <code className="mcp-card-command" title={server.transport==="stdio"?[server.command,...server.args].join(" "):server.url}>{server.transport==="stdio"?[server.command,...server.args].join(" "):server.url}</code>
    <small>{c.policy}: {c.policyShort[server.policy]}{server.env.length+server.headers.length>0&&<> · {c.secretKeys([...server.env,...server.headers].map(p=>p.key))}</>}{server.cwd&&<> · {server.cwd}</>}</small>
    {confirming?<div className="folder-confirm" role="alertdialog" aria-labelledby={`mcp-del-${server.id}`}><p id={`mcp-del-${server.id}`}>{c.removeQuestion(server.name)}</p><span className="inline-actions"><button type="button" className="danger compact" disabled={busy} onClick={onDelete}>{c.removeConfirm}</button><button ref={cancelRef} type="button" className="alt compact" onClick={()=>setConfirming(false)}>{c.cancel}</button></span></div>
    :<span className="inline-actions mcp-card-actions"><button type="button" className="compact" disabled={busy||testing} onClick={()=>void test()}>{c.test}</button><button type="button" className="alt compact" disabled={busy} onClick={onEdit}>{c.edit}</button><button type="button" className="alt compact" disabled={busy} onClick={()=>setConfirming(true)}>{c.remove}</button></span>}
    <div aria-live="polite">
      {testing&&<small role="status">{c.testing}</small>}
      {result&&(result.ok?<div className="mcp-test is-ok"><small>✓ {c.testOk(result.tools.length,result.ms)}</small>
        {result.tools.length===0?<small>{c.noTools}</small>:<ul className="mcp-tools">{result.tools.map(t=><li key={t.name}><code>{t.name}</code>{t.readOnly&&<span className="mcp-badge">{c.readOnly}</span>}{t.destructive&&<span className="mcp-badge is-danger">{c.destructive}</span>}<span className={`mcp-badge ${asks(t)?"is-ask":""}`}>{asks(t)?c.asks:c.free}</span>{t.description&&<small>{t.description}</small>}</li>)}</ul>}
      </div>:<div className="mcp-test is-failed" role="alert"><small>✗ {c.testFailed}</small><pre>{result.error}</pre></div>)}
    </div>
  </li>;
}

/** Settings > MCPs: the MCP servers of the app (the only ones agents can use). */
export function McpServers({language}:{language:Language}){
  const c=copy[language];
  const [data,setData]=useState<McpOverview|null>(null);
  const [loadFailed,setLoadFailed]=useState(false);
  const [mode,setMode]=useState<{kind:"add"}|{kind:"edit";server:McpServer}|{kind:"import"}|null>(null);
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState("");
  const [notice,setNotice]=useState("");
  const load=useCallback(async()=>{setLoadFailed(false);try{setData(await mcpOverview())}catch{setLoadFailed(true)}},[]);
  useEffect(()=>{void load()},[load]);
  async function run(task:()=>Promise<McpOverview>){setBusy(true);setError("");setNotice("");try{setData(await task())}catch(e){setError(message(e,c))}finally{setBusy(false)}}
  return <div className="settings-section mcp-settings">
    <h2>{c.title}</h2>
    <p className="mcp-intro">{c.intro}</p>
    <p className="mcp-warning" role="note">⚠ {c.warning}</p>
    {loadFailed?<p role="alert" className="error">{c.loadFailed} <button type="button" className="alt compact" onClick={()=>void load()}>{c.retry}</button></p>:!data?<p>{c.loading}</p>:<>
      <div className="settings-row"><label htmlFor="mcp-allow">{c.allow}<small className="mcp-row-hint">{c.allowHint}</small></label><input id="mcp-allow" className="theme-switch" type="checkbox" role="switch" checked={data.allowAgents} disabled={busy} onChange={e=>void run(()=>setMcpAllowAgents(e.target.checked))}/></div>
      <small className="mcp-note">🔒 {data.protection==="dpapi"?c.protectedDpapi:c.protectedPlain(data.file)}</small>
      {error&&<p className="error" role="alert">{error}</p>}
      {notice&&<p role="status" className="mcp-notice">{notice}</p>}
      {mode?.kind==="add"&&<ServerForm c={c} editing={null} onCancel={()=>setMode(null)} onSaved={o=>{setData(o);setMode(null)}}/>}
      {mode?.kind==="edit"&&<ServerForm key={mode.server.id} c={c} editing={mode.server} onCancel={()=>setMode(null)} onSaved={o=>{setData(o);setMode(null)}}/>}
      {mode?.kind==="import"&&<ImportPanel c={c} onCancel={()=>setMode(null)} onDone={(o,n)=>{setData(o);setMode(null);setNotice(c.importDone(n))}}/>}
      {!mode&&<span className="inline-actions mcp-toolbar"><button type="button" onClick={()=>{setMode({kind:"add"});setNotice("")}}>{c.add}</button><button type="button" className="alt" onClick={()=>{setMode({kind:"import"});setNotice("")}}>{c.importJson}</button></span>}
      {data.servers.length===0?<p className="mcp-empty">{c.empty}</p>:<ul className="mcp-list">{data.servers.map(s=><ServerCard key={s.id} server={s} c={c} busy={busy||mode!==null} onToggle={on=>void run(()=>setMcpServerEnabled(s.id,on))} onEdit={()=>setMode({kind:"edit",server:s})} onDelete={()=>void run(()=>deleteMcpServer(s.id))}/>)}</ul>}
    </>}
  </div>;
}

/** Small read-only summary for the scene's department panel: which app MCPs agents get, with a link to Settings. */
export function McpSceneSummary({language,onManage}:{language:Language;onManage:()=>void}){
  const [data,setData]=useState<McpOverview|null>(null);
  useEffect(()=>{let alive=true;mcpOverview().then(d=>{if(alive)setData(d)}).catch(()=>{});return()=>{alive=false}},[]);
  if(!data)return null;
  const on=data.allowAgents?data.servers.filter(s=>s.enabled).map(s=>s.name):[];
  const es=language==="es";
  return <section className="scene-config-mcps" aria-label="MCPs">
    <strong>MCPs</strong>
    <small>{!data.allowAgents?(es?"Desactivados para los agentes.":"Turned off for agents."):on.length?(es?`Los agentes pueden usar: ${on.join(", ")}.`:`Agents can use: ${on.join(", ")}.`):(es?"Ningún servidor MCP activado.":"No MCP server enabled.")}</small>
    <button type="button" className="alt compact" onClick={onManage}>{es?"Gestionar MCPs":"Manage MCPs"}</button>
  </section>;
}
