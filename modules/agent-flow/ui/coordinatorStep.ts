import type {Language} from "../../../web/types";
import type {CoordinatorStep} from "./types";

/** What the coordinator is doing in its running turn, in words (the dock line and the chat bubble). The engine reports the
 * step from the last tool the coordinator called (coordinator.rs `step_of`); before the first call it is "thinking".
 * Pure so it is testable; it changes nothing the coordinator does. */
const copy={
  es:{
    thinking:"pensando…",team:"revisando el equipo…",files:"revisando archivos…",plan:"redactando el plan…",question:"revisando qué información falta…",config:"preparando la propuesta de configuración…",
    agent:(name:string|null)=>name?`revisando a ${name}…`:"revisando un agente…",
    skill:(name:string|null)=>name?`leyendo la Skill «${name}»…`:"leyendo una Skill…",
    instructions:(name:string|null)=>name?`leyendo las instrucciones de ${name}…`:"leyendo instrucciones…",
    working:(name:string)=>`${name} está trabajando`,
  },
  en:{
    thinking:"thinking…",team:"looking at the team…",files:"looking at files…",plan:"drafting the plan…",question:"checking what information is missing…",config:"preparing the configuration proposal…",
    agent:(name:string|null)=>name?`looking at ${name}…`:"looking at an agent…",
    skill:(name:string|null)=>name?`reading the Skill “${name}”…`:"reading a Skill…",
    instructions:(name:string|null)=>name?`reading ${name}'s instructions…`:"reading instructions…",
    working:(name:string)=>`${name} is working`,
  },
};

export function coordinatorStepText(step:CoordinatorStep|null|undefined,language:Language):string{
  const c=copy[language];
  const detail=step?.detail?.trim()||null;
  switch(step?.kind){
    case "team":return c.team;
    case "files":return c.files;
    case "plan":return c.plan;
    case "question":return c.question;
    case "config":return c.config;
    case "agent":return c.agent(detail);
    case "skill":return c.skill(detail);
    case "instructions":return c.instructions(detail);
    default:return c.thinking;
  }
}

/** "Ana is working" for the chat bubble's heading. */
export const coordinatorWorkingText=(name:string,language:Language)=>copy[language].working(name);

/** How long the turn has been running: "0:42", "12:05"; nothing for an unknown or negative time. */
export function elapsedText(seconds:number|null|undefined):string{
  if(seconds==null||!Number.isFinite(seconds)||seconds<0)return "";
  const s=Math.floor(seconds);
  return `${Math.floor(s/60)}:${String(s%60).padStart(2,"0")}`;
}
