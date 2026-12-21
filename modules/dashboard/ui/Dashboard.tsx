import React,{useCallback,useEffect,useRef,useState} from "react";
import type {Language,Provider,UsageWindow} from "../../../web/types";
import {PROVIDER_LABELS} from "../../../web/types";
import type {UsageSnapshot} from "../../virtual-department";
import {USAGE_REFRESH_MINUTES} from "../../virtual-department";
import type {OllamaStatus} from "../../ollama";
import {ollamaErrorText} from "../../ollama";
import claudeIcon from "../../../web/assets/claude.png";
import openaiIcon from "../../../web/assets/openai.png";
import antigravityIcon from "../../../web/assets/antigravity.png";
import ollamaIcon from "../../ollama/ui/ollama-logo.svg";
import ollamaLlama from "./ollama-llama.png";
import {dashboardActivity} from "./api";
import type {ActivityData} from "./types";
import {ALL,NO_FILTERS,PERIODS,applyFilters,byAgent,departmentOptions,durationText,facetOptions,facetValue,summarize,usesCurrentDepartment} from "./activity";
import type {Facet,Filters,Period} from "./activity";
import {attentionRank,cardState,durationLabel,levelOf,remainingPercent,resetTime,sortCards,tightest,timeLeft} from "./limits";
import type {CardState} from "./limits";
import {Operations} from "./Operations";
import {Outcomes} from "./Outcomes";
import "./dashboard.css";

const icons:Record<Provider,string>={codex:openaiIcon,claude:claudeIcon,antigravity:antigravityIcon};
function DashboardIcon({kind}:{kind:"layers"|"activity"|"requests"|"failed"|"calendar"|"person"|"model"}){
  return <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
    {kind==="layers"?<><path d="m12 3 9 5-9 5-9-5 9-5Z"/><path d="m3 12 9 5 9-5M3 16l9 5 9-5"/></>:kind==="activity"?<><rect x="4" y="3" width="16" height="18" rx="2"/><path d="M8 8h8M8 12h8M8 16h5"/></>:kind==="requests"?<><path d="M4 5h12a4 4 0 0 1 4 4v4a4 4 0 0 1-4 4h-2l-4 3v-3H8a4 4 0 0 1-4-4V5Z"/><path d="M7 8h10"/></>:kind==="calendar"?<><rect x="3" y="5" width="18" height="16" rx="2"/><path d="M7 3v4m10-4v4M3 10h18"/></>:kind==="person"?<><circle cx="12" cy="8" r="3"/><path d="M5 20v-2a7 7 0 0 1 14 0v2H5Z"/></>:kind==="model"?<><rect x="4" y="4" width="16" height="16" rx="2"/><path d="M8 8h8v8H8zM9 2v2m6-2v2M9 20v2m6-2v2M2 9h2m-2 6h2m16-6h2m-2 6h2"/></>:<><circle cx="12" cy="12" r="9"/><path d="M12 7v6m0 4h.01"/></>}
  </svg>;
}
const copy={
  es:{
    open:"Abrir el dashboard",title:"Dashboard",back:"Volver a la oficina",backHint:"Los agentes y procesos siguen en marcha mientras ves el dashboard.",
    refreshAll:"Actualizar todo",refresh:(name:string)=>`Actualizar ${name}`,checking:"Consultando…",refreshing:"Actualizando…",
    limits:"Límites actuales",limitsNote:(m:number)=>`Se consultan al abrir y cada ${m} minutos, sin repetir consultas con la oficina. Son los límites del plan de cada cuenta, no solo lo que usó esta app.`,
    noProviders:"No hay proveedores habilitados. Actívalos en Ajustes > Proveedores.",
    state:{attention:"Requiere atención",ok:"En orden",loading:"Consultando",unavailable:"No disponible",empty:"Sin datos de límites",local:"En ejecución",localOff:"Servidor sin respuesta"} as Record<string,string>,
    remaining:"restante",used:"usado",window:(label:string|null,kind:string)=>label?`Ventana de ${label}`:kind==="primary"?"Ventana corta":"Ventana larga",
    resetsIn:(d:number,h:number,m:number)=>`Se reinicia en ${[d&&`${d} d`,(d||h)&&`${h} h`,!d&&`${m} min`].filter(Boolean).join(" ")}`,resetsAt:"Reinicio",resetPassed:"La hora de reinicio ya pasó: actualiza para ver el valor vigente.",noReset:"El proveedor no indicó cuándo se reinicia.",
    checked:(t:string)=>`Última consulta correcta: ${t}`,staleNote:(t:string)=>`La última consulta falló. Se muestran los datos de las ${t}.`,
    unavailableText:"No se pudieron leer los límites. Revisa que el cliente oficial esté instalado y con la sesión iniciada.",emptyText:(provider:Provider)=>provider==="claude"?"Claude Code no informó límites para esta cuenta. Puede que este plan no los exponga; la app no puede confirmar la causa.":"El proveedor no devolvió datos de límites para esta cuenta.",
    ollamaName:"Ollama (local)",ollamaNoQuota:"Los modelos locales no tienen cuota de plan: no hay límites que mostrar.",ollamaQuotaShort:"Sin cuota de plan",ollamaShowModels:"Ver modelos",resetUnknown:"Reinicio desconocido",ollamaModels:(n:number)=>n===1?"1 modelo instalado":`${n} modelos instalados`,ollamaNone:"Sin modelos instalados.",ollamaVia:(p:string)=>`Plataforma por defecto: ${p}`,ollamaMore:(n:number)=>`y ${n} más`,
    activity:"Actividad registrada",activityScope:"Solo cuenta la actividad registrada por Sheansuke Agents, no necesariamente todo el consumo de tus cuentas. Los totales pueden ser menores que el uso real.",
    gapsTitle:"Qué falta en estos datos",gaps:{failedChat:"Las respuestas de chat directo que fallan no se guardan: las fallidas solo salen de los pasos de flujo.",latest:"Un paso de flujo conserva solo su último intento: los reintentos anteriores no cuentan.",older:(n:number)=>`${n} ${n===1?"respuesta guardada antes de que existieran los detalles de ejecución no cuenta":"respuestas guardadas antes de que existieran los detalles de ejecución no cuentan"}.`,steps:(n:number)=>`${n} ${n===1?"paso de flujo sin detalles no cuenta":"pasos de flujo sin detalles no cuentan"}.`,deleted:"Lo borrado junto con un chat o un agente desaparece de los totales; los turnos simulados no se registran.",truncated:"Hay más historial del que se carga: se muestran los registros más recientes.",chart:"El gráfico temporal llegará cuando el registro sea completo."},
    filters:"Filtros de actividad",period:{"24h":"Últimas 24 h","7d":"Últimos 7 días","30d":"Últimos 30 días",all:"Todo el registro"} as Record<Period,string>,
    facet:{provider:"Proveedor",model:"Modelo",agent:"Agente",department:"Departamento"} as Record<Facet,string>,allFacet:{provider:"Todos los proveedores",model:"Todos los modelos",agent:"Todos los agentes",department:"Todos los departamentos"} as Record<Facet,string>,allOption:"Todos",unknownModel:"Modelo no informado",noDepartment:"Sin departamento",
    requests:"Solicitudes",failed:"Fallidas",tokensIn:"Tokens de entrada",tokensOut:"Tokens de salida",tokensCover:(n:number,m:number)=>`${n} de ${m} solicitudes informaron tokens`,tokensNone:"Ningún proveedor informó tokens en este periodo.",
    byProvider:"Por proveedor",tProvider:"Proveedor",tRequests:"Solicitudes",tFailed:"Fallidas",tTokens:"Tokens (entrada / salida)",
    loading:"Cargando actividad…",error:"No se pudo cargar la actividad.",retry:"Reintentar",empty:"Todavía no hay solicitudes registradas.",emptyFiltered:"Ninguna solicitud registrada coincide con estos filtros.",
    reset:"Quitar filtros",
    scope:"Departamento",scopeAll:"Todos los departamentos",scopeLimits:"Los límites de arriba son de cada cuenta y no cambian con el departamento.",
    scopeCoverage:"Cobertura desigual: las respuestas fallidas del chat directo no se guardan, solo los fallos de flujos. Un departamento que trabaja sobre todo por chat directo muestra menos fallos (y menos solicitudes) que los reales.",
    scopeWhere:"Cada solicitud cuenta en el departamento donde se ejecutó: el de su flujo o su chat general.",scopeCurrent:"Las respuestas de chat privado cuentan en el departamento actual del agente: si lo moviste, su historial se fue con él.",
    byAgent:"Por agente",tAgent:"Agente",tTokensProvider:"Tokens por proveedor (entrada / salida)",tAverage:"Duración media",deletedAgent:"agente eliminado",
  },
  en:{
    open:"Open the dashboard",title:"Dashboard",back:"Back to the office",backHint:"Agents and processes keep running while you look at the dashboard.",
    refreshAll:"Refresh all",refresh:(name:string)=>`Refresh ${name}`,checking:"Checking…",refreshing:"Refreshing…",
    limits:"Current limits",limitsNote:(m:number)=>`Read when this opens and every ${m} minutes, shared with the office so nothing is asked twice. These are each account's plan limits, not only what this app used.`,
    noProviders:"No providers are enabled. Turn them on in Settings > Providers.",
    state:{attention:"Needs attention",ok:"On track",loading:"Checking",unavailable:"Unavailable",empty:"No limit data",local:"Running",localOff:"Server not responding"} as Record<string,string>,
    remaining:"remaining",used:"used",window:(label:string|null,kind:string)=>label?`${label} window`:kind==="primary"?"Short window":"Long window",
    resetsIn:(d:number,h:number,m:number)=>`Resets in ${[d&&`${d}d`,(d||h)&&`${h}h`,!d&&`${m}m`].filter(Boolean).join(" ")}`,resetsAt:"Reset",resetPassed:"The reset time has passed: refresh to see the current value.",noReset:"The provider did not say when it resets.",
    checked:(t:string)=>`Last successful check: ${t}`,staleNote:(t:string)=>`The latest check failed. Showing the data from ${t}.`,
    unavailableText:"The limits could not be read. Check that the official client is installed and signed in.",emptyText:(provider:Provider)=>provider==="claude"?"Claude Code did not report limits for this account. This plan may not expose them; the app cannot confirm the cause.":"The provider returned no limit data for this account.",
    ollamaName:"Ollama (local)",ollamaNoQuota:"Local models have no plan quota, so there are no limits to show.",ollamaQuotaShort:"No plan quota",ollamaShowModels:"View models",resetUnknown:"Reset unknown",ollamaModels:(n:number)=>n===1?"1 installed model":`${n} installed models`,ollamaNone:"No models installed.",ollamaVia:(p:string)=>`Default platform: ${p}`,ollamaMore:(n:number)=>`and ${n} more`,
    activity:"Recorded activity",activityScope:"This only counts activity recorded by Sheansuke Agents, not necessarily everything your accounts used. Totals can be lower than real use.",
    gapsTitle:"What is missing from this data",gaps:{failedChat:"Direct chat replies that fail are not saved: failures only come from flow steps.",latest:"A flow step keeps only its latest attempt: earlier retries are not counted.",older:(n:number)=>`${n} ${n===1?"reply saved before run details existed is not counted":"replies saved before run details existed are not counted"}.`,steps:(n:number)=>`${n} ${n===1?"flow step without details is not counted":"flow steps without details are not counted"}.`,deleted:"Whatever was deleted with a chat or an agent drops out of the totals; simulated turns are not recorded.",truncated:"There is more history than is loaded: the most recent records are shown.",chart:"A time chart will come once the record is complete."},
    filters:"Activity filters",period:{"24h":"Last 24 hours","7d":"Last 7 days","30d":"Last 30 days",all:"Whole record"} as Record<Period,string>,
    facet:{provider:"Provider",model:"Model",agent:"Agent",department:"Department"} as Record<Facet,string>,allFacet:{provider:"All providers",model:"All models",agent:"All agents",department:"All departments"} as Record<Facet,string>,allOption:"All",unknownModel:"Model not reported",noDepartment:"No department",
    requests:"Requests",failed:"Failed",tokensIn:"Input tokens",tokensOut:"Output tokens",tokensCover:(n:number,m:number)=>`${n} of ${m} requests reported tokens`,tokensNone:"No provider reported tokens in this period.",
    byProvider:"By provider",tProvider:"Provider",tRequests:"Requests",tFailed:"Failed",tTokens:"Tokens (input / output)",
    loading:"Loading activity…",error:"The activity could not be loaded.",retry:"Retry",empty:"No requests recorded yet.",emptyFiltered:"No recorded request matches these filters.",
    reset:"Clear filters",
    scope:"Department",scopeAll:"All departments",scopeLimits:"The limits above belong to each account and do not change with the department.",
    scopeCoverage:"Uneven coverage: failed direct chat replies are not saved, only failed flow steps. A department that works mostly through direct chat shows fewer failures (and fewer requests) than really happened.",
    scopeWhere:"Each request counts in the department it ran in: its flow's or its general chat's.",scopeCurrent:"Private chat replies count in the agent's current department: if you moved the agent, its history moved with it.",
    byAgent:"By agent",tAgent:"Agent",tTokensProvider:"Tokens by provider (input / output)",tAverage:"Average duration",deletedAgent:"deleted agent",
  },
} as const;

/** Label of the sidebar button. */
export const dashboardLabel=(language:Language)=>copy[language].open;
/** The sidebar button: a gauge. It only shows the dashboard; the office stays mounted underneath. */
export function DashboardToggle({language,open,onClick,buttonRef}:{language:Language;open:boolean;onClick:()=>void;buttonRef:React.RefObject<HTMLButtonElement|null>}){
  const c=copy[language];
  return <button ref={buttonRef} data-tour="dashboard-toggle" className="sidebar-toggle dashboard-toggle" type="button" aria-label={c.open} title={c.open} aria-expanded={open} aria-controls="dashboard-view" onClick={onClick}>
    <svg aria-hidden="true" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round"><rect x="3" y="3" width="7.5" height="9" rx="1.6"/><rect x="13.5" y="3" width="7.5" height="5.5" rx="1.6"/><rect x="13.5" y="12" width="7.5" height="9" rx="1.6"/><rect x="3" y="15.5" width="7.5" height="5.5" rx="1.6"/></svg>
  </button>;
}

type Card={id:string;name:string;accent:string;state:CardState;rank:number;remaining:number|null;gaugeLabel?:string;render:()=>React.ReactNode};
const clock=(at:number,language:Language)=>new Date(at).toLocaleTimeString(language,{hour:"2-digit",minute:"2-digit"});

function WindowRow({window,language,now}:{window:UsageWindow;language:Language;now:number}){
  const c=copy[language];
  const remaining=remainingPercent(window);
  const label=c.window(durationLabel(window.window_minutes),window.kind);
  const at=resetTime(window.resets_at);
  const left=at===null?null:timeLeft(at,now);
  const level=remaining===null?null:levelOf(remaining);
  return <div className="dash-window">
    <div className="dash-window-head"><span>{label}</span>{remaining!==null&&<strong>{Math.round(remaining)}% {c.remaining}</strong>}</div>
    {remaining!==null&&<div className={`dash-meter is-${level}`} role="meter" aria-label={`${label}: ${Math.round(remaining)}% ${c.remaining}`} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(remaining)}><span style={{width:`${remaining}%`}}/></div>}
    <small title={at===null?c.noReset:left?`${c.resetsAt}: ${new Date(at).toLocaleString(language)}`:c.resetPassed}>{at===null?c.resetUnknown:left?<time dateTime={new Date(at).toISOString()}>{c.resetsIn(left.days,left.hours,left.minutes)}</time>:c.resetPassed}</small>
  </div>;
}

function ProviderCard({card,language,onRefresh,busy}:{card:Card;language:Language;onRefresh:()=>void;busy:boolean}){
  const c=copy[language];
  const attention=card.state==="ready"&&card.rank<2;
  const chip=busy?c.refreshing:attention?c.state.attention:card.state==="ready"?c.state.ok:card.state==="local-on"?c.state.local:card.state==="local-off"?c.state.localOff:c.state[card.state];
  return <article className={`dash-card${attention?" needs-attention":""}`} data-provider={card.id} style={{"--dash-provider-accent":card.accent} as React.CSSProperties} aria-labelledby={`dash-card-${card.id}`} aria-busy={busy}>
    <header><div className="dash-card-identity"><img src={card.id==="ollama"?ollamaIcon:icons[card.id as Provider]} alt=""/><h3 id={`dash-card-${card.id}`}>{card.name}</h3></div><span className={`dash-chip is-${attention?"attention":card.state}`}>{attention&&<span aria-hidden="true">! </span>}{chip}</span></header>
    {card.remaining!==null&&<div className="dash-gauge" aria-hidden="true" title={card.gaugeLabel}><svg viewBox="0 0 100 100"><circle className="dash-gauge-track" cx="50" cy="50" r="44"/><circle className="dash-gauge-value" cx="50" cy="50" r="44" pathLength="100" strokeDasharray={`${card.remaining} ${100-card.remaining}`} strokeLinecap={card.remaining>0?"round":"butt"}/></svg><strong>{Math.round(card.remaining)}%</strong><small>{c.remaining}</small>{card.gaugeLabel&&<small className="dash-gauge-period">{card.gaugeLabel}</small>}</div>}
    {card.render()}
    <footer><button type="button" className="dash-card-refresh" disabled={busy} aria-label={busy?c.refreshing:c.refresh(card.name)} title={busy?c.refreshing:c.refresh(card.name)} onClick={onRefresh}><span className={busy?"is-spinning":undefined} aria-hidden="true">↻</span>{busy&&<span className="dash-refresh-label" aria-live="polite">{c.refreshing}</span>}</button></footer>
  </article>;
}

/**
 * The dashboard: plan limits first, recorded activity after. It is a layer over the office, not a replacement: the office stays
 * mounted (and inert) underneath, so chats, flows and terminals are untouched. Limits come from the app's single usage owner
 * (`useProviderUsage`), so this view and the office indicators always agree.
 */
export function DashboardView({language,open,providers,usage,ollama,ollamaLoading,onRefreshUsage,onRefreshOllama,onClose,onOpenTask}:{
  language:Language;open:boolean;providers:Provider[];usage:Partial<Record<Provider,UsageSnapshot>>;ollama:OllamaStatus;ollamaLoading:boolean;
  onRefreshUsage:(provider:Provider)=>void;onRefreshOllama:()=>void;onClose:()=>void;
  onOpenTask:(departmentId:string,target:{task:string}|"inbox")=>void}){
  const c=copy[language];
  const [now,setNow]=useState(()=>Date.now());
  useEffect(()=>{if(!open)return;setNow(Date.now());const timer=window.setInterval(()=>setNow(Date.now()),30000);return()=>window.clearInterval(timer)},[open]);
  const heading=useRef<HTMLHeadingElement>(null);
  useEffect(()=>{if(open)heading.current?.focus({preventScroll:true})},[open]);

  const cards:Card[]=providers.map(id=>{
    const snap=usage[id];
    const state=cardState(snap);
    const remaining=snap?tightest(snap.windows):null;
    const tightestWindow=remaining===null?undefined:snap?.windows.find(w=>remainingPercent(w)===remaining);
    const stale=!!snap&&snap.error&&snap.windows.length>0&&snap.okAt!==null;
    return {id,name:PROVIDER_LABELS[id]??id,accent:id==="codex"?"#31d5df":id==="claude"?"#f57f70":"#aa89ec",state,remaining,gaugeLabel:tightestWindow?c.window(durationLabel(tightestWindow.window_minutes),tightestWindow.kind):undefined,rank:attentionRank(state,remaining),render:()=><>
      <div className="dash-mark" aria-hidden="true"><img src={icons[id]} alt=""/></div>
      {state==="loading"&&<p className="dash-note" role="status">{c.checking}</p>}
      {state==="ready"&&snap&&<div className="dash-windows">{snap.windows.map(w=><WindowRow key={w.kind} window={w} language={language} now={now}/>)}</div>}
      {state==="unavailable"&&<p className="dash-note" role="alert">{c.unavailableText}</p>}
      {state==="empty"&&<p className="dash-note">{c.emptyText(id)}</p>}
      {stale&&snap&&snap.okAt!==null&&<p className="dash-note is-warning" role="status">{c.staleNote(clock(snap.okAt,language))}</p>}
      {snap?.okAt&&!stale&&<small className="dash-checked">{c.checked(clock(snap.okAt,language))}</small>}
    </>};
  });
  if(ollama.enabled){
    const state:CardState=ollama.running?"local-on":"local-off";
    const shown=ollama.models.slice(0,8);
    cards.push({id:"ollama",name:c.ollamaName,accent:"#3dc5b0",state,remaining:null,rank:attentionRank(state,null),render:()=><>
      {ollama.running?<><div className="dash-local-hero"><img src={ollamaLlama} alt="" aria-hidden="true"/><div><p className="dash-local-count">{ollama.models.length?c.ollamaModels(ollama.models.length):c.ollamaNone}</p><p className="dash-note" title={c.ollamaNoQuota}>{c.ollamaQuotaShort}</p></div></div>
        {shown.length>0?<details className="dash-model-details"><summary>{c.ollamaShowModels}</summary><ul className="dash-models" aria-label={c.ollamaModels(ollama.models.length)}>{shown.map(m=><li key={m.id}>{m.label}</li>)}{ollama.models.length>shown.length&&<li>{c.ollamaMore(ollama.models.length-shown.length)}</li>}</ul><small className="dash-checked">{c.ollamaVia(PROVIDER_LABELS[ollama.platform]??ollama.platform)}</small></details>:<small className="dash-checked">{c.ollamaVia(PROVIDER_LABELS[ollama.platform]??ollama.platform)}</small>}</>
        :<p className="dash-note" role="alert">{ollamaErrorText(ollama.error,language)??ollama.error??""}</p>}
    </>});
  }
  const ordered=sortCards(cards);
  const anyBusy=providers.some(p=>usage[p]?.loading)||ollamaLoading;
  const refreshAll=()=>{providers.forEach(p=>onRefreshUsage(p));if(ollama.enabled)onRefreshOllama()};

  return <section id="dashboard-view" className="dash" hidden={!open} aria-labelledby="dash-title">
    <header className="dash-top">
      <div><h2 id="dash-title" ref={heading} tabIndex={-1}>{c.title}</h2><p>{language==="es"?"Uso y actividad":"Usage and activity"}</p></div>
      <div className="dash-actions"><button type="button" className="alt" disabled={anyBusy} onClick={refreshAll}>{anyBusy?c.refreshing:c.refreshAll}</button><button type="button" onClick={onClose}>{c.back}</button></div>
    </header>
    <section aria-labelledby="dash-limits">
      <div className="dash-section-heading"><h3 id="dash-limits" className="dash-section"><span className="dash-section-icon"><DashboardIcon kind="layers"/></span>{c.limits}</h3><details className="dash-explainer"><summary aria-label={language==="es"?"Información sobre límites":"About provider limits"}>i</summary><p>{c.limitsNote(USAGE_REFRESH_MINUTES)}</p></details></div>
      {ordered.length?<div className="dash-grid" role="list">{ordered.map(card=><div role="listitem" key={card.id}><ProviderCard card={card} language={language} busy={card.id==="ollama"?ollamaLoading:!!usage[card.id as Provider]?.loading} onRefresh={()=>card.id==="ollama"?onRefreshOllama():onRefreshUsage(card.id as Provider)}/></div>)}</div>:<p className="dash-note">{c.noProviders}</p>}
    </section>
    <Activity language={language} open={open}/>
    <Operations language={language} open={open} onOpenTask={onOpenTask}/>
    <Outcomes language={language} open={open} onOpenTask={onOpenTask}/>
  </section>;
}

function Activity({language,open}:{language:Language;open:boolean}){
  const c=copy[language];
  const [data,setData]=useState<ActivityData|null>(null);
  const [failed,setFailed]=useState(false);
  const [loading,setLoading]=useState(false);
  const [filters,setFilters]=useState<Filters>(NO_FILTERS);
  const generation=useRef(0);
  const loadedAt=useRef(0);
  const load=useCallback(()=>{
    const mine=++generation.current;
    setLoading(true);
    dashboardActivity().then(result=>{if(mine===generation.current){setData(result);setFailed(false);loadedAt.current=Date.now()}}).catch(()=>{if(mine===generation.current)setFailed(true)}).finally(()=>{if(mine===generation.current)setLoading(false)});
  },[]);
  useEffect(()=>{if(open&&Date.now()-loadedAt.current>60000)load()},[open,load]);

  const now=Date.now();
  // The department is the scope of the whole section (cards, tables, filter options); the other filters narrow inside it.
  const departments=data?departmentOptions(data.rows):[];
  const inPeriod=data?applyFilters(data.rows,{...NO_FILTERS,period:filters.period,department:filters.department},now):[];
  const rows=data?applyFilters(data.rows,filters,now):[];
  const totals=summarize(rows);
  const set=(patch:Partial<Filters>)=>setFilters(f=>({...f,...patch}));
  const facets:Facet[]=["provider","model","agent"];
  const agents=byAgent(rows);
  const narrowed=(["period","provider","model","agent"] as const).some(key=>filters[key]!==NO_FILTERS[key]);
  // A filter appears only when the period holds at least two different values to tell apart.
  const options=Object.fromEntries(facets.map(f=>[f,facetOptions(inPeriod,f)])) as Record<Facet,ReturnType<typeof facetOptions>>;
  const label=(facet:Facet,value:string,fallback:string)=>value===""?(facet==="model"?c.unknownModel:c.noDepartment):facet==="provider"?(PROVIDER_LABELS[value]??fallback):fallback;
  const byProvider=facetOptions(rows,"provider").map(option=>{const own=rows.filter(r=>facetValue(r,"provider")===option.value);return {option,totals:summarize(own)}});
  const cov=data?.coverage;
  const fmt=(n:number)=>n.toLocaleString(language);

  return <section aria-labelledby="dash-activity" aria-busy={loading}>
    <div className="dash-section-heading"><h3 id="dash-activity" className="dash-section"><span className="dash-section-icon"><DashboardIcon kind="activity"/></span>{c.activity}</h3><p className="dash-activity-scope"><span aria-hidden="true">ⓘ </span>{c.activityScope}</p></div>
    {loading&&!data&&<p className="dash-note" role="status">{c.loading}</p>}
    {failed&&<p className="dash-note is-warning" role="alert">{c.error} <button type="button" className="link-button" onClick={load}>{c.retry}</button></p>}
    {data&&data.rows.length===0&&<p className="dash-note">{c.empty}</p>}
    {data&&data.rows.length>0&&<>
      <div className="dash-scope">
        <label><span className="dash-scope-label"><DashboardIcon kind="layers"/>{c.scope}</span><select value={filters.department} onChange={e=>set({department:e.target.value,agent:ALL})}>
          <option value={ALL}>{c.scopeAll}</option>{departments.map(o=><option key={o.value} value={o.value}>{label("department",o.value,o.label)}</option>)}
          {filters.department!==ALL&&!departments.some(o=>o.value===filters.department)&&<option value={filters.department}>{filters.department}</option>}</select></label>
        <ul className="dash-scope-notes"><li>{c.scopeCoverage}</li><li>{c.scopeWhere}</li>{usesCurrentDepartment(rows)&&<li>{c.scopeCurrent}</li>}<li>{c.scopeLimits}</li></ul>
      </div>
      <div className="dash-filters" role="group" aria-label={c.filters}>
        <label><span className="visually-hidden">{language==="es"?"Periodo":"Period"}</span><span className="dash-filter-icon"><DashboardIcon kind="calendar"/></span><select value={filters.period} onChange={e=>set({period:e.target.value as Period})}>{PERIODS.map(p=><option key={p} value={p}>{c.period[p]}</option>)}</select></label>
        {facets.filter(f=>options[f].length>1||filters[f]!==ALL).map(f=><label key={f}><span className="visually-hidden">{c.facet[f]}</span><span className="dash-filter-icon"><DashboardIcon kind={f==="model"?"model":f==="agent"||f==="department"?"person":"layers"}/></span>
          <select value={filters[f]} onChange={e=>set({[f]:e.target.value} as Partial<Filters>)}><option value={ALL}>{c.allFacet[f]}</option>{options[f].map(o=><option key={o.value} value={o.value}>{label(f,o.value,o.label)}</option>)}</select></label>)}
        {narrowed&&<button type="button" className="alt compact" onClick={()=>setFilters(f=>({...NO_FILTERS,department:f.department}))}>{c.reset}</button>}
      </div>
      {rows.length===0?<p className="dash-note">{c.emptyFiltered}</p>:<>
        <dl className="dash-stats">
          <div><span className="dash-stat-icon"><DashboardIcon kind="requests"/></span><dt>{c.requests}</dt><dd>{fmt(totals.requests)}</dd></div>
          <div className={totals.failed?"is-failed":""}><span className="dash-stat-icon"><DashboardIcon kind="failed"/></span><dt>{c.failed}</dt><dd>{fmt(totals.failed)}</dd></div>
          <div><span className="dash-stat-icon"><DashboardIcon kind="layers"/></span><dt>{c.tokensIn}</dt><dd>{totals.withInput?fmt(totals.input):"—"}</dd></div>
          <div><span className="dash-stat-icon"><DashboardIcon kind="layers"/></span><dt>{c.tokensOut}</dt><dd>{totals.withOutput?fmt(totals.output):"—"}</dd></div>
        </dl>
        <p className="dash-note">{totals.withUsage?c.tokensCover(totals.withUsage,totals.requests):c.tokensNone}</p>
        <h4 className="dash-subheading">{c.byProvider}</h4>
        <div className="dash-table-wrap"><table className="dash-table"><caption className="visually-hidden">{c.byProvider}</caption>
          <thead><tr><th scope="col">{c.tProvider}</th><th scope="col">{c.tRequests}</th><th scope="col">{c.tFailed}</th><th scope="col">{c.tokensIn}</th><th scope="col">{c.tokensOut}</th></tr></thead>
          <tbody>{byProvider.map(({option,totals:t})=><tr key={option.value}><th scope="row"><span className="dash-table-provider">{(option.value==="ollama"||Object.hasOwn(icons,option.value))&&<img src={option.value==="ollama"?ollamaIcon:icons[option.value as Provider]} alt=""/>}{label("provider",option.value,option.label)}</span></th><td>{fmt(t.requests)}</td><td className={t.failed?"dash-table-failed":undefined}>{fmt(t.failed)}</td><td>{t.withInput?fmt(t.input):"—"}</td><td>{t.withOutput?fmt(t.output):"—"}</td></tr>)}</tbody></table></div>
        <h4 className="dash-subheading">{c.byAgent}</h4>
        <div className="dash-table-wrap"><table className="dash-table dash-agents"><caption className="visually-hidden">{c.byAgent}</caption>
          <thead><tr><th scope="col">{c.tAgent}</th><th scope="col">{c.tRequests}</th><th scope="col">{c.tFailed}</th><th scope="col">{c.tTokensProvider}</th><th scope="col">{c.tAverage}</th></tr></thead>
          <tbody>{agents.map(a=><tr key={a.agentId}><th scope="row"><span className="dash-agent-name">{a.agentName}</span>{a.deleted&&<span className="dash-agent-deleted">{c.deletedAgent}</span>}</th>
            <td>{fmt(a.requests)}</td><td className={a.failed?"dash-table-failed":undefined}>{fmt(a.failed)}</td>
            <td>{a.tokens.length?<ul className="dash-agent-tokens">{a.tokens.map(t=><li key={t.provider}><span>{label("provider",t.provider,t.provider)}</span> {t.withInput?fmt(t.input):"—"} / {t.withOutput?fmt(t.output):"—"}</li>)}</ul>:"—"}</td>
            <td>{a.averageMs===null?"—":durationText(a.averageMs)}</td></tr>)}</tbody></table></div>
      </>}
    </>}
    {data&&cov&&<details className="dash-gaps">
      <summary>{c.gapsTitle}</summary>
      <ul><li>{c.gaps.failedChat}</li><li>{c.gaps.latest}</li>{cov.chatRepliesWithoutDetails>0&&<li>{c.gaps.older(cov.chatRepliesWithoutDetails)}</li>}{cov.flowStepsWithoutDetails>0&&<li>{c.gaps.steps(cov.flowStepsWithoutDetails)}</li>}<li>{c.gaps.deleted}</li>{cov.truncated&&<li>{c.gaps.truncated}</li>}<li>{c.gaps.chart}</li></ul>
    </details>}
  </section>;
}
