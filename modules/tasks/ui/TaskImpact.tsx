import React,{useEffect,useMemo,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {FileActions,type FileContext} from "./TaskFile";
import {gitDiff,gitOverview,gitStatus} from "../../git";
import {commandRuns,type CommandRun} from "../../agent-commands";
import {taskAcceptance,taskImpact} from "./api";
import {analyzeContracts,type ContractAnalysis} from "./contractEvidence.ts";
import {buildInsight,type AcceptanceInput} from "./impactInsight.ts";
import {FunctionalImpact,type OpenTab} from "./FunctionalImpact";
import {ImpactAi} from "./ImpactAi";
import {impactCopy} from "./impactCopy.ts";
import {pathKey,impactEligible,impactNodes,impactSummary,resolveSelection,shortPath,type ImpactNode,type ImpactSelection} from "./impactView";
import type {FileChange,ImpactFile,ImpactScanReason,TaskAcceptance,TaskImpact as Impact} from "./types";
import styles from "./TaskImpact.module.css";

const text={
  es:{
    title:"Impacto de los cambios",
    intro:"Dependencias directas de los archivos modificados",
    check:"Consultar impacto",refresh:"Actualizar impacto",retry:"Reintentar",loading:"Buscando dependencias…",scope:"Alcance del análisis",
    error:"No se pudo consultar el impacto.",noFiles:"No hay archivos registrados vigentes que analizar.",
    outdated:"Los archivos de la tarea cambiaron después de esta consulta. Actualiza el impacto para verlo al día.",
    nothingReadable:"Ningún archivo registrado se pudo leer con este análisis, así que no hay relaciones que mostrar. Selecciona un archivo para ver su estado.",
    noRelations:"No se encontraron imports relativos en los archivos analizados.",
    omitted:(n:number)=>`Se analizaron los primeros archivos; ${n} más no se analizaron.`,
    files:"Archivos cambiados",filesHelp:"Selecciona un archivo para ver sus relaciones.",
    importsCount:(n:number)=>n===1?"1 import":`${n} imports`,
    importedBy:(n:number)=>n===1?"importado por 1 archivo sin cambios":`importado por ${n} archivos sin cambios`,
    notAnalyzed:"sin análisis completo",
    relationsOf:(name:string)=>`Relaciones de ${name}`,
    importedByTitle:"Posible impacto",importedByHelp:"Archivos sin cambios que importan este archivo",
    importsTitle:"Dependencia",importsHelp:"Imports encontrados en este archivo",
    thisFile:"Modificado",inspectFile:"Ver detalles del archivo",
    noImports:"Sin imports relativos.",noImporters:"Ningún archivo sin cambios lo importa en las carpetas buscadas.",
    more:(n:number)=>`Mostrar ${n} más`,less:"Mostrar menos",line:(n:number)=>`línea ${n}`,
    inspector:"Inspección de archivo",inspectorEmpty:"Selecciona un archivo o una relación para ver sus detalles.",back:"Volver a los archivos",
    fileState:"Estado",analyzedState:"Analizado: se leyeron sus imports.",
    fileCounts:"Relaciones encontradas",
    truncated:"El análisis es parcial por los límites de lectura o de resultados.",
    unlisted:"El motor nombró este archivo como destino de un import, pero no lo analizó.",
    observedImport:"Import observado",observedHelp:"Está escrito en el texto de este archivo, que cambió en la tarea. No prueba que el archivo importado también cambiara.",
    possibleImpact:"Posible impacto",possibleHelp:"Este archivo no cambió en la tarea pero importa un archivo que sí cambió. El import está observado; que el cambio lo afecte no se ha comprobado.",
    inFile:"En el archivo",importsTarget:"Importa",importer:"Archivo sin cambios",changedFile:"Archivo cambiado que importa",
    specifier:"Ruta escrita",lineLabel:"Línea",found:"Texto encontrado en esa línea",
    resolved:"Archivo encontrado",notFound:"No se encontró el archivo",blocked:"Fuera de las carpetas del departamento o sensible: no se muestra",
    alsoChanged:"también cambió en esta tarea",
    incomplete:"Búsqueda incompleta: la ausencia de archivos dependientes no es una prueba.",
    searchedNone:"No hay archivos sin cambios que importen los archivos analizados en las carpetas buscadas.",
    reasons:{time:"se agotó el tiempo",visited:"demasiados elementos",reads:"demasiados archivos",results:"demasiados resultados",depth:"hay carpetas más profundas que el límite",unreadable:"algunos archivos no se pudieron leer",textLimit:"se alcanzó un límite de lectura de texto"} as Record<ImpactScanReason,string>,
    scanned:(n:number,r:number)=>`${n} archivos leídos en ${r} carpeta${r===1?"":"s"} raíz.`,skipped:(n:number)=>`${n} no se pudieron leer por tamaño o formato.`,
    states:{analyzed:"Analizado",unsupported:"Tipo de archivo no soportado: no se leyeron sus imports.",missing:"Ya no existe: no se pueden leer sus imports ni quién lo importaba.",outside:"Fuera de las carpetas del departamento: no se lee.",sensitive:"Archivo sensible: no se lee.",link:"Enlace simbólico: no se sigue.",tooBig:"Demasiado grande para analizarlo.",binary:"No es texto.",unreadable:"No se pudo leer."} as Record<ImpactFile["state"],string>,
    coverage:(types:string)=>`Cubre imports relativos (import, export … from, import(), require) en archivos ${types}. Busca dependientes en las carpetas raíz de los archivos analizados. No cubre alias, paquetes, tsconfig paths, otros lenguajes, rutas dinámicas ni dependencias indirectas. Es una búsqueda de texto, no un análisis de sintaxis.`,
  },
  en:{
    title:"Change impact",
    intro:"Direct dependencies of changed files",
    check:"Check impact",refresh:"Refresh impact",retry:"Retry",loading:"Looking for dependencies…",scope:"Analysis scope",
    error:"Could not read the impact.",noFiles:"No current recorded files to analyze.",
    outdated:"The task's files changed after this check. Refresh the impact to bring it up to date.",
    nothingReadable:"None of the recorded files could be read by this analysis, so there are no relations to show. Select a file to see its state.",
    noRelations:"No relative imports were found in the analyzed files.",
    omitted:(n:number)=>`The first files were analyzed; ${n} more were not.`,
    files:"Changed files",filesHelp:"Select a file to see its relationships.",
    importsCount:(n:number)=>n===1?"1 import":`${n} imports`,
    importedBy:(n:number)=>n===1?"imported by 1 unchanged file":`imported by ${n} unchanged files`,
    notAnalyzed:"not fully analyzed",
    relationsOf:(name:string)=>`Relationships of ${name}`,
    importedByTitle:"Possible impact",importedByHelp:"Unchanged files that import this file",
    importsTitle:"Dependency",importsHelp:"Imports found in this file",
    thisFile:"Changed",inspectFile:"View file details",
    noImports:"No relative imports.",noImporters:"No unchanged file in the searched folders imports it.",
    more:(n:number)=>`Show ${n} more`,less:"Show fewer",line:(n:number)=>`line ${n}`,
    inspector:"File inspector",inspectorEmpty:"Select a file or a relationship to see its details.",back:"Back to files",
    fileState:"State",analyzedState:"Analyzed: its imports were read.",
    fileCounts:"Relationships found",
    truncated:"Analysis is partial because of reading or result limits.",
    unlisted:"The engine named this file as an import target but did not analyze it.",
    observedImport:"Observed import",observedHelp:"It is written in the text of this file, which the task changed. It does not prove the imported file changed too.",
    possibleImpact:"Possible impact",possibleHelp:"This file was not changed by the task but imports a file that was. The import is observed; whether the change affects it has not been checked.",
    inFile:"In file",importsTarget:"Imports",importer:"Unchanged file",changedFile:"Changed file it imports",
    specifier:"Written path",lineLabel:"Line",found:"Text found on that line",
    resolved:"File found",notFound:"File not found",blocked:"Outside the department folders or sensitive: not shown",
    alsoChanged:"also changed in this task",
    incomplete:"Search incomplete: not finding dependents is not evidence.",
    searchedNone:"No unchanged file in the searched folders imports the analyzed files.",
    reasons:{time:"time ran out",visited:"too many items",reads:"too many files",results:"too many results",depth:"folders deeper than the limit exist",unreadable:"some files could not be read",textLimit:"a text reading limit was reached"} as Record<ImpactScanReason,string>,
    scanned:(n:number,r:number)=>`${n} files read in ${r} root folder${r===1?"":"s"}.`,skipped:(n:number)=>`${n} could not be read because of size or format.`,
    states:{analyzed:"Analyzed",unsupported:"File type not supported: its imports were not read.",missing:"No longer exists: its imports and who imported it cannot be read.",outside:"Outside the department folders: not read.",sensitive:"Sensitive file: not read.",link:"Symbolic link: not followed.",tooBig:"Too big to analyze.",binary:"Not text.",unreadable:"Could not be read."} as Record<ImpactFile["state"],string>,
    coverage:(types:string)=>`Covers relative imports (import, export … from, import(), require) in ${types} files. Searches for dependents in the analyzed files' root folders. Does not cover aliases, packages, tsconfig paths, other languages, dynamic paths or indirect dependencies. It is a text search, not a syntax analysis.`,
  },
};
type Copy=typeof text.es;

/** Container width (px) under which the inspector replaces the file view. Keep in step with the @container rule in TaskImpact.module.css. */
const NARROW_PX=760;
/** Relations listed before "Show more", so a file imported everywhere does not push the inspector away. */
const SHOWN=6;

const fileName=(path:string)=>path.split(/[\\/]/).pop()||path;

function Path({path}:{path:string}){return <code className={styles.path} title={path}>{shortPath(path)}</code>}

type Choose=(selection:ImpactSelection,trigger:string,open:boolean)=>void;

/** Imports found in the selected file, and the unchanged files that import it, around the file itself. */
function FileIcon(){
  return <svg width="23" height="27" viewBox="0 0 24 28" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round" aria-hidden="true"><path d="M3 2h11l7 7v17H3zM14 2v7h7"/></svg>
}

function FurtherImports({node,ancestors,lookup,c,choose,selection,expanded}:{
  node:ImpactNode;ancestors:string[];lookup:Map<string,ImpactNode>;c:Copy;choose:Choose;selection:ImpactSelection;expanded:boolean
}){
  const [show,setShow]=useState(expanded);
  const [limit,setLimit]=useState(SHOWN);
  if(ancestors.includes(node.key)||!node.imports.length)return null;
  const trail=[...ancestors,node.key];
  return <div className={styles.chain}>
    <button type="button" aria-expanded={show} onClick={()=>setShow(!show)}>{show?"▾":"▸"} {c.importsTarget} ({node.imports.length})</button>
    {show&&<ul>{node.imports.slice(0,limit).map((edge,index)=>{
      const next=edge.target?lookup.get(pathKey(edge.target)):undefined;
      const fk=JSON.stringify([...trail,index]);
      return <li key={fk}><button type="button" data-fk={fk} title={edge.target??edge.specifier}
        aria-pressed={selection.node===node.key&&selection.relation?.kind==="import"&&selection.relation.index===index}
        onClick={()=>choose({node:node.key,relation:{kind:"import",index}},fk,true)}>
        {fileName(edge.target??edge.specifier)} · L{edge.line}
      </button>{next&&<FurtherImports node={next} ancestors={trail} lookup={lookup} c={c} choose={choose} selection={selection} expanded={false}/>}</li>
    })}</ul>}
    {show&&node.imports.length>limit&&<button type="button" onClick={()=>setLimit(limit+SHOWN)}>{c.more(Math.min(SHOWN,node.imports.length-limit))}</button>}
  </div>
}

function Relations({node,lookup,selection,c,choose}:{node:ImpactNode;lookup:Map<string,ImpactNode>;selection:ImpactSelection;c:Copy;choose:Choose}){
  const [limit,setLimit]=useState(SHOWN);
  const groups=[
    {kind:"importer",label:c.possibleImpact,items:node.importers},
    {kind:"import",label:c.importsTitle,items:node.imports}
  ] as const;
  const total=node.importers.length+node.imports.length;
  return <>
    <div className={styles.flow} role="group" aria-label={c.relationsOf(fileName(node.path))}>
      <button type="button" data-fk="file" className={styles.center} title={node.path} aria-pressed={!selection.relation}
        onClick={()=>choose({node:node.key,relation:null},"file",true)}>
        <FileIcon/><strong>{fileName(node.path)}</strong><small>{c.thisFile}</small>
      </button>
      {total>0&&<div className={styles.branches}>
        {groups.map(({kind,label,items})=>items.length>0&&<section key={kind} aria-label={label}>
          {items.slice(0,limit).map((item,index)=>{
            const path="imports" in item?item.path:item.target??item.specifier;
            const note="resolution" in item&&item.resolution!=="resolved"?c[item.resolution]:label;
            const fk=kind+":"+index;
            const next=kind==="import"?lookup.get(pathKey(path)):undefined;
            return <div key={fk} className={styles.branch} data-kind={kind}>
              <div className={styles.branchBody}><i aria-hidden="true" className={styles.arrow}/><button type="button" data-fk={fk} title={path} aria-pressed={selection.node===node.key&&selection.relation?.kind===kind&&selection.relation.index===index}
                onClick={()=>choose({node:node.key,relation:{kind,index}},fk,true)}>
                <FileIcon/><strong>{fileName(path)}</strong><small>{note} · L{item.line}</small>
              </button>
              {next&&<FurtherImports node={next} ancestors={[node.key]} lookup={lookup} c={c} choose={choose} selection={selection} expanded/>}</div>
            </div>
          })}
        </section>)}
      </div>}
    </div>
    {total===0&&<p>{node.state==="analyzed"?c.noRelations:c.states[node.state??"unreadable"]}</p>}
    {node.importsTruncated&&<p>{c.truncated}</p>}
    {groups.some(g=>g.items.length>limit)&&<button type="button" onClick={()=>setLimit(limit+SHOWN)}>{c.more(groups.reduce((sum,g)=>sum+Math.min(SHOWN,Math.max(0,g.items.length-limit)),0))}</button>}
  </>;
}

/** Compact view of the same observed imports as the technical graph. Selecting a node opens its inspector. */
function ImpactQuickGraph({data,c,es,onOpen}:{data:Impact;c:Copy;es:boolean;onOpen:(selection:ImpactSelection)=>void}){
  const nodes=useMemo(()=>impactNodes(data),[data]);
  const [picked,setPicked]=useState<string|null>(null);
  const node=nodes.find(n=>n.key===picked)??[...nodes].sort((a,b)=>(b.imports.length+b.importers.length)-(a.imports.length+a.importers.length))[0];
  if(!node)return null;
  const open=(relation:ImpactSelection["relation"])=>onOpen({node:node.key,relation});
  const incoming=node.importers.slice(0,2),outgoing=node.imports.slice(0,2);
  return <section className={styles.quick} aria-label={es?"Diagrama rápido":"Quick diagram"}>
    <div className={styles.quickHead}><div><h4>{es?"Diagrama rápido":"Quick diagram"}</h4><p>{es?"Imports directos observados; el impacto funcional sigue por verificar.":"Observed direct imports; functional impact remains unverified."}</p></div>
      {nodes.length>1&&<select aria-label={c.files} value={node.key} onChange={e=>setPicked(e.target.value)}>{nodes.map(n=><option key={n.key} value={n.key}>{shortPath(n.path)}</option>)}</select>}
    </div>
    <div className={styles.quickCanvas} data-incoming={incoming.length>0||undefined} data-outgoing={outgoing.length>0||undefined}>
      <div className={styles.quickSide}>{incoming.map((item,index)=><div className={styles.quickEdge} key={item.path+item.line}>
        <button type="button" title={item.path} onClick={()=>open({kind:"importer",index})}><strong>{fileName(item.path)}</strong><small>{c.possibleImpact}</small></button><span aria-hidden="true">→</span>
      </div>)}</div>
      <button type="button" className={styles.quickCenter} title={node.path} onClick={()=>open(null)}><strong>{fileName(node.path)}</strong><small>{c.thisFile}</small></button>
      <div className={styles.quickSide}>{outgoing.map((item,index)=><div className={styles.quickEdge} key={item.specifier+item.line}>
        <span aria-hidden="true">→</span><button type="button" title={item.target??item.specifier} onClick={()=>open({kind:"import",index})}><strong>{fileName(item.target??item.specifier)}</strong><small>{item.resolution==="resolved"?c.importsTitle:c[item.resolution]}</small></button>
      </div>)}</div>
      {!incoming.length&&!outgoing.length&&<p className={styles.quickEmpty}>{node.state==="analyzed"?c.noRelations:c.notAnalyzed}</p>}
    </div>
    {(node.importers.length>2||node.imports.length>2||node.importsTruncated)&&<p>{c.truncated}</p>}
    <button type="button" className="alt compact" onClick={()=>open(null)}>{es?"Inspeccionar relaciones":"Inspect relationships"}</button>
  </section>;
}

function Field({label,children}:{label:string;children:React.ReactNode}){return <div className={styles.field}><dt>{label}</dt><dd>{children}</dd></div>}

/** What is known about the selected file or relationship, taken only from the engine's answer. */
function ImportLine({text}:{text:string}){
  // Only color tokens from the observed line. Keep every character as React text.
  const tokens=text.split(/("[^"]*"|'[^']*'|\b(?:import|export|from|type|require|as|const)\b)/g);
  return <code>{tokens.map((part,i)=>i%2
    ?<span key={i} className={/^['"]/.test(part)?styles.literal:styles.keyword}>{part}</span>
    :part)}</code>;
}

function Inspector({node,selection,c,context}:{context:FileContext;node:ImpactNode;selection:ImpactSelection;c:Copy}){
  const rel=selection.relation;
  if(rel){
    const item=rel.kind==="import"?node.imports[rel.index]:node.importers[rel.index];
    const path="imports" in item?item.path:node.path;
    return <>
      <div className={styles.identity}><FileIcon/><h5>{fileName(path)}</h5><Path path={path}/></div>
      <FileActions key={path} {...context} path={path}/>
      <strong className={styles.tag}>{c.observedImport} · {c.line(item.line)}</strong>
      <div className={styles.snippet}><span>{item.line}</span><ImportLine text={item.text}/></div>
      <dl className={styles.fields}><Field label={c.importsTarget}>{"imports" in item?<Path path={item.imports}/>:item.target?<><Path path={item.target}/>{item.alsoChanged&&" · "+c.alsoChanged}</>:c[item.resolution]}</Field>
      <Field label={c.specifier}><code>{item.specifier}</code></Field></dl>
      <p>{"imports" in item?c.possibleHelp:c.observedHelp}</p>
    </>
  }
  return <><h5><span title={node.path}>{fileName(node.path)}</span></h5><dl className={styles.fields}>
    <Field label={c.inFile}><Path path={node.path}/></Field>
    <Field label={c.fileState}>{node.state?node.state==="analyzed"?c.analyzedState:c.states[node.state]:c.unlisted}</Field>
    <Field label={c.fileCounts}>{c.importsCount(node.imports.length)} · {c.importedBy(node.importers.length)}</Field>
  </dl><FileActions key={node.path} {...context} path={node.path}/>{node.importsTruncated&&<p>{c.truncated}</p>}</>;
}

/** The result as a list of files, a small relationship view for the selected one and an inspector. On a narrow container the inspector takes the whole width. */
function ImpactExplorer({data,c,context,initial,initialSelection}:{context:FileContext;data:Impact;c:Copy;initial?:string;initialSelection?:ImpactSelection}){
  const nodes=useMemo(()=>impactNodes(data),[data]);
  const lookup=useMemo(()=>new Map(nodes.map(n=>[n.key,n])),[nodes]);
  const [rootKey,setRootKey]=useState(initial&&nodes.some(n=>n.key===initial)?initial:nodes.find(n=>n.imports.length||n.importers.length)?.key??nodes[0]?.key);
  const graphRoot=lookup.get(rootKey);
  const [picked,setPicked]=useState<ImpactSelection|null>(initialSelection??null);
  const [closed,setClosed]=useState(false);
  const [detail,setDetail]=useState(false);
  const root=useRef<HTMLDivElement>(null);
  const heading=useRef<HTMLHeadingElement>(null);
  const trigger=useRef<string|null>(null);
  const selection=resolveSelection(nodes,picked??{node:rootKey,relation:null});
  const node=selection&&nodes.find(n=>n.key===selection.node);
  const narrow=()=>(root.current?.clientWidth??Infinity)<=NARROW_PX;
  const choose:Choose=(next,from,open)=>{
    setPicked(next);trigger.current=from;
    // Only where the inspector replaces the file view does focus move with it; beside the view it stays where the user is.
    setDetail(open&&narrow());setClosed(false)
  };
  useEffect(()=>{if(detail){heading.current?.focus();root.current?.scrollIntoView({block:"start"})}},[detail]);
  const back=()=>{
    setDetail(false);
    const from=trigger.current;
    window.requestAnimationFrame(()=>{
      const target=from&&root.current?.querySelector<HTMLElement>(`[data-fk="${CSS.escape(from)}"]`);
      (target||root.current?.querySelector<HTMLElement>("[data-fk=file]"))?.focus();
    });
  };
  if(!graphRoot||!node||!selection)return null;
  return <div ref={root} className={styles.host}><div className={styles.explorer} data-closed={closed} data-detail={detail?"open":"closed"}>
    <div className={styles.master}>
      <div className={styles.toolbar}><h3>{c.title}</h3>
        {nodes.length>1&&<select aria-label={c.files} value={rootKey} onChange={e=>{setRootKey(e.target.value);choose({node:e.target.value,relation:null},"file",false)}}>
          {nodes.map(n=><option key={n.key} value={n.key}>{shortPath(n.path)}</option>)}
        </select>}
      </div>
      <p>{c.intro}</p>
      <Relations key={rootKey} node={graphRoot} lookup={lookup} selection={selection} c={c} choose={choose}/>
    </div>
    <aside className={styles.inspector} aria-label={c.inspector}>
      <button type="button" className={styles.back} onClick={back}>← {c.back}</button>
      <h4 aria-label={c.inspector} ref={heading} tabIndex={-1}>{c.inspector}<button type="button" className={styles.close} aria-label={c.back} onClick={()=>{setClosed(true);back()}}>×</button></h4>
      <Inspector context={context} node={node} selection={selection} c={c}/>
    </aside>
  </div></div>;
}

/** Signature of what the impact is about, to tell when the task's files changed after a check. */
const filesSignature=(files:readonly FileChange[])=>files.filter(f=>!f.undone&&f.kind!=="folder").map(f=>`${f.kind}:${f.to??f.path}`).sort().join("|");

const gitReader={overview:gitOverview,status:gitStatus,diff:gitDiff};
type Loaded={impact:Impact;contracts:ContractAnalysis|null;acceptance:AcceptanceInput;runs:CommandRun[]|null;signature:string;revision:number;checkedAt:number};

/** What the task changed and what that could affect: the engine's direct-import analysis, a comparison of contracts with Git's own diff, and the
 *  explicit links from Acceptance and Execution. Everything here reads local records and Git; nothing starts a model. The optional AI analysis
 *  lives in its own section and runs only from its own button. */
export function TaskImpact({departmentId,taskId,planId,flowId,files,language,active,onOpenTab}:{active:boolean;departmentId:string;taskId:string;planId:string|null;flowId:string|null;files:FileChange[];language:Language;onOpenTab:(tab:OpenTab)=>void}){
  const c=text[language==="es"?"es":"en"];
  const f=impactCopy[language==="es"?"es":"en"];
  const [state,setState]=useState<"idle"|"loading"|"error"|"ready">("idle");
  const [loaded,setLoaded]=useState<Loaded|null>(null);
  const [view,setView]=useState<"findings"|"graph">("findings");
  const [graphRoot,setGraphRoot]=useState<string|undefined>();
  const [graphSelection,setGraphSelection]=useState<ImpactSelection|undefined>();
  const request=useRef(0);
  // A late answer for an earlier request, or for an unmounted task, is never shown.
  useEffect(()=>()=>{request.current+=1},[]);
  const signature=filesSignature(files);
  async function load(){
    const mine=++request.current;
    setState("loading");
    try{
      const [impact,contracts,acceptance,runs]=await Promise.allSettled([
        taskImpact(departmentId,taskId),
        analyzeContracts(departmentId,files,gitReader),
        planId?taskAcceptance(departmentId,taskId):Promise.resolve(null),
        commandRuns(departmentId),
      ]);
      if(request.current!==mine)return;
      // Without the engine's own analysis there is nothing to show; the other sources degrade into "missing information".
      if(impact.status==="rejected"){setState("error");return}
      const accept:AcceptanceInput=acceptance.status==="rejected"?{state:"error"}:acceptance.value===null||(acceptance.value.supported===false)?{state:"none"}:{state:"ok",data:acceptance.value as TaskAcceptance};
      setLoaded({impact:impact.value,contracts:contracts.status==="fulfilled"?contracts.value:null,acceptance:accept,runs:runs.status==="fulfilled"?runs.value:null,signature,revision:mine,checkedAt:Date.now()});
      setState("ready");
    }catch{if(request.current===mine)setState("error")}
  }
  const eligible=impactEligible(files)>0;
  useEffect(()=>{
    if(!active||!eligible||state!=="idle")return;
    const timer=window.setTimeout(()=>void load(),0);
    return ()=>window.clearTimeout(timer);
  },[active,eligible,state,signature]);
  const insight=useMemo(()=>loaded?buildInsight({files,impact:loaded.impact,contracts:loaded.contracts,acceptance:loaded.acceptance,runs:loaded.runs,flowId}):null,[loaded,files,flowId]);
  const data=loaded?.impact??null;
  const summary=data?impactSummary(data):null;
  if(impactEligible(files)===0&&!data)return <p className={styles.note}>{c.noFiles}</p>;
  const context={departmentId,taskId,es:language==="es"};
  return <div className={styles.impact} aria-busy={state==="loading"}>
    {!data&&state!=="error"&&<><h3>{f.title}</h3><p role="status">{f.loading}</p></>}
    {state==="error"&&<><p role="alert">{f.error}</p><button type="button" onClick={()=>void load()}>{f.retry}</button></>}
    {data&&loaded&&insight&&summary&&<>
      {view==="findings"?<FunctionalImpact insight={insight} impact={data} checkedAt={loaded.checkedAt} loading={state==="loading"} c={f} context={context} language={language==="es"?"es":"en"}
        stale={loaded.signature!==signature&&state!=="loading"} onRefresh={()=>void load()} onOpenTab={onOpenTab}
        graphPreview={<ImpactQuickGraph data={data} c={c} es={language==="es"} onOpen={selection=>{setGraphRoot(selection.node);setGraphSelection(selection);setView("graph")}}/>}
        onGraph={key=>{setGraphRoot(key??undefined);setGraphSelection(undefined);setView("graph")}}>
        <ImpactAi departmentId={departmentId} taskId={taskId} c={f.ai} language={language==="es"?"es":"en"} onReference={rel=>{
          const target=insight.files.find(x=>x.path.replace(/\\/g,"/").toLowerCase().endsWith(rel.replace(/\\/g,"/").toLowerCase()));
          if(target){setGraphRoot(target.key);setGraphSelection(undefined);setView("graph")}
        }}/>
      </FunctionalImpact>
      :<>
        <div className={styles.graphBar}><button type="button" className="alt compact" onClick={()=>setView("findings")}>← {f.graphBack}</button>
          <button type="button" className={styles.refresh} disabled={state==="loading"} onClick={()=>void load()}>{state==="loading"?c.loading:c.refresh}</button></div>
        {loaded.signature!==signature&&state!=="loading"&&<p role="status" className={styles.warning}>{c.outdated}</p>}
        {data.omittedFiles>0&&<p role="status">{c.omitted(data.omittedFiles)}</p>}
        {summary.empty==="noFiles"&&<p>{c.noFiles}</p>}
        {summary.empty==="nothingReadable"&&<p>{c.nothingReadable}</p>}
        {summary.empty==="noRelations"&&<p>{c.noRelations}</p>}
        {summary.empty!=="noFiles"&&<ImpactExplorer context={context} key={loaded.revision+":"+(graphRoot??"")} initial={graphRoot} initialSelection={graphSelection} data={data} c={c}/>}
        {!summary.searchComplete&&<p role="status" className={styles.warning}><strong>{c.incomplete}</strong>{data.scan.reason?" ("+c.reasons[data.scan.reason]+")":""}</p>}
        {summary.searchComplete&&summary.dependents===0&&data.scan.roots>0&&<p>{c.searchedNone}</p>}
        <p>{c.scanned(data.scan.scanned,data.scan.roots)}{data.scan.skipped>0?" "+c.skipped(data.scan.skipped):""}</p>
        <details className={styles.scope}><summary>{c.scope}</summary><p>{c.coverage(data.supported.map(e=>"."+e).join(", "))}</p></details>
      </>}
    </>}
  </div>;
}
