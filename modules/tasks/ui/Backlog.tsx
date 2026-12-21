import React,{useCallback,useEffect,useLayoutEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {simulationAvailable} from "../../../web/simulation";
import {backgroundPollAllowed} from "../../notifications";
import {backlogDelete,backlogImageAdd,backlogImageContent,backlogImageRemove,backlogList,backlogSave,queueEnqueue,queueRefresh,fileToBase64} from "./backlogApi";
import type {Draft,DraftImage} from "./backlogApi";
import {LIMITS,markdownText,criterionLines,emptyForm,enqueueKey,errorCode,imageDelivery,formChanged,formIssues,formOf,requestBytes,splitByStatus,splitLines,toneOfDraft} from "./backlogView";
import type {FormIssue,FormValues} from "./backlogView";
import {Glyph,StatusChip,errorText,relative} from "./BacklogParts";
import {ChatMarkdown} from "../../agents-chat";
import {tabStrip,TabIcon} from "../../../web/SectionTabs";
import {ReferencePicker,listKeys} from "./DraftFields";
import styles from "./Backlog.module.css";

/** The Backlog: drafts of tasks prepared ahead of time (engine: modules/tasks/backlog.rs). Saving, editing or deleting a draft starts nothing,
 *  calls no model and spends no quota. "Send to queue" is the one explicit act that lets the queue run it, in order, when the department is free.
 *  Reference images and file references are INPUT for the work; they are not the evidence a task is judged by (that lives in Acceptance). */
const copy={
  es:{
    title:"Backlog",remove:"Quitar",new:"Nuevo borrador",filterOpen:"Pendientes",filterDone:"Terminadas",filters:"Filtrar borradores",list:"Borradores",
    sub:"Prepara trabajo con antelación. Guardar un borrador no inicia nada: tú decides cuándo enviarlo a la cola.",
    loading:"Cargando el backlog…",failed:"No se pudo cargar el backlog.",retry:"Reintentar",stale:"No se pudo actualizar: se muestra lo último que se cargó.",
    emptyTitle:"Todavía no hay borradores",emptyBody:"Un borrador guarda el título, la descripción y los criterios de una tarea para cuando quieras ejecutarla.",emptyDone:"Todavía no hay tareas terminadas.",
    criteria:(n:number)=>n===0?"sin criterios":n===1?"1 criterio":`${n} criterios`,images:(n:number)=>n===1?"1 imagen":`${n} imágenes`,
    viaTool:(name:string)=>`Escrito por ${name} (MCP)`,viaToolNote:"Lo escribió otra herramienta, no tú: revísalo antes de enviarlo a la cola.",updated:(t:string)=>`actualizado ${t}`,
    back:"Volver al backlog",select:"Elige un borrador para ver su detalle.",
    description:"Descripción",noDescription:"Sin descripción.",acceptance:"Criterios de aceptación",noCriteria:"Sin criterios: la tarea no tendrá nada que revisar al final.",
    references:"Archivos de referencia",noReferences:"Sin archivos de referencia.",refsNote:"Rutas dentro de las carpetas del departamento que los agentes podrán leer.",
    imagesTitle:"Imágenes de referencia",noImages:"Sin imágenes de referencia.",imagesNote:"Al encolar, el coordinador y los agentes reciben una copia de estas imágenes. No son la evidencia de aceptación del resultado.",imageSplit:(images:number,files:number)=>`Solo las primeras ${images} llegan a los agentes como imagen; las otras ${files} llegan como archivos (ruta). El orden es el de la lista.`,
    sendToQueue:"Enviar a la cola",sending:"Enviando…",edit:"Editar",delete:"Borrar",deleteQuestion:(t:string)=>`¿Borrar el borrador «${t}»? No se puede deshacer.`,confirmDelete:"Borrar",cancel:"Cancelar",
    runWith:"Ejecutar con",simulated:"Simulado (sin usar tu cuota)",live:"Real (usa tu cuota)",
    queuedAt:(n:number)=>`En la cola, lugar ${n}`,queuedRunning:"En la cola: ya está en marcha.",openQueue:"Ver la cola",
    changed:"Editaste este borrador después de enviarlo. La cola ejecutará la versión que envió.",updateQueued:"Usar la versión nueva",
    coordinatorOff:"El coordinador está apagado en este departamento. Enciéndelo para poder usar la cola.",
    sentNote:(n:number)=>`Enviado a la cola (lugar ${n}). Empieza cuando el departamento esté libre y las anteriores terminen; el plan seguirá esperando tu aprobación.`,
    sentRunning:"Enviado a la cola. Empieza en cuanto el departamento esté libre; el plan seguirá esperando tu aprobación.",
    completedNote:"Esta tarea ya se ejecutó. Su resultado está en Tareas.",
    formNew:"Nuevo borrador",formEdit:"Editar borrador",fTitle:"Título",fDescription:"Descripción",fCriteria:"Criterios de aceptación (uno por línea)",
    fCriteriaHint:"Opcional. Máximo 8, de 240 caracteres.",
    fImages:"Imágenes de referencia",addImage:"Añadir imagen",removeImage:(n:string)=>`Quitar la imagen ${n}`,pendingImages:"Se subirán al guardar.",
    save:"Guardar borrador",saving:"Guardando…",discard:"Descartar cambios",
    chars:(n:number,max:number)=>`${n} / ${max}`,bytes:(n:number,max:number)=>`${n} de ${max} bytes de la petición`,
    issue:{titleEmpty:"Escribe un título.",titleLong:"El título es demasiado largo.",descriptionLong:"La descripción es demasiado larga.",tooManyCriteria:"Hay demasiados criterios.",criterionLong:"Un criterio es demasiado largo.",tooManyRefs:"Hay demasiadas referencias.",requestLong:"Título, descripción y criterios juntos son demasiado largos para una petición."} as Record<FormIssue,string>,
    viewImage:(n:string)=>`Ver la imagen ${n}`,closeViewer:"Cerrar",loadingImage:"Cargando…",imageFailed:"No disponible",
    saved:"Guardado.",discarded:"Borrador borrado.",
  },
  en:{
    title:"Backlog",remove:"Remove",new:"New draft",filterOpen:"Pending",filterDone:"Finished",filters:"Filter drafts",list:"Drafts",
    sub:"Prepare work ahead of time. Saving a draft starts nothing: you decide when to send it to the queue.",
    loading:"Loading the backlog…",failed:"The backlog could not be loaded.",retry:"Retry",stale:"Could not refresh: showing what was loaded last.",
    emptyTitle:"No drafts yet",emptyBody:"A draft keeps a task's title, description and criteria until you want to run it.",emptyDone:"No finished tasks yet.",
    criteria:(n:number)=>n===0?"no criteria":n===1?"1 criterion":`${n} criteria`,images:(n:number)=>n===1?"1 image":`${n} images`,
    viaTool:(name:string)=>`Written by ${name} (MCP)`,viaToolNote:"Another tool wrote this, not you: review it before sending it to the queue.",updated:(t:string)=>`updated ${t}`,
    back:"Back to the backlog",select:"Pick a draft to see its detail.",
    description:"Description",noDescription:"No description.",acceptance:"Acceptance criteria",noCriteria:"No criteria: the task will have nothing to review at the end.",
    references:"Reference files",noReferences:"No reference files.",refsNote:"Paths inside the department's folders that the agents may read.",
    imagesTitle:"Reference images",noImages:"No reference images.",imagesNote:"When queued, the coordinator and the agents receive a copy of these images. They are not the acceptance evidence of the result.",imageSplit:(images:number,files:number)=>`Only the first ${images} reach the agents as images; the other ${files} arrive as files (a path). The order is the list order.`,
    sendToQueue:"Send to queue",sending:"Sending…",edit:"Edit",delete:"Delete",deleteQuestion:(t:string)=>`Delete the draft “${t}”? This cannot be undone.`,confirmDelete:"Delete",cancel:"Cancel",
    runWith:"Run with",simulated:"Simulated (no quota used)",live:"Live (uses your quota)",
    queuedAt:(n:number)=>`In the queue, place ${n}`,queuedRunning:"In the queue: already running.",openQueue:"Open the queue",
    changed:"You edited this draft after sending it. The queue will run the version it was sent with.",updateQueued:"Use the new version",
    coordinatorOff:"The coordinator is off in this department. Turn it on to use the queue.",
    sentNote:(n:number)=>`Sent to the queue (place ${n}). It starts when the department is free and the earlier ones finish; the plan will still wait for your approval.`,
    sentRunning:"Sent to the queue. It starts as soon as the department is free; the plan will still wait for your approval.",
    completedNote:"This task already ran. Its result is in Tasks.",
    formNew:"New draft",formEdit:"Edit draft",fTitle:"Title",fDescription:"Description",fCriteria:"Acceptance criteria (one per line)",
    fCriteriaHint:"Optional. Up to 8, 240 characters each.",
    fImages:"Reference images",addImage:"Add image",removeImage:(n:string)=>`Remove image ${n}`,pendingImages:"They are uploaded when you save.",
    save:"Save draft",saving:"Saving…",discard:"Discard changes",
    chars:(n:number,max:number)=>`${n} / ${max}`,bytes:(n:number,max:number)=>`${n} of ${max} request bytes`,
    issue:{titleEmpty:"Write a title.",titleLong:"The title is too long.",descriptionLong:"The description is too long.",tooManyCriteria:"Too many criteria.",criterionLong:"A criterion is too long.",tooManyRefs:"Too many references.",requestLong:"Title, description and criteria together are too long for one request."} as Record<FormIssue,string>,
    viewImage:(n:string)=>`View image ${n}`,closeViewer:"Close",loadingImage:"Loading…",imageFailed:"Not available",
    saved:"Saved.",discarded:"Draft deleted.",
  },
};
type Copy=typeof copy.es;
const POLL_MS=4000;
const WIDE=640;

function useBacklog(departmentId:string,open:boolean){
  const [state,setState]=useState<{status:"loading"|"ready"|"error";items:Draft[];stale:boolean}>({status:"loading",items:[],stale:false});
  const seq=useRef(0);
  const load=useCallback(async()=>{
    const mine=++seq.current;
    try{
      const list=await backlogList(departmentId);
      if(mine===seq.current)setState({status:"ready",items:list.items,stale:false});
    }catch{
      // A late failure never replaces newer data; the first failure is shown as an error, later ones as a stale note.
      if(mine===seq.current)setState(s=>s.status==="ready"?{...s,stale:true}:{status:"error",items:[],stale:false});
    }
  },[departmentId]);
  useEffect(()=>{if(!open)return;load();const timer=window.setInterval(()=>{if(backgroundPollAllowed()&&document.visibilityState==="visible")load()},POLL_MS);return()=>{seq.current++;window.clearInterval(timer)}},[open,load]);
  return {...state,reload:load,set:(items:Draft[])=>setState({status:"ready",items,stale:false}),replace:(draft:Draft)=>setState(s=>({...s,items:s.items.some(d=>d.id===draft.id)?s.items.map(d=>d.id===draft.id?draft:d):[draft,...s.items]}))};
}

const thumbCache=new Map<string,string>();
function Thumb({departmentId,draftId,image,c,onOpen}:{departmentId:string;draftId:string;image:DraftImage;c:Copy;onOpen:()=>void}){
  const key=`${image.id}:${image.sha256}`;
  const [url,setUrl]=useState<string|null>(thumbCache.get(key)??null);
  const [failed,setFailed]=useState(false);
  useEffect(()=>{
    if(thumbCache.has(key)){setUrl(thumbCache.get(key)!);return}
    let alive=true;
    backlogImageContent(departmentId,draftId,image.id,"thumb").then(r=>{thumbCache.set(key,r.dataUrl);if(alive)setUrl(r.dataUrl)}).catch(()=>{if(alive)setFailed(true)});
    return()=>{alive=false};
  },[departmentId,draftId,image.id,key]);
  if(failed)return <div className={styles.thumbEmpty} role="img" aria-label={`${image.name}: ${c.imageFailed}`}>{c.imageFailed}</div>;
  if(!url)return <div className={styles.thumbEmpty} role="status">{c.loadingImage}</div>;
  return <button type="button" className={styles.thumb} onClick={onOpen} aria-label={c.viewImage(image.name)}><img src={url} alt="" width={image.width} height={image.height}/></button>;
}

function Viewer({departmentId,draft,image,c,onClose}:{departmentId:string;draft:Draft;image:DraftImage;c:Copy;onClose:()=>void}){
  const ref=useRef<HTMLDialogElement>(null);
  const [url,setUrl]=useState<string|null>(null);
  const [failed,setFailed]=useState(false);
  useEffect(()=>{ref.current?.showModal();return()=>ref.current?.close()},[]);
  useEffect(()=>{let alive=true;backlogImageContent(departmentId,draft.id,image.id,"full").then(r=>{if(alive)setUrl(r.dataUrl)}).catch(()=>{if(alive)setFailed(true)});return()=>{alive=false}},[departmentId,draft.id,image.id]);
  return <dialog ref={ref} className={styles.viewer} aria-label={image.name} onClose={onClose} onClick={e=>{if(e.target===ref.current)onClose()}}>
    <div className={styles.viewerHead}><h4>{image.name}</h4><button type="button" className={styles.secondary} onClick={onClose} autoFocus><Glyph name="close"/>{c.closeViewer}</button></div>
    <div className={styles.viewerBody}>{url?<img src={url} alt={image.name}/>:<p role="status">{failed?c.imageFailed:c.loadingImage}</p>}</div>
  </dialog>;
}

function ImageGrid({departmentId,draft,c,onRemove,busy}:{departmentId:string;draft:Draft;c:Copy;onRemove?:(image:DraftImage)=>void;busy?:boolean}){
  const [viewing,setViewing]=useState<DraftImage|null>(null);
  if(!draft.images.length)return null;
  return <>
    <ul className={styles.images}>{draft.images.map(image=><li key={image.id} className={styles.image}>
      <Thumb departmentId={departmentId} draftId={draft.id} image={image} c={c} onOpen={()=>setViewing(image)}/>
      <span className={styles.imageName} title={image.name}>{image.name}</span>
      {onRemove&&<button type="button" className={styles.link} disabled={busy} aria-label={c.removeImage(image.name)} onClick={()=>onRemove(image)}>{c.remove}</button>}
    </li>)}</ul>
    {viewing&&<Viewer departmentId={departmentId} draft={draft} image={viewing} c={c} onClose={()=>setViewing(null)}/>}
  </>;
}

function Field({id,label,hint,count,max,over,children}:{id:string;label:string;hint?:string;count?:number;max?:number;over?:boolean;children:React.ReactNode}){
  return <div className={styles.field}><label htmlFor={id}>{label}</label>{children}
    {(hint||max!==undefined)&&<div className={styles.hint}>{hint&&<span id={`${id}-hint`}>{hint}</span>}{max!==undefined&&<span data-over={over?"true":"false"} aria-live="off">{count}/{max}</span>}</div>}</div>;
}

function DraftForm({departmentId,draft,c,language,onSaved,onCancel}:{departmentId:string;draft:Draft|null;c:Copy;language:Language;onSaved:(draft:Draft,message?:string)=>void;onCancel:()=>void}){
  const initial=draft?formOf(draft):emptyForm;
  const [form,setForm]=useState<FormValues>(initial);
  const [files,setFiles]=useState<File[]>([]);
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState("");
  const [shown,setShown]=useState(false);
  const title=useRef<HTMLInputElement>(null);
  const picker=useRef<HTMLInputElement>(null);
  const id=useRef(`bf-${Math.random().toString(36).slice(2,8)}`).current;
  useEffect(()=>{title.current?.focus()},[]);
  const issues=formIssues(form);
  const description=markdownText(form.description);
  const criteria=criterionLines(form.criteria);
  const bytes=requestBytes(form.title.trim().replace(/\s+/g," "),description,criteria);
  const dirty=draft?formChanged(initial,form)||files.length>0:form.title.trim()!==""||form.description.trim()!==""||form.criteria.trim()!==""||form.refs.trim()!==""||files.length>0;
  const set=(key:keyof FormValues)=>(e:React.ChangeEvent<HTMLInputElement|HTMLTextAreaElement>)=>setForm(f=>({...f,[key]:e.target.value}));
  async function submit(e:React.FormEvent){
    e.preventDefault();setShown(true);setError("");
    if(issues.length){title.current?.focus();return}
    setBusy(true);
    try{
      let saved=await backlogSave({departmentId,id:draft?.id,title:form.title.trim().replace(/\s+/g," "),description:description.trim(),criteria,refs:splitLines(form.refs),expected:draft?.revision,clientRef:draft?undefined:`app-${crypto.randomUUID()}`});
      for(const file of files)saved=await backlogImageAdd(departmentId,saved.id,file.name,await fileToBase64(file));
      onSaved(saved,c.saved);
    }catch(err){
      const code=errorCode(err);
      setError(errorText(language,code));
      setBusy(false);
    }
  }
  const total=(draft?.images.length??0)+files.length;
  return <form className={styles.form} onSubmit={submit} noValidate aria-label={draft?c.formEdit:c.formNew}>
    <h4>{draft?c.formEdit:c.formNew}</h4>
    <Field id={`${id}-t`} label={c.fTitle} count={[...form.title].length} max={LIMITS.title} over={issues.includes("titleLong")}>
      <input ref={title} id={`${id}-t`} value={form.title} onChange={set("title")} aria-invalid={shown&&(issues.includes("titleEmpty")||issues.includes("titleLong"))} aria-describedby={shown?`${id}-issues`:undefined} autoComplete="off"/>
    </Field>
    <Field id={`${id}-d`} label={c.fDescription} count={[...form.description].length} max={LIMITS.description} over={issues.includes("descriptionLong")}>
      <textarea id={`${id}-d`} value={form.description} onChange={set("description")} onKeyDown={e=>listKeys(e,description=>setForm(f=>({...f,description})))} rows={6}/>
    </Field>
    <Field id={`${id}-c`} label={c.fCriteria} hint={c.fCriteriaHint} count={criteria.length} max={LIMITS.criteria} over={issues.includes("tooManyCriteria")}>
      <textarea id={`${id}-c`} value={form.criteria} onChange={set("criteria")} onKeyDown={e=>listKeys(e,criteria=>setForm(f=>({...f,criteria})))} rows={4} aria-describedby={`${id}-c-hint`}/>
    </Field>
    <small className={styles.sub}>{language==="es"?"Markdown en ambos campos · * + espacio inicia una lista. Enter continúa y otro Enter termina.":"Markdown in both fields · Type * then space for a list. Enter continues, Enter twice ends it."}</small>
    <ReferencePicker departmentId={departmentId} language={language} label={c.references} remove={c.remove} value={form.refs} change={refs=>setForm(f=>({...f,refs}))}/>
    <fieldset className={styles.field}>
      <legend>{c.fImages}</legend>
      {draft&&<ImageGrid departmentId={departmentId} draft={draft} c={c} busy={busy} onRemove={async image=>{setBusy(true);setError("");try{const next=await backlogImageRemove(departmentId,draft.id,image.id);onSaved(next);setBusy(false)}catch(err){setError(errorText(language,errorCode(err)));setBusy(false)}}}/>}
      {imageDelivery(total).asFiles>0&&<p className={styles.notice} data-tone="warn" role="note">{c.imageSplit(imageDelivery(total).asImages,imageDelivery(total).asFiles)}</p>}
      {files.length>0&&<><ul className={styles.refs}>{files.map((f,n)=><li key={`${f.name}-${n}`}><code>{f.name}</code> <button type="button" className={styles.link} aria-label={c.removeImage(f.name)} onClick={()=>setFiles(list=>list.filter((_,i)=>i!==n))}>{c.remove}</button></li>)}</ul><span className={styles.hint}>{c.pendingImages}</span></>}
      <input ref={picker} type="file" accept="image/png,image/jpeg,image/gif,image/webp" multiple hidden onChange={e=>{const list=Array.from(e.target.files??[]);e.target.value="";setFiles(f=>[...f,...list].slice(0,Math.max(0,LIMITS.images-(draft?.images.length??0))))}}/>
      <button type="button" className={styles.secondary} disabled={busy||total>=LIMITS.images} onClick={()=>picker.current?.click()}><Glyph name="image"/>{c.addImage}</button>
    </fieldset>
    <div className={styles.hint}><span data-over={issues.includes("requestLong")?"true":"false"}>{c.bytes(bytes,LIMITS.requestBytes)}</span></div>
    {shown&&issues.length>0&&<div id={`${id}-issues`} role="alert">{issues.map(issue=><p key={issue} className={styles.fieldError}>{c.issue[issue]}</p>)}</div>}
    {error&&<p className={styles.notice} data-tone="danger" role="alert">{error}</p>}
    <div className={styles.actions}>
      <button type="submit" className={styles.primary} disabled={busy||!dirty}>{busy?c.saving:c.save}</button>
      <button type="button" className={styles.secondary} disabled={busy} onClick={onCancel}>{c.discard}</button>
    </div>
  </form>;
}

function Inspector({departmentId,draft,c,language,coordinatorOn,busy,onEdit,onDelete,onSend,onUpdateQueued,onOpenQueue,note,error}:{departmentId:string;draft:Draft;c:Copy;language:Language;coordinatorOn:boolean;busy:boolean;onEdit:()=>void;onDelete:()=>void;onSend:(mode:"simulated"|"live")=>void;onUpdateQueued:()=>void;onOpenQueue:()=>void;note:string;error:string}){
  const [mode,setMode]=useState<"simulated"|"live">("simulated");
  const [asking,setAsking]=useState(false);
  const heading=useRef<HTMLHeadingElement>(null);
  const ask=useRef<HTMLButtonElement>(null);
  useEffect(()=>{heading.current?.focus()},[draft.id]);
  useEffect(()=>{if(asking)ask.current?.focus()},[asking]);
  const queue=draft.queue;
  const completed=draft.status==="completed";
  return <article className={styles.inspector} aria-labelledby={`insp-${draft.id}`}>
    <div className={styles.inspectorHead}>
      <h4 id={`insp-${draft.id}`} ref={heading} tabIndex={-1}>{draft.title}</h4>
      <div className={styles.rowMeta}><StatusChip state={draft.status} language={language}/><span>{c.criteria(draft.criteria.length)}</span>{draft.images.length>0&&<span>{c.images(draft.images.length)}</span>}<span>{c.updated(relative(language,draft.updatedAt))}</span></div>
    </div>
    {draft.origin==="mcp"&&<p className={styles.notice} data-tone="info" role="note"><strong>{c.viaTool(draft.tokenName??"MCP")}.</strong> {c.viaToolNote}</p>}
    {queue&&<p className={styles.notice} data-tone="info" role="status">{queue.state==="active"?c.queuedRunning:c.queuedAt(queue.position)}{" "}<button type="button" className={styles.link} onClick={onOpenQueue}>{c.openQueue}</button></p>}
    {queue?.changed&&<div className={styles.notice} data-tone="warn" role="status"><p style={{margin:0}}>{c.changed}</p>{queue.state==="pending"&&<div className={styles.actions}><button type="button" className={styles.secondary} disabled={busy} onClick={onUpdateQueued}><Glyph name="refresh"/>{c.updateQueued}</button></div>}</div>}
    {completed&&<p className={styles.notice} data-tone="info" role="note">{c.completedNote}</p>}
    {note&&<p className={styles.notice} data-tone="info" role="status">{note}</p>}
    {error&&<p className={styles.notice} data-tone="danger" role="alert">{error}</p>}
    <section className={styles.section} aria-label={c.description}><h5>{c.description}</h5>{draft.description?<ChatMarkdown text={draft.description} language={language}/>:<p className={styles.sub}>{c.noDescription}</p>}</section>
    <section className={styles.section} aria-label={c.acceptance}><h5>{c.acceptance}</h5>{draft.criteria.length?<ol className={styles.criteria}>{draft.criteria.map((t,n)=><li key={n}><ChatMarkdown text={t} language={language}/></li>)}</ol>:<p className={styles.sub}>{c.noCriteria}</p>}</section>
    <section className={styles.section} aria-label={c.references}><h5>{c.references}</h5>{draft.refs.length?<><ul className={styles.refs}>{draft.refs.map(r=><li key={r}><code>{r}</code></li>)}</ul><p className={styles.sub}>{c.refsNote}</p></>:<p className={styles.sub}>{c.noReferences}</p>}</section>
    <section className={styles.section} aria-label={c.imagesTitle}><h5>{c.imagesTitle}</h5>{draft.images.length?<ImageGrid departmentId={departmentId} draft={draft} c={c}/>:<p className={styles.sub}>{c.noImages}</p>}<p className={styles.sub}>{c.imagesNote}</p>{imageDelivery(draft.images.length).asFiles>0&&<p className={styles.notice} data-tone="warn" role="note">{c.imageSplit(imageDelivery(draft.images.length).asImages,imageDelivery(draft.images.length).asFiles)}</p>}</section>
    {!completed&&(asking
      ?<div className={styles.notice} data-tone="danger" role="alertdialog" aria-labelledby={`del-${draft.id}`}><p id={`del-${draft.id}`} style={{margin:0}}>{c.deleteQuestion(draft.title)}</p>
        <div className={styles.actions}><button ref={ask} type="button" className={styles.danger} disabled={busy} onClick={()=>{setAsking(false);onDelete()}}>{c.confirmDelete}</button><button type="button" className={styles.secondary} onClick={()=>setAsking(false)}>{c.cancel}</button></div></div>
      :<div className={styles.actions}>
        {draft.status==="draft"&&<button type="button" className={styles.primary} disabled={busy||!coordinatorOn} aria-describedby={!coordinatorOn?`off-${draft.id}`:undefined} onClick={()=>onSend(simulationAvailable?mode:"live")}><Glyph name="send"/>{busy?c.sending:c.sendToQueue}</button>}
        {draft.status==="draft"&&simulationAvailable&&<label className={styles.pick}>{c.runWith}<select value={mode} onChange={e=>setMode(e.target.value as "simulated"|"live")}><option value="simulated">{c.simulated}</option><option value="live">{c.live}</option></select></label>}
        <button type="button" className={styles.secondary} disabled={busy} onClick={onEdit}><Glyph name="edit"/>{c.edit}</button>
        <button type="button" className={`${styles.danger} ${styles.push}`} disabled={busy||draft.status==="queued"} onClick={()=>setAsking(true)}><Glyph name="trash"/>{c.delete}</button>
      </div>)}
    {!coordinatorOn&&draft.status==="draft"&&<p className={styles.sub} id={`off-${draft.id}`}>{c.coordinatorOff}</p>}
  </article>;
}

export function Backlog({departmentId,language,open,coordinatorOn,selectedId,onSelect,onOpenQueue,onChanged}:{departmentId:string;language:Language;open:boolean;coordinatorOn:boolean;selectedId:string|null;onSelect:(id:string|null)=>void;onOpenQueue:()=>void;onChanged:()=>void}){
  const c=copy[language];
  const data=useBacklog(departmentId,open);
  const [filter,setFilter]=useState<"open"|"done">("open");
  const [mode,setMode]=useState<"view"|"edit"|"new">("view");
  const [busy,setBusy]=useState(false);
  const [note,setNote]=useState("");
  const [error,setError]=useState("");
  const [wide,setWide]=useState(true);
  const root=useRef<HTMLDivElement>(null);
  const lastRow=useRef<string|null>(null);
  useLayoutEffect(()=>{
    const el=root.current;if(!el)return;
    const measure=()=>setWide(el.getBoundingClientRect().width>=WIDE);
    measure();
    if(typeof ResizeObserver==="undefined")return;
    const ro=new ResizeObserver(measure);ro.observe(el);return()=>ro.disconnect();
  },[]);
  const {open:openItems,done}=splitByStatus(data.items);
  const [search,setSearch]=useState("");
  const query=search.trim().toLowerCase();
  const group=filter==="open"?openItems:done;
  const shown=query?group.filter(d=>[d.title,d.description,...d.criteria].some(t=>t.toLowerCase().includes(query))):group;
  const searchLabel=language==="es"?"Buscar borradores":"Search drafts";
  const selected=data.items.find(d=>d.id===selectedId)??null;
  // A draft that disappeared (deleted elsewhere) clears the selection instead of showing a ghost.
  useEffect(()=>{if(selectedId&&data.status==="ready"&&!selected&&mode==="view")onSelect(null)},[selectedId,selected,data.status,mode,onSelect]);
  const pick=(id:string)=>{setMode("view");setNote("");setError("");lastRow.current=id;onSelect(id)};
  const back=()=>{setMode("view");setNote("");setError("");onSelect(null);window.requestAnimationFrame(()=>{const id=lastRow.current;if(id)root.current?.querySelector<HTMLElement>(`[data-draft="${CSS.escape(id)}"]`)?.focus()})};
  async function act<T>(work:()=>Promise<T>,after?:(result:T)=>void){
    setBusy(true);setError("");
    try{const result=await work();after?.(result);onChanged()}catch(err){
      const code=errorCode(err);setError(errorText(language,code));
      if(code==="backlog.stale"||code==="backlog.notFound")void data.reload();
    }finally{setBusy(false)}
  }
  const send=(draft:Draft,runMode:"simulated"|"live")=>act(()=>queueEnqueue(departmentId,draft.id,runMode,language,enqueueKey(draft.id,draft.revision)),entry=>{
    setNote(entry.state==="active"?c.sentRunning:c.sentNote(entry.position));void data.reload();
  });
  const showDetail=mode!=="view"||!!selected;
  const detailActive=!wide&&showDetail;
  return <div className={styles.root} ref={root}>
    <div className={styles.bar}>
      <h3>{c.title}<small>{openItems.length}</small></h3>
      <button type="button" className={styles.primary} onClick={()=>{setMode("new");setNote("");setError("");onSelect(null)}}><Glyph name="plus"/>{c.new}</button>
    </div>
    <p className={styles.sub}>{c.sub}</p>
    <div className={styles.split} data-wide={wide?"true":"false"} data-empty={!data.items.length&&!showDetail} data-detail={detailActive?"true":"false"}>
      <div className={styles.listPane}>
        <div className={tabStrip+" "+styles.filters} role="group" aria-label={c.filters}>
          <button type="button" aria-pressed={filter==="open"} onClick={()=>setFilter("open")}><TabIcon name="inbox"/>{c.filterOpen} ({openItems.length})</button>
          <button type="button" aria-pressed={filter==="done"} onClick={()=>setFilter("done")}><TabIcon name="done"/>{c.filterDone} ({done.length})</button>
        </div>
        {data.status==="loading"&&<p className={styles.sub} role="status">{c.loading}</p>}
        {data.status==="error"&&<div className={styles.empty}><p role="alert">{c.failed}</p><button type="button" className={styles.secondary} onClick={()=>void data.reload()}>{c.retry}</button></div>}
        {data.stale&&<p className={styles.sub} role="status">{c.stale}</p>}
        {(data.items.length>0||search)&&<input type="search" className={styles.search} aria-label={searchLabel} placeholder={searchLabel} value={search} onChange={e=>setSearch(e.target.value)}/>}
        {query&&<span className={styles.sub} role="status">{shown.length} / {group.length}</span>}
        {data.status==="ready"&&!query&&shown.length===0&&<div className={styles.empty}><p><strong>{filter==="open"?c.emptyTitle:c.emptyDone}</strong></p>{filter==="open"&&<p>{c.emptyBody}</p>}</div>}
        {shown.length>0&&<ul className={styles.items} aria-label={c.list}>{shown.map(d=><li key={d.id}>
          <button type="button" className={styles.row} data-draft={d.id} data-tone={toneOfDraft(d)} aria-current={selectedId===d.id&&mode==="view"?"true":undefined} onClick={()=>pick(d.id)}>
            <span className={styles.rowTitle}>{d.title}</span>
            <span className={styles.rowMeta}><StatusChip state={d.status==="queued"&&d.queue?.state==="active"?"running":d.status} language={language} short/><span>{c.criteria(d.criteria.length)}</span>{d.images.length>0&&<span>{c.images(d.images.length)}</span>}{d.origin==="mcp"&&<span title={c.viaTool(d.tokenName??"MCP")}>MCP</span>}{d.queue?.changed&&<span>{language==="es"?"editado":"edited"}</span>}</span>
          </button></li>)}</ul>}
      </div>
      <div className={styles.detailPane}>
        {!wide&&showDetail&&<button type="button" className={styles.back} onClick={back}><Glyph name="back"/>{c.back}</button>}
        {mode==="new"&&<div className={styles.inspector}><DraftForm key="new" departmentId={departmentId} draft={null} c={c} language={language} onCancel={back} onSaved={(saved,message)=>{data.replace(saved);setSearch("");setMode("view");lastRow.current=saved.id;onSelect(saved.id);setNote(message??"");onChanged();void data.reload()}}/></div>}
        {mode==="edit"&&selected&&<div className={styles.inspector}><DraftForm key={`${selected.id}-${selected.revision}`} departmentId={departmentId} draft={selected} c={c} language={language} onCancel={()=>setMode("view")} onSaved={(saved,message)=>{data.replace(saved);if(message){setMode("view");setNote(message);onChanged();void data.reload()}}}/></div>}
        {mode==="view"&&selected&&<Inspector departmentId={departmentId} draft={selected} c={c} language={language} coordinatorOn={coordinatorOn} busy={busy} note={note} error={error}
          onEdit={()=>{setNote("");setError("");setMode("edit")}}
          onDelete={()=>void act(()=>backlogDelete(departmentId,selected.id),()=>{setNote(c.discarded);onSelect(null);void data.reload()})}
          onSend={m=>void send(selected,m)}
          onUpdateQueued={()=>{if(selected.queue)void act(()=>queueRefresh(departmentId,selected.queue!.id),()=>{void data.reload()})}}
          onOpenQueue={onOpenQueue}/>}
        {mode==="view"&&!selected&&wide&&shown.length>0&&<div className={styles.empty}><p>{note||c.select}</p></div>}
      </div>
    </div>
  </div>;
}
