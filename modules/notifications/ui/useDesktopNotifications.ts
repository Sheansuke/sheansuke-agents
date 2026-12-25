import {useEffect,useRef} from "react";
import type {Language} from "../../../web/types";
import {notificationPrefs,notify,plainExcerpt,primeDesktopPermission} from "./notify";

/** Shapes read from the department status and chat hooks (structural, so this module imports none of them). */
type FlowBriefLike={id:string;status:string;updatedAt?:string;failed:{position:number;agentName:string}|null;current:{position:number;agentName:string}|null;delivery:{agentName:string;excerpt:string}|null};
type ApprovalLike={id:string;agentName:string;op:string;path:string};
type SummaryLike={departmentId:string;flow:FlowBriefLike|null;approvals:ApprovalLike[];planDraft?:boolean;blockers?:{id:string;revision:number;question:string}[];planning?:{agentName:string|null;turns:number;error:string|null}|null};
type DirectLike={seq:number;departmentId:string;agentName:string;ok:boolean;text:string};

const copy={
  es:{
    reply:(agent:string)=>`${agent} respondió`,replyFailed:(agent:string)=>`${agent} no pudo responder`,replyBody:"Su respuesta está en el chat.",coordinator:"El coordinador",
    flowDone:(dept:string)=>dept?`Flujo terminado · ${dept}`:"Flujo terminado",flowDelivered:(agent:string)=>`${agent} entregó el resultado.`,
    flowFailed:(dept:string)=>dept?`El flujo se detuvo · ${dept}`:"El flujo se detuvo",failedStep:(n:number,agent:string)=>`Falló el paso ${n} (${agent}).`,interruptedStep:(n:number,agent:string)=>`El motor se cerró durante el paso ${n} (${agent}).`,
    flowFailedHint:"Reintenta, pasa al siguiente o detenlo.",
    planReady:(dept:string)=>dept?`Plan listo para revisar · ${dept}`:"Plan listo para revisar",planBody:"El coordinador dejó un plan: apruébalo, edítalo o pide cambios en la app.",
    question:(dept:string)=>dept?`El coordinador necesita una respuesta · ${dept}`:"El coordinador necesita una respuesta",questionBody:"Falta información indispensable. Esa solicitud no empezará hasta que respondas en el chat.",
    approval:(agent:string)=>`${agent} espera tu aprobación`,approvals:(n:number)=>`${n} operaciones esperan tu aprobación`,approvalBody:"Acéptala o recházala en la app.",
    ops:{list:"Ver el contenido de",read:"Leer",find:"Buscar en",write:"Escribir",edit:"Editar",createFolder:"Crear la carpeta",move:"Mover",delete:"Borrar (a la papelera)",restore:"Restaurar",mcp:"Usar la herramienta MCP",ask:"Pide permiso para",agentDelete:"Eliminar el agente",agentRestore:"Restaurar el agente",chatDelete:"Eliminar el chat",chatRestore:"Restaurar el chat"} as Record<string,string>,
  },
  en:{
    reply:(agent:string)=>`${agent} replied`,replyFailed:(agent:string)=>`${agent} could not reply`,replyBody:"The reply is in the chat.",coordinator:"The coordinator",
    flowDone:(dept:string)=>dept?`Flow finished · ${dept}`:"Flow finished",flowDelivered:(agent:string)=>`${agent} delivered the result.`,
    flowFailed:(dept:string)=>dept?`The flow stopped · ${dept}`:"The flow stopped",failedStep:(n:number,agent:string)=>`Step ${n} (${agent}) failed.`,interruptedStep:(n:number,agent:string)=>`The engine closed during step ${n} (${agent}).`,
    flowFailedHint:"Retry, pass to the next or stop it.",
    planReady:(dept:string)=>dept?`Plan ready to review · ${dept}`:"Plan ready to review",planBody:"The coordinator left a plan: approve it, edit it or ask for changes in the app.",
    question:(dept:string)=>dept?`The coordinator needs an answer · ${dept}`:"The coordinator needs an answer",questionBody:"Indispensable information is missing. That request will not start until you answer in the chat.",
    approval:(agent:string)=>`${agent} is waiting for your approval`,approvals:(n:number)=>`${n} operations are waiting for your approval`,approvalBody:"Accept or reject it in the app.",
    ops:{list:"See the content of",read:"Read",find:"Search in",write:"Write",edit:"Edit",createFolder:"Create the folder",move:"Move",delete:"Delete (to the trash)",restore:"Restore",mcp:"Use the MCP tool",ask:"Asks to",agentDelete:"Delete the agent",agentRestore:"Restore the agent",chatDelete:"Delete the chat",chatRestore:"Restore the chat"} as Record<string,string>,
  },
};

/** Watches every department (latest flow and approvals, from the status polled for the switcher) and the direct
 * chat, and notifies the changes that need the user while the app is not in focus: a direct reply (or its failure), a
 * flow that finished or stopped on a failure, and new approvals. Each notification names its department. Events of
 * a department other than the one on screen are notified even while the app is in focus. Intermediate
 * flow steps are not notified (only the delivery). */
export function useDesktopNotifications({language,departmentName,activeDepartment,summaries,direct}:{language:Language;
  /** Display name of a department by id. */
  departmentName:(id:string)=>string;
  /** Department on screen: its events are only notified while the app is not in focus; the others' always are. */
  activeDepartment:string;summaries:SummaryLike[]|null;direct:DirectLike|null}){
  const c=copy[language];
  const active=useRef(activeDepartment);active.current=activeDepartment;
  const other=(id:string)=>id!==active.current;
  useEffect(()=>{primeDesktopPermission()},[]);

  // Direct chat: a reply arrived (or failed), in whichever department it was asked.
  const lastDirect=useRef(0);
  useEffect(()=>{
    if(!direct||direct.seq===lastDirect.current)return;
    lastDirect.current=direct.seq;
    const where=departmentName(direct.departmentId);
    const excerpt=notificationPrefs().excerpt;
    if(direct.ok)notify("reply",withDepartment(c.reply(direct.agentName),where),excerpt?plainExcerpt(direct.text,language)||c.replyBody:c.replyBody,{tag:"reply-"+direct.departmentId,otherDepartment:other(direct.departmentId)});
    else notify("flowFailed",withDepartment(c.replyFailed(direct.agentName),where),excerpt?plainExcerpt(direct.text,language):"",{tag:"reply-"+direct.departmentId,otherDepartment:other(direct.departmentId)});
  },[direct?.seq]);

  // Flows and approvals of every department: only changes between two polls (nothing found finished on load).
  const before=useRef<SummaryLike[]|null>(null);
  const started=useRef(Date.now());
  const notifiedFlows=useRef(new Set<string>());
  /** Departments with a question already notified whose turn has not ended yet: the reply that carries the question is not notified again. */
  const announced=useRef(new Set<string>());
  useEffect(()=>{
    if(!summaries)return;
    const old=before.current;before.current=summaries;
    if(!old)return;
    const excerpt=notificationPrefs().excerpt;
    const fresh:{department:string;other:boolean;items:ApprovalLike[]}[]=[];
    for(const now of summaries){
      const was=old.find(s=>s.departmentId===now.departmentId);
      if(!was)continue;
      const where=departmentName(now.departmentId);
      const flow=now.flow;
      // The flow was seen running, or it started and ended between two polls (a fast or simulated one, or a throttled
      // hidden tab): then it is new since this page opened and still counts.
      const sawRunning=was.flow?.id===flow?.id&&was.flow?.status==="running";
      const missed=!!flow&&was.flow?.id!==flow.id&&!!flow.updatedAt&&Date.parse(flow.updatedAt)>started.current;
      if(flow&&(sawRunning||missed)&&flow.status!=="running"&&!notifiedFlows.current.has(flow.id)){
        notifiedFlows.current.add(flow.id);
        if(flow.status==="done"){
          const last=flow.delivery;
          const body=last?(excerpt&&last.excerpt?`${last.agentName}: ${plainExcerpt(last.excerpt,language)}`:c.flowDelivered(last.agentName)):"";
          notify("flowDone",c.flowDone(where),body,{tag:"flow-"+flow.id,otherDepartment:other(now.departmentId)});
        }else if(flow.status==="failed"||flow.status==="interrupted"){
          const step=flow.failed??flow.current;
          const what=step?(flow.status==="interrupted"?c.interruptedStep(step.position,step.agentName):c.failedStep(step.position,step.agentName)):"";
          notify("flowFailed",c.flowFailed(where),[what,c.flowFailedHint].filter(Boolean).join(" "),{tag:"flow-"+flow.id,otherDepartment:other(now.departmentId)});
        }
      }
      // The coordinator left a plan for the user (same priority as an approval).
      if(now.planDraft&&!was.planDraft)notify("approval",c.planReady(where),c.planBody,{tag:"plan-"+now.departmentId,otherDepartment:other(now.departmentId)});
      // The coordinator asked something indispensable: once per question (the same one is not announced again when the window comes back).
      const asked=new Set((was.blockers??[]).map(b=>`${b.id}:${b.revision}`));
      for(const question of now.blockers??[]){
        if(asked.has(`${question.id}:${question.revision}`))continue;
        announced.current.add(now.departmentId);
        notify("approval",c.question(where),excerpt?plainExcerpt(question.question,language)||c.questionBody:c.questionBody,{tag:"question-"+question.id,otherDepartment:other(now.departmentId)});
      }
      // A planning turn of the coordinator ended (counted by the engine, so a fast turn between two polls is not lost). A turn
      // that left a plan or an indispensable question is already notified above; a plain answer or a failure is notified here.
      const turned=(now.planning?.turns??0)>(was.planning?.turns??0);
      if(turned&&!announced.current.delete(now.departmentId)&&!(now.planDraft&&!was.planDraft)){
        const who=now.planning?.agentName||c.coordinator;
        if(now.planning?.error)notify("flowFailed",withDepartment(c.replyFailed(who),where),"",{tag:"reply-"+now.departmentId,otherDepartment:other(now.departmentId)});
        else notify("reply",withDepartment(c.reply(who),where),c.replyBody,{tag:"reply-"+now.departmentId,otherDepartment:other(now.departmentId)});
      }
      const known=new Set(was.approvals.map(a=>a.id));
      const items=now.approvals.filter(a=>!known.has(a.id));
      if(items.length)fresh.push({department:where,other:other(now.departmentId),items});
    }
    if(!fresh.length)return;
    const all=fresh.flatMap(f=>f.items);
    const elsewhere=fresh.some(f=>f.other);
    if(all.length===1){const a=all[0];notify("approval",withDepartment(c.approval(a.agentName),fresh[0].department),excerpt?`${c.ops[a.op]??a.op}: ${a.path}`:c.approvalBody,{tag:"approval",otherDepartment:elsewhere})}
    else notify("approval",withDepartment(c.approvals(all.length),fresh.map(f=>f.department).join(", ")),excerpt?Array.from(new Set(all.map(a=>a.agentName))).join(", "):c.approvalBody,{tag:"approval",otherDepartment:elsewhere});
  },[summaries]);
}
const withDepartment=(title:string,department:string)=>department?`${title} · ${department}`:title;
