import type {CommandRun} from "../../agent-commands";
import type {ContractFinding} from "./contractDiff.ts";
import type {ContractAnalysis,FileContracts,NoBase} from "./contractEvidence.ts";
import {reviewPath} from "./reviewEvidence.ts";
import type {AcceptanceStatus,EvidenceStaleReason,FileChange,ImpactChange,ImpactDependency,ImpactDependent,ImpactFile,ImpactFreshness,ReviewStaleReason,TaskAcceptance,TaskImpact} from "./types";

/** How sure the screen is of what it shows:
 *  observed: written in a file, a diff, a log or a record the engine kept (it can be opened);
 *  possible: a consequence that follows from an observed fact but was not checked (a file imports a changed file);
 *  unknown: something the analysis could not determine, or evidence that is missing or no longer current. */
export type Certainty="observed"|"possible"|"unknown";

export type LinkedCommand={
  /** The command text as the task recorded it. */
  subject:string;
  /** How it ended, from the record of the run when it is still there, else from what was recorded when the agent named it. */
  outcome:"passed"|"failed"|"other";
  status:string|null;exitCode:number|null;
  stale:boolean;staleReason:EvidenceStaleReason|null;
};
/** A criterion that an agent's claim tied to a changed file BY NAME (a fact the engine checked when it was reported). Nothing here is matched by words. */
export type LinkedCriterion={
  criterionId:string;number:number;text:string;
  /** The user's own review: the only thing that makes a criterion met or not met. */
  status:AcceptanceStatus;reviewStale:ReviewStaleReason|null;
  claim:"met"|"notMet";claimAgent:string|null;claimNote:string|null;
  /** The link no longer counts: the claim or the file record is stale, or the file changed after the task's last write. */
  outdated:boolean;staleReason:EvidenceStaleReason|null;
  commands:LinkedCommand[];
};

export type FileView={
  path:string;key:string;
  change:ImpactChange|null;freshness:ImpactFreshness;
  /** The engine's reading of the file (imports). Null when the engine did not list it. */
  analysis:ImpactFile|null;
  contracts:FileContracts|undefined;
  /** Files that import it and that the task did not change (a possible impact, never a proven one). */
  consumers:ImpactDependent[];
  imports:ImpactDependency[];
  links:LinkedCriterion[];
};

export type GapCode="noBase"|"partialDiff"|"scanIncomplete"|"omittedFiles"|"fileUnreadable"|"unsupportedFiles"|"noEvidence"|"outdated"|"criterionWithoutFile"|"acceptanceUnavailable"|"noCriteria"|"commandsUnavailable"|"contractsUnavailable";
export type Card=
  |{id:string;kind:"contract";certainty:"observed";file:string;finding:ContractFinding}
  |{id:string;kind:"consumers";certainty:"possible";file:string}
  |{id:string;kind:"evidence";certainty:"observed"|"unknown";criterionId:string}
  |{id:string;kind:"gap";certainty:"unknown";gap:GapCode;file?:string;detail?:string};
export type CardKind=Card["kind"];

export type AcceptanceInput={state:"ok";data:TaskAcceptance}|{state:"none"}|{state:"error"};
export type Inputs={
  files:readonly FileChange[];
  impact:TaskImpact|null;
  contracts:ContractAnalysis|null;
  acceptance:AcceptanceInput;
  /** Command runs of the department; null when they could not be read. */
  runs:readonly CommandRun[]|null;
  flowId:string|null;
};
export type Insight={
  files:FileView[];cards:Card[];
  criteria:{id:string;number:number;text:string;status:AcceptanceStatus;linkedFiles:string[]}[];
  counts:{contracts:number;consumerFiles:number;consumers:number;criteriaLinked:number;criteriaTotal:number;gaps:number;files:number;undetermined:number};
};

const key=(path:string)=>reviewPath(path);

function outcome(status:string|null,exitCode:number|null):LinkedCommand["outcome"]{
  if(status==="done")return exitCode===0?"passed":exitCode===null?"other":"failed";
  if(status==="failed"||status==="timedOut")return "failed";
  return "other";
}

/** Criteria tied by an agent's claim to this file, with the commands named in the same claim. */
export function linksFor(path:string,freshness:ImpactFreshness,acceptance:AcceptanceInput,runs:readonly CommandRun[]|null,flowId:string|null):LinkedCriterion[]{
  if(acceptance.state!=="ok")return [];
  const wanted=key(path),out:LinkedCriterion[]=[];
  const mine=runs&&flowId?runs.filter(r=>r.flowId===flowId):null;
  for(const criterion of acceptance.data.criteria)for(const claim of criterion.claims){
    const fact=claim.evidence.find(e=>e.type==="file"&&e.subject&&key(e.subject)===wanted);
    if(!fact)continue;
    const commands:LinkedCommand[]=claim.evidence.filter(e=>e.type==="command"&&e.subject).map(e=>{
      const subject=e.subject??"";
      const run=mine?.find(r=>r.command.trim()===subject.trim());
      const status=run?.status??e.facts?.status??null;
      const exitCode=run?(run.result?.exitCode??null):(e.facts?.exitCode??null);
      return {subject,status,exitCode,outcome:outcome(status,exitCode),stale:e.stale,staleReason:e.staleReason};
    });
    const reason=claim.staleReason??fact.staleReason;
    const outdated=claim.stale||fact.stale||freshness==="changedAfter";
    out.push({criterionId:criterion.id,number:criterion.number,text:criterion.text,status:criterion.status,reviewStale:criterion.review?.stale?criterion.review.staleReason:null,
      claim:claim.claim,claimAgent:claim.agent,claimNote:claim.note,outdated,staleReason:reason,commands});
  }
  return out;
}

export function buildInsight(input:Inputs):Insight{
  const {impact,contracts,acceptance,runs,flowId}=input;
  const current=input.files.filter(f=>!f.undone&&f.kind!=="folder");
  const known=new Map<string,string>();
  for(const f of current){const p=f.to??f.path;if(!known.has(key(p)))known.set(key(p),p)}
  const analysis=new Map((impact?.files??[]).map(f=>[key(f.path),f]));
  // A path the engine resolved can differ from the log's text only by form: the engine's own is what the screen opens.
  const order=[...new Set([...(impact?.files??[]).map(f=>key(f.path)),...known.keys()])];
  const contractsByFile=new Map((contracts?.files??[]).map(f=>[key(f.path),f]));
  const files:FileView[]=order.map(k=>{
    const a=analysis.get(k)??null;
    const path=a?.path??known.get(k)??k;
    const freshness=a?.freshness??"unknown";
    return {path,key:k,change:a?.change??null,freshness,analysis:a,contracts:contractsByFile.get(k),
      consumers:(impact?.dependents??[]).filter(d=>key(d.imports)===k),imports:a?.dependencies??[],
      links:linksFor(path,freshness,acceptance,runs,flowId)};
  });

  const cards:Card[]=[],gaps:Card[]=[];
  let contractCount=0;
  for(const f of files)for(const finding of f.contracts?.findings??[]){contractCount+=1;cards.push({id:"contract:"+finding.id,kind:"contract",certainty:"observed",file:f.path,finding})}
  const withConsumers=files.filter(f=>f.consumers.length).sort((a,b)=>b.consumers.length-a.consumers.length);
  for(const f of withConsumers)cards.push({id:"consumers:"+f.key,kind:"consumers",certainty:"possible",file:f.path});

  // Evidence cards: one per criterion that an explicit claim tied to a changed file.
  const criteria=acceptance.state==="ok"?acceptance.data.criteria.map(c=>({id:c.id,number:c.number,text:c.text,status:c.status,
    linkedFiles:files.filter(f=>f.links.some(l=>l.criterionId===c.id)).map(f=>f.path)})):[];
  for(const c of criteria)if(c.linkedFiles.length){
    const allOutdated=!files.some(f=>f.links.some(l=>l.criterionId===c.id&&!l.outdated));
    cards.push({id:"evidence:"+c.id,kind:"evidence",certainty:allOutdated?"unknown":"observed",criterionId:c.id});
  }

  // What is missing, kept apart from what is known.
  if(contracts&&!contracts.gitAvailable)gaps.push({id:"gap:contractsUnavailable",kind:"gap",certainty:"unknown",gap:"contractsUnavailable"});
  if(!contracts&&files.length)gaps.push({id:"gap:contractsUnavailable",kind:"gap",certainty:"unknown",gap:"contractsUnavailable"});
  let undetermined=0,unsupported=0;
  for(const f of files){
    const c=f.contracts;
    if(c?.state==="undetermined"){undetermined+=1;gaps.push({id:"gap:noBase:"+f.key,kind:"gap",certainty:"unknown",gap:"noBase",file:f.path,detail:c.reason})}
    if(c?.state==="compared"&&c.partial)gaps.push({id:"gap:partial:"+f.key,kind:"gap",certainty:"unknown",gap:"partialDiff",file:f.path});
    const state=f.analysis?.state;
    if(state&&state!=="analyzed"&&state!=="unsupported")gaps.push({id:"gap:unreadable:"+f.key,kind:"gap",certainty:"unknown",gap:"fileUnreadable",file:f.path,detail:state});
    if((state==="unsupported")&&(!c||c.state==="unsupported"))unsupported+=1;
    if(f.freshness==="changedAfter")gaps.push({id:"gap:outdated:"+f.key,kind:"gap",certainty:"unknown",gap:"outdated",file:f.path,detail:"file"});
    else if(f.links.length&&f.links.every(l=>l.outdated))gaps.push({id:"gap:outdated:"+f.key,kind:"gap",certainty:"unknown",gap:"outdated",file:f.path,detail:"evidence"});
  }
  if(unsupported)gaps.push({id:"gap:unsupported",kind:"gap",certainty:"unknown",gap:"unsupportedFiles",detail:String(unsupported)});
  if(impact&&!impact.scan.complete)gaps.push({id:"gap:scan",kind:"gap",certainty:"unknown",gap:"scanIncomplete",detail:impact.scan.reason??undefined});
  if(impact&&impact.omittedFiles>0)gaps.push({id:"gap:omitted",kind:"gap",certainty:"unknown",gap:"omittedFiles",detail:String(impact.omittedFiles)});
  if(acceptance.state==="error")gaps.push({id:"gap:acceptance",kind:"gap",certainty:"unknown",gap:"acceptanceUnavailable"});
  else if(acceptance.state==="none"||(acceptance.state==="ok"&&acceptance.data.criteria.length===0))gaps.push({id:"gap:noCriteria",kind:"gap",certainty:"unknown",gap:"noCriteria"});
  else{
    for(const f of files)if(!f.links.length&&f.change!=="deleted")gaps.push({id:"gap:noEvidence:"+f.key,kind:"gap",certainty:"unknown",gap:"noEvidence",file:f.path});
    for(const c of criteria)if(!c.linkedFiles.length)gaps.push({id:"gap:criterion:"+c.id,kind:"gap",certainty:"unknown",gap:"criterionWithoutFile",detail:c.id});
  }
  if(runs===null&&acceptance.state==="ok")gaps.push({id:"gap:commands",kind:"gap",certainty:"unknown",gap:"commandsUnavailable"});

  const consumerFiles=files.filter(f=>f.consumers.length).length;
  return {files,cards:[...cards,...gaps],criteria,counts:{contracts:contractCount,consumerFiles,consumers:files.reduce((n,f)=>n+f.consumers.length,0),
    criteriaLinked:criteria.filter(c=>c.linkedFiles.length).length,criteriaTotal:criteria.length,gaps:gaps.length,files:files.length,undetermined}};
}

export const noBaseReasons:NoBase[]=["gitUnavailable","notInRepo","notListed","sensitive","binary","tooBig","unreadable","limit","error"];
