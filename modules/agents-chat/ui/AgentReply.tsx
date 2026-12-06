import type {Language} from "../../../web/types";
import {ChatMarkdown} from "./ChatMarkdown";
import {splitHandoff} from "./handoff";

/** An agent's reply; a final "HANDOFF:" section (instructions for the next agents of a flow) is folded below it. */
export function AgentReply({text,language}:{text:string;language:Language}){
  const {body,handoff}=splitHandoff(text);
  return <>
    <ChatMarkdown text={body} language={language}/>
    {handoff&&<details className="handoff-toggle">
      <summary>{language==="es"?"Instrucciones para el siguiente agente":"Instructions for the next agent"}</summary>
      <div className="handoff-body"><ChatMarkdown text={handoff} language={language}/></div>
    </details>}
  </>;
}
