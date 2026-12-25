import {useEffect,useId,useRef,useState} from "react";
import type {Language} from "../../../web/types";
import type {FlowState} from "./Flow";
import {messageRoute} from "./plan";
import type {PlanBlocker} from "./types";
import styles from "./BlockerDock.module.css";

/** Finds the pending question in the chat (the Tasks lead here). */
export const CHAT_QUESTION="[data-coordinator-question]";

const copy={
  es:{
    title:(name:string)=>`${name} necesita tu respuesta`,waiting:"Esta solicitud no empezará hasta que respondas. El resto del trabajo puede continuar.",reading:"El coordinador está trabajando. Esta solicitud sigue en espera.",answered:"Tu respuesta está anotada, pero todavía no hay un plan. Escribe al coordinador que siga.",
    how:"Escribe la respuesta en el chat general, sin @. Con # puedes señalar un archivo o una carpeta, y en Fuentes puedes agregar una carpeta.",
    off:"La planificación está apagada. Usa las opciones de arriba o cancela la solicitud.",
    details:"Por qué lo pregunta",reason:"Motivo",needed:"Qué falta",request:"Tu petición",
    reply:"Responder",cancel:"Cancelar la solicitud",confirm:"¿Cancelar esta solicitud? No se ejecutará ningún agente. Podrás pedirla de nuevo.",confirmYes:"Sí, cancelar",keep:"Conservar",
    more:(n:number)=>`Mostrar ${n} más`,less:"Mostrar menos",
    choose:"¿Para qué es tu mensaje?",chooseHow:"La planificación está apagada. Escribe tu mensaje abajo, sin @, y elige.",
    answer:"Encender la planificación y responder",separate:"Empezar solicitud independiente",separateHow:"Los agentes empiezan de inmediato, sin plan. Las solicitudes en espera no cambian.",noCoordinator:"Para responder, agrega un coordinador en la escena.",
  },
  en:{
    title:(name:string)=>`${name} needs your answer`,waiting:"This request will not start until you answer. Other work can go on.",reading:"The coordinator is working. This request is still waiting.",answered:"Your answer is recorded, but there is no plan yet. Write to the coordinator to go on.",
    how:"Write the answer in the general chat, without @. With # you can point to a file or a folder, and in Sources you can add a folder.",
    off:"Planning is off. Use the options above or cancel the request.",
    details:"Why it asks",reason:"Reason",needed:"What is missing",request:"Your request",
    reply:"Answer",cancel:"Cancel the request",confirm:"Cancel this request? No agent will run. You can ask for it again.",confirmYes:"Yes, cancel",keep:"Keep it",
    more:(n:number)=>`Show ${n} more`,less:"Show less",
    choose:"What is your message for?",chooseHow:"Planning is off. Write your message below, without @, and choose.",
    answer:"Turn planning on and answer",separate:"Start a separate request",separateHow:"The agents start right away, without a plan. The waiting requests do not change.",noCoordinator:"To answer, add a coordinator in the scene.",
  },
};

/** Questions shown at first; the rest are one click away. All of them stay pending in the engine. */
const SHOWN=3;

/** The questions the coordinator waits for, one per request. The engine owns them (blocker_store.rs) and holds each request while its question is
 * pending: this only shows them, takes the user to the message box and cancels one. The answer is an ordinary message that the coordinator reads in its next turn. */
export function BlockerDock({state,language,onReply,direct}:{state:FlowState;language:Language;
  /** With planning off nobody reads what a message means, so the user says what it is for. `ready`: there is a message to send. */
  direct:{ready:boolean;onAnswer:()=>void;onSeparate:(seen:string[])=>void};
  /** Puts the cursor in the message box of the general chat. */
  onReply:(blocker:PlanBlocker)=>void}){
  const blockers=state.coordinator?.blockers??[];
  const c=copy[language];
  const id=useId();
  const [all,setAll]=useState(false);
  const extra=blockers.length-SHOWN;
  return blockers.length?<div className={styles.list}>{messageRoute(state.coordinator)==="flow"&&<section className={styles.dock} aria-labelledby={`${id}-choose`}>
    <p className={styles.head} id={`${id}-choose`}><strong>{c.choose}</strong></p>
    <p className={styles.note} id={`${id}-how`}>{c.chooseHow} {c.separateHow}{state.coordinator?.agentId?"":` ${c.noCoordinator}`}</p>
    <div className={styles.actions}>
      <button type="button" className="compact" disabled={!direct.ready||state.busy||!state.coordinator?.agentId} aria-describedby={`${id}-how`} onClick={direct.onAnswer}>{c.answer}</button>
      <button type="button" className="alt compact" disabled={!direct.ready||state.busy||state.unfinished} aria-describedby={`${id}-how`} onClick={()=>direct.onSeparate(blockers.map(b=>b.id))}>{c.separate}</button>
    </div>
  </section>}{(all?blockers:blockers.slice(0,SHOWN)).map(blocker=><Question key={`${blocker.id}:${blocker.revision}`} blocker={blocker} state={state} language={language} onReply={onReply}/>)}{extra>0&&<button type="button" className="alt compact" aria-expanded={all} onClick={()=>setAll(!all)}>{all?c.less:c.more(extra)}</button>}</div>:null;
}

function Question({blocker,state,language,onReply}:{blocker:PlanBlocker;state:FlowState;language:Language;onReply:(blocker:PlanBlocker)=>void}){
  const c=copy[language];
  const id=useId();
  const [asking,setAsking]=useState(false);
  const cancel=useRef<HTMLButtonElement>(null);
  const keep=useRef<HTMLButtonElement>(null);
  const opened=useRef(false);
  // The safe choice takes the focus when the confirmation opens; the button that opened it takes it back.
  useEffect(()=>{if(asking){opened.current=true;keep.current?.focus()}else if(opened.current)cancel.current?.focus()},[asking]);
  const enabled=!!state.coordinator?.enabled;
  async function drop(){if(!await state.cancelBlocker(blocker.id))setAsking(false)}
  return <section className={styles.dock} data-coordinator-question="" aria-labelledby={`${id}-title`}>
    <p className={styles.head} id={`${id}-title`}><span className={styles.mark} aria-hidden="true">?</span><strong>{c.title(blocker.agentName)}</strong></p>
    <p className={styles.question}>{blocker.question}</p>
    <p className={styles.note} role="status">{state.coordinator?.busy?c.reading:blocker.answered?c.answered:c.waiting}</p>
    <p className={styles.note} id={`${id}-how`}>{enabled?c.how:c.off}</p>
    {asking
      ?<div className={styles.actions} role="alertdialog" aria-labelledby={`${id}-confirm`} onKeyDown={e=>{if(e.key==="Escape"){e.preventDefault();e.stopPropagation();setAsking(false)}}}>
        <p id={`${id}-confirm`}>{c.confirm}</p>
        <button type="button" className="compact danger" disabled={state.busy} onClick={()=>void drop()}>{c.confirmYes}</button>
        <button ref={keep} type="button" className="alt compact" onClick={()=>setAsking(false)}>{c.keep}</button>
      </div>
      :<div className={styles.actions}>
        <button type="button" className="compact" disabled={!enabled} aria-describedby={`${id}-how`} onClick={()=>onReply(blocker)}>{c.reply}</button>
        <button ref={cancel} type="button" className="alt compact" disabled={state.busy} onClick={()=>setAsking(true)}>{c.cancel}</button>
      </div>}
    <details className={styles.details}>
      <summary>{c.details}</summary>
      <dl>
        <dt>{c.reason}</dt><dd>{blocker.reason}</dd>
        <dt>{c.needed}</dt><dd>{blocker.needed}</dd>
        <dt>{c.request}</dt><dd>{blocker.request}</dd>
      </dl>
    </details>
  </section>;
}
