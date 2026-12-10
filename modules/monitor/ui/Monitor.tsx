import React from "react";
import type {Run,AgentId,Language,ChatMode} from "../../../web/types";
import type {UIStrings} from "../../../web/i18n";
import {localizeMessage} from "../../../web/i18n";
import {simulationAvailable} from "../../../web/simulation";
export function MonitorRuns({t,runs,id,pending,active,chatPending,agents,onChoose,onStart}:{t:UIStrings;runs:Run[];id:string|null;pending:boolean;active:boolean;chatPending:boolean;agents:AgentId[];onChoose:(id:string)=>void;onStart:(mode:ChatMode)=>void}){
  const choose=onChoose;
  return <aside className="runs-panel"><h2>{t.runs}</h2>
        <div className="run-actions">{simulationAvailable&&<button disabled={pending||active||chatPending||!agents.length} onClick={()=>onStart("simulated")}>{t.newSimulation}</button>}<button className="alt" disabled={pending||active||chatPending||!agents.length} onClick={()=>onStart("live")}>{t.liveRun}</button></div>
        <small>{t.liveUsage}</small>{!agents.length&&<p>{t.addAgentFirst}</p>}
        <div className="runs-list">{runs.length===0&&<p>{t.noRuns}</p>}{runs.map(r=><button key={r.id} className="run" aria-pressed={r.id===id} onClick={()=>choose(r.id)}><strong>{r.mode==="live"?t.live:t.simulated} · {t.phases[r.phase]}</strong><small>{r.id.slice(0,8)}</small></button>)}</div>
      </aside>;
}
export function MonitorDetails({t,language,selected,pending,onApprove}:{t:UIStrings;language:Language;selected:Run;pending:boolean;onApprove:()=>void}){
  return <details className="run-details"><summary>{t.detail}: {t.phases[selected.phase]} · {selected.id.slice(0,8)}</summary><p>{localizeMessage(selected.detail,language)}</p>{selected.analysis&&<details><summary>{t.analysis}</summary><pre>{selected.analysis}</pre></details>}{selected.proposal&&<><h3>{t.proposal}</h3><pre>{selected.proposal}</pre></>}{selected.phase==="approval"&&<button disabled={pending} onClick={onApprove}>{t.approve}</button>}</details>;
}
