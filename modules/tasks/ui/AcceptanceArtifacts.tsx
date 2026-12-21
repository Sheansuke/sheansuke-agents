import React,{useEffect,useId,useRef,useState} from "react";
import {addArtifact,artifactContent,importArtifact,linkArtifact,removeArtifact} from "./api";
import {ARTIFACT_ACCEPT,artifactProblem,dimensions,formatBytes,linkable,localProblem,orderArtifacts,readAsBase64,type ArtifactProblem} from "./artifactView";
import type {AcceptanceCriterion,ArtifactStaleReason,TaskAcceptance,TaskArtifact,TaskArtifacts} from "./types";
import styles from "./AcceptanceArtifacts.module.css";

const text={
  es:{
    section:"Capturas",help:"Una captura ayuda a revisar un estado visual. No demuestra por sí sola que el criterio se cumpla.",
    attach:"Adjuntar captura",attaching:"Adjuntando…",linkExisting:"Vincular una imagen de la tarea",linkAction:"Vincular",unlink:"Desvincular",
    open:"Ampliar",openLabel:(n:string)=>`Ampliar la captura ${n}`,thumbLoading:"Cargando miniatura…",thumbError:"No se pudo cargar la miniatura.",
    viewer:"Captura",close:"Cerrar",fullLoading:"Cargando imagen…",fullError:"No se pudo cargar la imagen.",
    provenance:"Procedencia",verified:"Verificado por la app",declared:"Declarado",name:"Nombre",origin:"Origen",added:"Incorporada",format:"Formato",size:"Tamaño",dimensions:"Dimensiones",
    hash:"Huella SHA-256",step:"Paso",source:"Archivo de origen",validity:"Vigencia",linked:"Vinculada",
    origins:{manualUpload:"Adjuntada por ti desde la app",taskFile:"Archivo registrado de la tarea"},
    unknownLabel:"Vigencia desconocida",unknown:"La app no puede comprobar que la captura corresponda al estado actual del trabajo.",
    staleLabel:"Desactualizada",stale:{removed:"la imagen se quitó de la tarea",criterionChanged:"el criterio cambió después de vincularla",retried:"el paso se reintentó después",fileUndone:"el cambio del archivo de origen se deshizo",fileGone:"el cambio de origen ya no está registrado"} as Record<ArtifactStaleReason,string>,
    removedRecord:"Imagen quitada: queda solo su registro.",
    task:"Artefactos de la tarea",taskHelp:"Imágenes de la tarea que aún no usa ningún criterio. Adjuntar o incorporar es opcional y no ejecuta nada.",
    candidates:"Imágenes registradas en los cambios de la tarea",candidatesHelp:"Salen del registro de archivos de esta tarea; no se busca en el repositorio.",import:"Incorporar",importing:"Incorporando…",
    linkTo:"Vincular a un criterio",chooseCriterion:"Elige un criterio",criterion:(n:number)=>`Criterio ${n}`,remove:"Quitar de la tarea",confirmRemove:"Confirmar: quitar",cancel:"Cancelar",
    saved:"Guardado.",
    problems:{tooLarge:"La imagen supera los 8 MB.",unsupportedFormat:"Formato no admitido. Usa PNG, JPEG, WebP o GIF.",imageTooBig:"La imagen es demasiado grande en píxeles.",invalidImage:"El archivo no es una imagen válida.",empty:"El archivo está vacío.",limit:"La tarea ya tiene el máximo de imágenes. Quita alguna.",unavailable:"Ese archivo ya no está disponible para incorporar.",sourceChanged:"El archivo cambió después de que el agente lo escribiera. Adjúntalo manualmente si es el correcto.",altered:"El archivo guardado no coincide con su huella y no se muestra.",notFound:"La imagen ya no existe.",evidenceChanged:"La evidencia cambió. Se actualizó la vista.",unknownCriterion:"Ese criterio no pertenece a esta tarea.",failed:"No se pudo completar la acción. Inténtalo de nuevo."} as Record<ArtifactProblem,string>,
  },
  en:{
    section:"Screenshots",help:"A screenshot helps review a visual state. It does not prove on its own that the criterion is met.",
    attach:"Attach screenshot",attaching:"Attaching…",linkExisting:"Link an image of the task",linkAction:"Link",unlink:"Unlink",
    open:"Enlarge",openLabel:(n:string)=>`Enlarge the screenshot ${n}`,thumbLoading:"Loading thumbnail…",thumbError:"Could not load the thumbnail.",
    viewer:"Screenshot",close:"Close",fullLoading:"Loading image…",fullError:"Could not load the image.",
    provenance:"Provenance",verified:"Verified by the app",declared:"Declared",name:"Name",origin:"Origin",added:"Added",format:"Format",size:"Size",dimensions:"Dimensions",
    hash:"SHA-256",step:"Step",source:"Source file",validity:"Validity",linked:"Linked",
    origins:{manualUpload:"Attached by you from the app",taskFile:"Recorded file of the task"},
    unknownLabel:"Validity unknown",unknown:"The app cannot check that the screenshot matches the current state of the work.",
    staleLabel:"Outdated",stale:{removed:"the image was removed from the task",criterionChanged:"the criterion changed after it was linked",retried:"the step was retried afterwards",fileUndone:"the source file change was undone",fileGone:"the source change is no longer recorded"} as Record<ArtifactStaleReason,string>,
    removedRecord:"Image removed: only its record is kept.",
    task:"Task artifacts",taskHelp:"Images of the task that no criterion uses yet. Attaching or importing is optional and runs nothing.",
    candidates:"Images recorded in the task's changes",candidatesHelp:"They come from this task's file log; the repository is not searched.",import:"Import",importing:"Importing…",
    linkTo:"Link to a criterion",chooseCriterion:"Choose a criterion",criterion:(n:number)=>`Criterion ${n}`,remove:"Remove from the task",confirmRemove:"Confirm: remove",cancel:"Cancel",
    saved:"Saved.",
    problems:{tooLarge:"The image is over 8 MB.",unsupportedFormat:"Unsupported format. Use PNG, JPEG, WebP or GIF.",imageTooBig:"The image is too large in pixels.",invalidImage:"The file is not a valid image.",empty:"The file is empty.",limit:"The task already has the maximum number of images. Remove one.",unavailable:"That file is no longer available to import.",sourceChanged:"The file changed after the agent wrote it. Attach it manually if it is the right one.",altered:"The stored file does not match its hash and is not shown.",notFound:"The image no longer exists.",evidenceChanged:"The evidence changed. The view was refreshed.",unknownCriterion:"That criterion does not belong to this task.",failed:"The action could not be completed. Try again."} as Record<ArtifactProblem,string>,
  },
};
type Copy=typeof text.es;
export type ArtifactContext={departmentId:string;taskId:string;language:"es"|"en"};
const copyOf=(language:"es"|"en")=>text[language];
const shortHash=(h:string)=>`${h.slice(0,12)}…`;

/** Runs one engine call and keeps the answer; the message is shown next to the controls (success or a worded problem). */
function useAction(onData:(data:TaskAcceptance)=>void,c:Copy){
  const [busy,setBusy]=useState<string|null>(null);
  const [message,setMessage]=useState<{kind:"ok"|"error";text:string}|null>(null);
  async function run(label:string,job:()=>Promise<TaskAcceptance>){
    setBusy(label);setMessage(null);
    try{onData(await job());setMessage({kind:"ok",text:c.saved})}
    catch(e){setMessage({kind:"error",text:c.problems[artifactProblem(e)]})}
    finally{setBusy(null)}
  }
  return {busy,message,run,setMessage};
}

function Thumb({artifact,ctx,c,onOpen}:{artifact:TaskArtifact;ctx:ArtifactContext;c:Copy;onOpen:()=>void}){
  const [state,setState]=useState<{url:string}|"loading"|"error">("loading");
  useEffect(()=>{
    let current=true;
    setState("loading");
    if(artifact.removed){setState("error");return}
    artifactContent(ctx.departmentId,ctx.taskId,artifact.id,"thumb").then(v=>{if(current)setState({url:v.dataUrl})},()=>{if(current)setState("error")});
    return ()=>{current=false};
  },[ctx.departmentId,ctx.taskId,artifact.id,artifact.removed,artifact.verified.sha256]);
  const name=artifact.declared.name;
  if(artifact.removed)return <span className={styles.thumbBox} data-state="removed" role="img" aria-label={c.removedRecord}>—</span>;
  if(typeof state==="object")return <button type="button" className={styles.thumbButton} aria-label={c.openLabel(name)} onClick={onOpen}><img src={state.url} alt="" width={artifact.verified.width} height={artifact.verified.height}/></button>;
  return <span className={styles.thumbBox} data-state={state} role={state==="error"?"alert":"status"}>{state==="error"?c.thumbError:c.thumbLoading}</span>;
}

function Validity({artifact,c}:{artifact:TaskArtifact;c:Copy}){
  return artifact.validity==="stale"&&artifact.staleReason
    ?<span className={styles.chip} data-tone="stale">{c.staleLabel}: {c.stale[artifact.staleReason]}</span>
    :<span className={styles.chip} data-tone="unknown" title={c.unknown}>{c.unknownLabel}</span>;
}

function Facts({artifact,c,full}:{artifact:TaskArtifact;c:Copy;full?:boolean}){
  const v=artifact.verified;
  return <dl className={styles.facts}>
    <div><dt>{c.origin}</dt><dd>{c.origins[v.origin]}</dd></div>
    <div><dt>{c.added}</dt><dd>{v.addedAt}</dd></div>
    {v.step!=null&&<div><dt>{c.step}</dt><dd>{v.step}</dd></div>}
    {full&&<>
      <div><dt>{c.format}</dt><dd>{v.format.toUpperCase()}</dd></div>
      <div><dt>{c.dimensions}</dt><dd>{dimensions(v)}</dd></div>
      <div><dt>{c.size}</dt><dd>{formatBytes(v.bytes)}</dd></div>
      <div><dt>{c.hash}</dt><dd><code title={v.sha256}>{shortHash(v.sha256)}</code></dd></div>
      {artifact.sourcePath&&<div><dt>{c.source}</dt><dd title={artifact.sourcePath}>{artifact.sourcePath}</dd></div>}
      {artifact.linkedAt&&<div><dt>{c.linked}</dt><dd>{artifact.linkedAt}</dd></div>}
    </>}
  </dl>;
}

/** The enlarged view: a native modal dialog (Esc closes it, focus stays inside and returns to the control that opened it). */
function Viewer({artifact,ctx,c,onClose}:{artifact:TaskArtifact;ctx:ArtifactContext;c:Copy;onClose:()=>void}){
  const dialog=useRef<HTMLDialogElement>(null);
  const opener=useRef<Element|null>(typeof document==="undefined"?null:document.activeElement);
  const title=useId();
  // Closing (Esc, the button or the backdrop) unmounts the dialog, so focus goes back to the control that opened it explicitly.
  const finish=()=>{onClose();const back=opener.current;window.setTimeout(()=>{if(back instanceof HTMLElement&&back.isConnected)back.focus()},0)};
  const [image,setImage]=useState<string|"loading"|"error">("loading");
  useEffect(()=>{const d=dialog.current;if(d&&!d.open)d.showModal();return ()=>{if(d?.open)d.close()}},[]);
  useEffect(()=>{
    let current=true;
    setImage("loading");
    artifactContent(ctx.departmentId,ctx.taskId,artifact.id,"full").then(v=>{if(current)setImage(v.dataUrl)},()=>{if(current)setImage("error")});
    return ()=>{current=false};
  },[ctx.departmentId,ctx.taskId,artifact.id]);
  return <dialog ref={dialog} className={styles.viewer} aria-labelledby={title} onClose={finish} onCancel={finish}>
    <header className={styles.viewerHead}>
      <h4 id={title}>{c.viewer}: {artifact.declared.name}</h4>
      <button type="button" className="compact" autoFocus onClick={finish}>{c.close}</button>
    </header>
    <div className={styles.viewerBody}>
      {image==="loading"&&<p role="status">{c.fullLoading}</p>}
      {image==="error"&&<p role="alert" className={styles.error}>{c.fullError}</p>}
      {image!=="loading"&&image!=="error"&&<img src={image} alt={artifact.declared.name} className={styles.full}/>}
      <section aria-label={c.provenance}>
        <h5>{c.provenance}</h5>
        <p className={styles.note}>{c.verified}</p>
        <Facts artifact={artifact} c={c} full/>
        <p className={styles.note}>{c.declared}: {c.name} — {artifact.declared.name}</p>
        <p><Validity artifact={artifact} c={c}/></p>
        {artifact.validity==="unknown"&&<p className={styles.note}>{c.unknown}</p>}
        <p className={styles.note}>{c.help}</p>
      </section>
    </div>
  </dialog>;
}

function AttachButton({label,busy,onFile,c}:{label:string;busy:boolean;onFile:(file:File)=>void;c:Copy}){
  const input=useRef<HTMLInputElement>(null);
  return <>
    <input ref={input} type="file" accept={ARTIFACT_ACCEPT} hidden tabIndex={-1} onChange={e=>{const f=e.target.files?.[0];e.target.value="";if(f)onFile(f)}}/>
    <button type="button" className="alt compact" disabled={busy} onClick={()=>input.current?.click()}>{busy?c.attaching:label}</button>
  </>;
}

async function attach(ctx:ArtifactContext,file:File,criterionId?:string):Promise<TaskAcceptance>{
  const problem=localProblem(file);
  if(problem)throw Error("artifact."+problem);
  return addArtifact(ctx.departmentId,ctx.taskId,file.name,await readAsBase64(file),criterionId);
}

function Message({message}:{message:{kind:"ok"|"error";text:string}|null}){
  return <small role={message?.kind==="error"?"alert":"status"} className={message?.kind==="error"?styles.error:undefined}>{message?.text??""}</small>;
}

/** The screenshots linked to the selected criterion, with the optional actions to attach or link one. Without any, only the actions show. */
export function CriterionArtifacts({criterion,ctx,unlinked,onData}:{criterion:AcceptanceCriterion;ctx:ArtifactContext;unlinked:TaskArtifact[];onData:(data:TaskAcceptance)=>void}){
  const c=copyOf(ctx.language);
  const {busy,message,run}=useAction(onData,c);
  const [viewing,setViewing]=useState<TaskArtifact|null>(null);
  const [pick,setPick]=useState("");
  const items=orderArtifacts(criterion.artifacts??[]);
  const options=linkable(unlinked);
  const heading=useId();
  return <section className={styles.section} aria-labelledby={heading}>
    <h5 id={heading}>{c.section}{items.length>0&&<small> · {items.length}</small>}</h5>
    {items.length>0&&<p className={styles.note}>{c.help}</p>}
    {items.length>0&&<ul className={styles.list}>{items.map(a=><li key={a.id} className={styles.item} data-stale={a.validity==="stale"}>
      <Thumb artifact={a} ctx={ctx} c={c} onOpen={()=>setViewing(a)}/>
      <div className={styles.meta}>
        <strong title={a.declared.name}>{a.declared.name}</strong>
        <Facts artifact={a} c={c}/>
        <Validity artifact={a} c={c}/>
        <div className={styles.actions}>
          {!a.removed&&<button type="button" className="alt compact" onClick={()=>setViewing(a)}>{c.open}</button>}
          <button type="button" className="alt compact" disabled={busy!==null} onClick={()=>void run("unlink",()=>linkArtifact(ctx.departmentId,ctx.taskId,a.id,criterion.id,false))}>{c.unlink}</button>
        </div>
      </div>
    </li>)}</ul>}
    <div className={styles.actions}>
      <AttachButton label={c.attach} busy={busy==="attach"} c={c} onFile={f=>void run("attach",()=>attach(ctx,f,criterion.id))}/>
      {options.length>0&&<>
        <label className={styles.pick}><span>{c.linkExisting}</span>
          <select value={pick} onChange={e=>setPick(e.target.value)}><option value="">—</option>{options.map(a=><option key={a.id} value={a.id}>{a.declared.name} ({dimensions(a.verified)})</option>)}</select></label>
        <button type="button" className="alt compact" disabled={!pick||busy!==null} onClick={()=>void run("link",()=>linkArtifact(ctx.departmentId,ctx.taskId,pick,criterion.id,true)).then(()=>setPick(""))}>{c.linkAction}</button>
      </>}
      <Message message={message}/>
    </div>
    {viewing&&<Viewer artifact={viewing} ctx={ctx} c={c} onClose={()=>setViewing(null)}/>}
  </section>;
}

/** Secondary section of the tab: images of the task that no criterion uses, plus the recorded image files that can be imported. Optional. */
export function TaskArtifactsPanel({data,ctx,onData}:{data:TaskAcceptance;ctx:ArtifactContext;onData:(data:TaskAcceptance)=>void}){
  const c=copyOf(ctx.language);
  const info:TaskArtifacts|undefined=data.artifacts;
  const {busy,message,run}=useAction(onData,c);
  const [viewing,setViewing]=useState<TaskArtifact|null>(null);
  const [target,setTarget]=useState<Record<string,string>>({});
  const [confirming,setConfirming]=useState<string|null>(null);
  if(!info)return null;
  const count=info.unlinked.length;
  return <details className={styles.panel}>
    <summary>{c.task} ({count + info.candidates.length})</summary>
    <p className={styles.note}>{c.taskHelp}</p>
    {count>0&&<ul className={styles.list}>{info.unlinked.map(a=><li key={a.id} className={styles.item} data-stale={a.validity==="stale"}>
      <Thumb artifact={a} ctx={ctx} c={c} onOpen={()=>setViewing(a)}/>
      <div className={styles.meta}>
        <strong title={a.declared.name}>{a.declared.name}</strong>
        <Facts artifact={a} c={c}/>
        <Validity artifact={a} c={c}/>
        <div className={styles.actions}>
          <button type="button" className="alt compact" onClick={()=>setViewing(a)}>{c.open}</button>
          {data.criteria.length>0&&<>
            <label className={styles.pick}><span>{c.linkTo}</span>
              <select value={target[a.id]??""} onChange={e=>setTarget(t=>({...t,[a.id]:e.target.value}))}><option value="">{c.chooseCriterion}</option>{data.criteria.map(k=><option key={k.id} value={k.id}>{c.criterion(k.number)}</option>)}</select></label>
            <button type="button" className="alt compact" disabled={!target[a.id]||busy!==null} onClick={()=>void run("link",()=>linkArtifact(ctx.departmentId,ctx.taskId,a.id,target[a.id],true))}>{c.linkAction}</button>
          </>}
          {confirming===a.id
            ?<><button type="button" className="compact" disabled={busy!==null} onClick={()=>{setConfirming(null);void run("remove",()=>removeArtifact(ctx.departmentId,ctx.taskId,a.id))}}>{c.confirmRemove}</button>
              <button type="button" className="alt compact" onClick={()=>setConfirming(null)}>{c.cancel}</button></>
            :<button type="button" className="alt compact" disabled={busy!==null} onClick={()=>setConfirming(a.id)}>{c.remove}</button>}
        </div>
      </div>
    </li>)}</ul>}
    {info.candidates.length>0&&<div className={styles.candidates}>
      <h5>{c.candidates}</h5>
      <p className={styles.note}>{c.candidatesHelp}</p>
      <ul className={styles.list}>{info.candidates.map(k=><li key={k.entryId} className={styles.candidate}>
        <span title={k.path}>{k.name}{k.step!=null&&<small> · {c.step} {k.step}</small>}</span>
        <button type="button" className="alt compact" disabled={busy!==null} onClick={()=>void run("import",()=>importArtifact(ctx.departmentId,ctx.taskId,k.entryId))}>{busy==="import"?c.importing:c.import}</button>
      </li>)}</ul>
    </div>}
    <div className={styles.actions}>
      <AttachButton label={c.attach} busy={busy==="attach"} c={c} onFile={f=>void run("attach",()=>attach(ctx,f))}/>
      <Message message={message}/>
    </div>
    {viewing&&<Viewer artifact={viewing} ctx={ctx} c={c} onClose={()=>setViewing(null)}/>}
  </details>;
}
