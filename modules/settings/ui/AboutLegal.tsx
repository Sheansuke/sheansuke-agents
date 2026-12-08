import React,{useEffect,useState} from "react";
import {invoke,isTauri} from "@tauri-apps/api/core";
import type {Language} from "../../../web/types";

/** Settings › General › About and legal: the app version, its license and links to the license, terms and FAQ. The
 *  addresses come from the engine (fixed GitHub pages); the desktop app opens them in the system browser through its own
 *  command (it only accepts the names license, terms and faq), the web mode in a new tab. */
type About={version:string;license:string;copyright:string;links:Record<"license"|"terms"|"faq",string>};
const TEXT={
  es:{title:"Acerca de y legal",version:"Versión",license:"Licencia",links:{license:"Licencia (texto completo)",terms:"Términos de uso",faq:"Preguntas frecuentes"},draft:"Los términos y las preguntas frecuentes son borradores pendientes de revisión legal.",unavailable:"No pude leer la información de la app."},
  en:{title:"About and legal",version:"Version",license:"License",links:{license:"License (full text)",terms:"Terms of Use",faq:"FAQ"},draft:"The terms and the FAQ are drafts pending legal review.",unavailable:"I could not read the app's information."},
};
async function loadAbout():Promise<About>{
  if(isTauri())return invoke<About>("about_info");
  const r=await fetch("/api/about");
  if(!r.ok)throw new Error(String(r.status));
  return r.json();
}

export function AboutLegal({language}:{language:Language}){
  const t=TEXT[language];
  const [about,setAbout]=useState<About|null>(null);
  const [failed,setFailed]=useState(false);
  useEffect(()=>{let alive=true;loadAbout().then(a=>{if(alive)setAbout(a)}).catch(()=>{if(alive)setFailed(true)});return()=>{alive=false}},[]);
  return <section className="settings-about" aria-label={t.title}>
    <h3>{t.title}</h3>
    {failed&&<p role="alert">{t.unavailable}</p>}
    {about&&<>
      <ul className="about-facts">
        <li>{t.version}: <b>{about.version}</b></li>
        <li>{t.license}: <b>{about.license}</b> · {about.copyright}</li>
      </ul>
      <ul className="about-links">{(Object.keys(t.links) as Array<keyof typeof t.links>).map(name=>
        <li key={name}><a href={about.links[name]} target="_blank" rel="noopener noreferrer" onClick={e=>{if(isTauri()){e.preventDefault();void invoke("open_legal_link",{name})}}}>{t.links[name]}</a></li>)}</ul>
      <p className="about-draft">{t.draft}</p>
    </>}
  </section>;
}
