import {isTauri} from "@tauri-apps/api/core";

/**
 * The local web mode is protected by a secret of the run: the program opens (and prints) a link that carries it
 * (`/?token=…`). This keeps it for the tab, removes it from the address bar and sends it in `X-Sheansuke-UI` with every
 * request to the engine, so another program on the computer that does not have the link cannot use the API. The desktop app
 * talks to its engine without HTTP and needs none of this.
 */
const KEY="sheansuke-web-token";
let token:string|null=null;

const spanish=()=>localStorage.getItem("department-language")==="es"||(localStorage.getItem("department-language")===null&&navigator.language.startsWith("es"));

/** Covers the page with a message (built with DOM nodes only, no HTML strings). */
function showMessage(title:string,body:string){
  if(document.getElementById("web-session-message"))return;
  const box=document.createElement("div");
  box.id="web-session-message";
  box.setAttribute("role","alert");
  box.style.cssText="position:fixed;inset:0;z-index:100000;display:grid;place-items:center;padding:24px;background:#1b2a2e;color:#f2f6f7;font:16px/1.5 system-ui,sans-serif;text-align:center";
  const card=document.createElement("div");
  card.style.cssText="max-width:520px";
  const heading=document.createElement("h1");
  heading.textContent=title;
  heading.style.cssText="font-size:1.3rem;margin:0 0 12px";
  const text=document.createElement("p");
  text.textContent=body;
  card.append(heading,text);
  box.append(card);
  document.body.append(box);
}
const missingMessage=()=>spanish()
  ?["Abre Sheansuke Agents con su enlace","Esta página necesita el enlace completo que abre el programa al iniciar (también aparece en la ventana de comandos y lleva un código ?token=…). Ciérrala y usa ese enlace."]
  :["Open Sheansuke Agents with its link","This page needs the full link the program opens when it starts (it is also shown in the command window and carries a ?token=… code). Close it and use that link."];
const expiredMessage=()=>spanish()
  ?["Esta pestaña es de una ejecución anterior","Sheansuke Agents se reinició y el código de esta pestaña ya no vale. Ciérrala y usa el enlace que el programa abrió al iniciar (también aparece en su ventana de comandos)."]
  :["This tab is from an earlier run","Sheansuke Agents was restarted and this tab's code is no longer valid. Close it and use the link the program opened when it started (also shown in its command window)."];

/** Call before rendering. false: there is no token, a message is shown and the app must not start. */
export function startWebSession():boolean{
  if(isTauri())return true;
  const url=new URL(location.href);
  const given=url.searchParams.get("token");
  if(given){
    try{sessionStorage.setItem(KEY,given)}catch{/* kept only in memory below */}
    url.searchParams.delete("token");
    history.replaceState(null,"",url.pathname+url.search+url.hash);
    token=given;
  }else{
    try{token=sessionStorage.getItem(KEY)}catch{token=null}
  }
  if(!token){const [title,body]=missingMessage();showMessage(title,body);return false}
  const original=window.fetch.bind(window);
  window.fetch=(input:RequestInfo|URL,init?:RequestInit)=>{
    let target:URL;
    try{target=new URL(typeof input==="string"?input:input instanceof URL?input.href:input.url,location.href)}catch{return original(input,init)}
    if(target.origin!==location.origin||!target.pathname.startsWith("/api/"))return original(input,init);
    const headers=new Headers(init?.headers??(input instanceof Request?input.headers:undefined));
    headers.set("X-Sheansuke-UI",token!);
    return original(input,{...init,headers}).then(response=>{
      if(response.status===401){const [title,body]=expiredMessage();showMessage(title,body)}
      return response;
    });
  };
  return true;
}

/** `?token=…` for the event stream of a run (an EventSource cannot set headers); empty in the desktop app. */
export const webTokenQuery=()=>isTauri()||!token?"":`?token=${encodeURIComponent(token)}`;
