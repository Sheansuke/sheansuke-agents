import React,{useCallback,useEffect,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import {backgroundPollAllowed} from "../../notifications";
import styles from "./Migration.module.css";
import {dismissMigrationPreview,migrationPreviews} from "./api";
import {migrationCopy} from "./copy";
import {MigrationCard} from "./MigrationCard";
import type {MigrationPreview} from "./types";

/** Migration previews other tools stored (Settings > MCP). Polled every 5 s while visible; renders nothing while there is none. */
export function MigrationPreviews({language}:{language:Language}){
  const c=migrationCopy(language);
  const [list,setList]=useState<MigrationPreview[]|null>(null);
  const [failed,setFailed]=useState(false);
  const [busy,setBusy]=useState<string|null>(null);
  const alive=useRef(true);
  useEffect(()=>{alive.current=true;return()=>{alive.current=false}},[]);
  const load=useCallback(async()=>{try{const r=await migrationPreviews();if(alive.current){setList(r.previews);setFailed(false)}}catch{if(alive.current)setFailed(true)}},[]);
  useEffect(()=>{void load();const t=window.setInterval(()=>{if(backgroundPollAllowed()&&document.visibilityState==="visible")void load()},5000);return()=>window.clearInterval(t)},[load]);
  async function dismiss(id:string){setBusy(id);try{await dismissMigrationPreview(id)}catch{/* the list reload shows the truth */}finally{if(alive.current)setBusy(null);void load()}}
  if(list!==null&&list.length===0&&!failed)return null;
  return <section aria-labelledby="mig-title" className="ib-inbox">
    <h3 id="mig-title">{c.title}</h3>
    <p className={styles.meta}>{c.hint}</p>
    {failed&&<p className={styles.error} role="alert">{c.loadFailed}</p>}
    <ul className={styles.list}>{(list??[]).map(p=><MigrationCard key={p.id+p.planHash} preview={p} busy={busy===p.id} onDismiss={()=>void dismiss(p.id)} c={c}/>)}</ul>
  </section>;
}
