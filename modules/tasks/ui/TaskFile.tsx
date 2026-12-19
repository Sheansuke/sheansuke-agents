import React,{useEffect,useState} from "react";
import {taskFile} from "../../agent-flow";
import styles from "./TaskFile.module.css";

export type FileContext={departmentId:string;taskId:string;es:boolean};
type Props=FileContext&{path:string};

export function FileActions({departmentId,taskId,path,es}:Props){
  const [status,setStatus]=useState("");
  async function run(operation:"reveal"|"code"|"cursor"|"copy"){
    setStatus("…");
    try{
      if(operation==="copy")await navigator.clipboard.writeText(path);
      else await taskFile(departmentId,taskId,path,operation);
      setStatus(operation==="copy"?(es?"Ruta copiada":"Path copied"):"");
    }catch{setStatus(es?"Acción fallida. Comprueba el archivo y la aplicación.":"Action failed. Check the file and application.")}
  }
  return <div className={styles.actions}>
    {(["reveal","code","cursor","copy"] as const).map((op,i)=><button type="button" className="alt compact" key={op} disabled={status==="…"} onClick={()=>void run(op)}>
      {[es?"Mostrar en carpeta":"Show in folder","VS Code","Cursor",es?"Copiar ruta":"Copy path"][i]}
    </button>)}
    {status&&<small role="status">{status}</small>}
  </div>
}

export function TaskFile(props:Props){
  const {departmentId,taskId,path,es}=props;
  const [revision,setRevision]=useState(0);
  const [result,setResult]=useState<Awaited<ReturnType<typeof taskFile>>|null>(null);
  useEffect(()=>{
    let current=true;
    taskFile(departmentId,taskId,path,"preview").then(value=>{if(current)setResult(value)},()=>{if(current)setResult({})});
    return ()=>{current=false};
  },[departmentId,taskId,path,revision]);
  return <section className={styles.preview}>
    <header><h4>{path.split(/[\\/]/).pop()}</h4>
      <button type="button" className="alt compact" disabled={!result} onClick={()=>{setResult(null);setRevision(v=>v+1)}}>{es?"Actualizar":"Reload"}</button>
    </header>
    <small title={path}>{path}</small>
    <FileActions {...props}/>
    <strong>{es?"Contenido actual en disco":"Current contents on disk"}</strong>
    {!result?<p role="status">{es?"Leyendo…":"Reading…"}</p>
      :result.binary?<p>{es?"Archivo binario o sin codificación UTF-8":"Binary or non-UTF-8 file"}</p>
      :result.text===undefined?<p>{es?"Archivo inaccesible o protegido.":"File unavailable or protected."}</p>
      :result.text===""?<p>{es?"Archivo vacío":"Empty file"}</p>
      :<pre tabIndex={0}><code>{result.text}</code></pre>}
    {result?.truncated&&<small>{es?"Solo se muestran los primeros 128 KiB.":"Showing the first 128 KiB only."}</small>}
  </section>
}
