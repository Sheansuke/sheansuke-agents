import React,{useEffect,useMemo,useRef,useState} from "react";
import {FileActions,type FileContext} from "./TaskFile";
import {hunkText} from "./contractDiff.ts";
import {diffOf} from "./contractEvidence.ts";
import type {Card,CardKind,Certainty,FileView,Insight,LinkedCriterion} from "./impactInsight.ts";
import {shortPath} from "./impactView";
import type {ImpactCopy} from "./impactCopy.ts";
import type {ImpactScanReason,TaskImpact} from "./types";
import styles from "./FunctionalImpact.module.css";

/** Container width (px) under which the inspector replaces the list. Keep in step with the @container rule in FunctionalImpact.module.css. */
const NARROW_PX=760;
const SHOWN=8;
const fileName=(path:string)=>path.split(/[\\/]/).pop()||path;
type Filter="all"|CardKind;
export type OpenTab="acceptance"|"execution"|"changes";

function Tag({certainty,c}:{certainty:Certainty;c:ImpactCopy}){
  return <span className={styles.tag} data-certainty={certainty} title={c.certaintyHelp[certainty]}><i aria-hidden="true"/>{c.certainty[certainty]}</span>;
}
function Source({children,c}:{children:React.ReactNode;c:ImpactCopy}){return <small className={styles.source}><b>{c.sec.source}:</b> {children}</small>}
function Path({path}:{path:string}){return <code className={styles.path} title={path}>{shortPath(path)}</code>}

type Shown={title:string;sub:string;certainty:Certainty;kind:CardKind;file?:string};
function contractLabel(f:Extract<Card,{kind:"contract"}>["finding"],c:ImpactCopy){
  return f.kind==="exports"&&(f.symbol.includes(".")||f.symbol.includes(" | "))?c.memberKind:c.kind[f.kind];
}
function describe(card:Card,insight:Insight,c:ImpactCopy):Shown{
  const file=(path:string)=>insight.files.find(f=>f.path===path);
  if(card.kind==="contract"){
    const f=card.finding;
    return {kind:"contract",certainty:card.certainty,title:c.contractTitle(contractLabel(f,c),c.change[f.change],f.symbol),sub:shortPath(card.file)+(f.line?` · L${f.line}`:""),file:card.file};
  }
  if(card.kind==="consumers"){const f=file(card.file);return {kind:"consumers",certainty:card.certainty,title:c.consumersTitle(f?.consumers.length??0),sub:c.consumersSub(fileName(card.file)),file:card.file}}
  if(card.kind==="evidence"){
    const crit=insight.criteria.find(x=>x.id===card.criterionId);
    return {kind:"evidence",certainty:card.certainty,title:c.evidenceTitle(crit?.number??0,crit?.text??""),sub:c.evidenceSub(crit?.linkedFiles.length??0)};
  }
  const title=c.gap[card.gap];
  const sub=card.file?fileName(card.file):card.gap==="criterionWithoutFile"?c.evidenceTitle(insight.criteria.find(x=>x.id===card.detail)?.number??0,insight.criteria.find(x=>x.id===card.detail)?.text??""):"";
  return {kind:"gap",certainty:"unknown",title,sub,file:card.file};
}

function Diff({text,index,c}:{text:string;index:number;c:ImpactCopy}){
  const hunk=hunkText(text,index);
  const [open,setOpen]=useState(false);
  if(hunk===null)return null;
  return <div className={styles.diff}>
    <button type="button" className="alt compact" aria-expanded={open} onClick={()=>setOpen(!open)}>{open?c.hideDiff:c.openDiff}</button>
    {open&&<pre tabIndex={0} aria-label={c.openDiff}>{hunk.split("\n").map((line,i)=><span key={i} data-line={line[0]==="+"?"add":line[0]==="-"?"del":line[0]==="@"?"head":"ctx"}>{line||" "}{"\n"}</span>)}</pre>}
  </div>;
}

function Links({links,c,onOpenTab}:{links:LinkedCriterion[];c:ImpactCopy;onOpenTab:(tab:OpenTab)=>void}){
  return <ul className={styles.links}>{links.map(link=><li key={link.criterionId} data-outdated={link.outdated||undefined}>
    <div className={styles.linkHead}>
      <strong>{c.evidenceTitle(link.number,link.text)}</strong>
      <span className={styles.chip} data-state={link.outdated?"outdated":"current"}>{link.outdated?c.outdatedLink:c.currentLink}</span>
    </div>
    <p>{c.claim[link.claim]}{link.claimNote?` · “${link.claimNote}”`:""}</p>
    <p>{c.review[link.status]}{link.reviewStale?" · "+c.reviewStale[link.reviewStale]:""}</p>
    {link.outdated&&link.staleReason&&<p>{c.stale[link.staleReason]}.</p>}
    {link.commands.length>0&&<ul className={styles.commands}>{link.commands.map(cmd=><li key={cmd.subject}>
      <code>{cmd.subject}</code> <span data-outcome={cmd.outcome}>{c.commandResult[cmd.outcome]}{c.commandExit(cmd.exitCode)}</span>{cmd.stale&&cmd.staleReason&&<> · {c.stale[cmd.staleReason]}</>}
    </li>)}</ul>}
    <Source c={c}>{c.src.claim(link.claimAgent)}{link.commands.length>0?" · "+c.src.run:""} · {c.src.review}</Source>
    <div className={styles.row}>
      <button type="button" className="alt compact" onClick={()=>onOpenTab("acceptance")}>{c.openAcceptance}</button>
      {link.commands.length>0&&<button type="button" className="alt compact" onClick={()=>onOpenTab("execution")}>{c.openExecution}</button>}
    </div>
  </li>)}</ul>;
}

function Chain({file,card,c}:{file:FileView;card:Card;c:ImpactCopy}){
  const steps:{label:string;value:string;certainty:Certainty}[]=[{label:c.chainFile,value:fileName(file.path),certainty:"observed"}];
  if(card.kind==="contract")steps.push({label:c.chainContract,value:card.finding.symbol,certainty:"observed"});
  if(file.consumers.length)steps.push({label:c.chainConsumer,value:file.consumers.length===1?fileName(file.consumers[0].path):c.consumersTitle(file.consumers.length),certainty:"possible"});
  if(file.links.length)steps.push({label:c.chainCriterion,value:file.links.map(l=>"#"+l.number).join(", "),certainty:file.links.every(l=>l.outdated)?"unknown":"observed"});
  const commands=file.links.flatMap(l=>l.commands);
  if(commands.length)steps.push({label:c.chainCommand,value:commands.length===1?commands[0].subject:String(commands.length),certainty:"observed"});
  if(steps.length<2)return null;
  return <section aria-label={c.chain}><ol className={styles.chain}>{steps.map((s,i)=><li key={i} data-certainty={s.certainty}><small>{s.label}</small><b title={s.value}>{s.value}</b></li>)}</ol></section>;
}

function FileDetail({card,file,insight,impact,analysisFile,c,context,onGraph,onOpenTab}:{
  card:Extract<Card,{kind:"contract"|"consumers"}>;file:FileView;insight:Insight;impact:TaskImpact;analysisFile:Insight["files"][number]["contracts"];c:ImpactCopy;context:FileContext;
  onGraph:(key:string)=>void;onOpenTab:(tab:OpenTab)=>void}){
  const [limit,setLimit]=useState(4);
  const gaps=insight.cards.filter((g):g is Extract<Card,{kind:"gap"}>=>g.kind==="gap"&&g.file===file.path);
  const finding=card.kind==="contract"?card.finding:null;
  const diff=finding?diffOf(analysisFile,finding):undefined;
  return <>
    <div className={styles.identity}><h5>{fileName(file.path)}</h5><Path path={file.path}/></div>
    <FileActions key={file.path} {...context} path={file.path}/>
    <Chain file={file} card={card} c={c}/>

    <section aria-labelledby="fi-observed"><h6 id="fi-observed"><Tag certainty="observed" c={c}/> {c.sec.observed}</h6>
      {finding?<>
        <p>{c.contractStatement(contractLabel(finding,c),c.change[finding.change],finding.symbol)}</p>
        {(finding.before||finding.after)&&<dl className={styles.beforeAfter}>
          {finding.before&&<div><dt>{c.before}</dt><dd><code>{finding.before}</code></dd></div>}
          {finding.after&&<div><dt>{c.after}</dt><dd><code>{finding.after}</code></dd></div>}
        </dl>}
        <p>{c.line(finding.line,finding.lineSide)}</p>
        <Source c={c}>{finding.basis==="newFile"?c.src.newFile:c.src.diff(c.side[diff?.side??"unstaged"]??"")}</Source>
        <p className={styles.caveat}>{finding.kind==="sql"?c.sqlCaveat:c.contractCaveat} {c.baseNote}</p>
        {diff&&<Diff text={diff.text} index={finding.hunk} c={c}/>}
      </>:<>
        <p>{file.change?c.changeKind[file.change]:c.fileMissingTitle}. {c.fresh[file.freshness]}</p>
        <p>{file.analysis?c.fileState[file.analysis.state]:""}{file.imports.length?` · ${c.imports}: ${file.imports.length}`:""}</p>
        <Source c={c}>{c.src.log}</Source>
      </>}
    </section>

    <section aria-labelledby="fi-possible"><h6 id="fi-possible"><Tag certainty="possible" c={c}/> {c.sec.possible}</h6>
      {file.consumers.length>0?<>
        <p>{c.consumersLead}</p>
        <ul className={styles.consumers}>{file.consumers.slice(0,limit).map(d=><li key={d.path+d.line}>
          <Path path={d.path}/><code className={styles.snippet}>{d.text}</code>
          <Source c={c}>{c.src.import(fileName(d.path),d.line)}</Source>
        </li>)}</ul>
        {file.consumers.length>limit&&<button type="button" className="alt compact" onClick={()=>setLimit(limit+4)}>{c.more(Math.min(4,file.consumers.length-limit))}</button>}
      </>:<p>{impact.scan.complete?c.noConsumers:c.noConsumersIncomplete}</p>}
      <div className={styles.row}><button type="button" className="alt compact" onClick={()=>onGraph(file.key)}>{c.openInGraph}</button></div>
    </section>

    <section aria-labelledby="fi-evidence"><h6 id="fi-evidence"><Tag certainty={file.links.length&&!file.links.every(l=>l.outdated)?"observed":"unknown"} c={c}/> {c.sec.evidence}</h6>
      {file.links.length>0?<><p>{c.linkedBy}</p><Links links={file.links} c={c} onOpenTab={onOpenTab}/><p className={styles.caveat}>{c.commandNote}</p></>
        :<p>{c.gapBody.noEvidence}</p>}
    </section>

    {(gaps.length>0)&&<section aria-labelledby="fi-missing"><h6 id="fi-missing"><Tag certainty="unknown" c={c}/> {c.sec.missing}</h6>
      <ul className={styles.gaps}>{gaps.map(g=><li key={g.id}><b>{c.gap[g.gap]}</b>{g.gap==="noBase"&&g.detail?<p>{c.noBaseReason[g.detail as keyof typeof c.noBaseReason]}</p>:<p>{typeof c.gapBody[g.gap]==="string"?c.gapBody[g.gap] as string:""}</p>}</li>)}</ul>
    </section>}
  </>;
}

function EvidenceDetail({criterionId,insight,c,onOpenTab,onSelectFile}:{criterionId:string;insight:Insight;c:ImpactCopy;onOpenTab:(tab:OpenTab)=>void;onSelectFile:(file:FileView)=>void}){
  const crit=insight.criteria.find(x=>x.id===criterionId);
  const files=insight.files.filter(f=>f.links.some(l=>l.criterionId===criterionId));
  if(!crit)return null;
  return <>
    <div className={styles.identity}><h5>{c.evidenceTitle(crit.number,crit.text)}</h5></div>
    <section aria-labelledby="fi-ev-files"><h6 id="fi-ev-files"><Tag certainty="observed" c={c}/> {c.criteriaSection}</h6>
      <ul className={styles.consumers}>{files.map(f=><li key={f.key}>
        <button type="button" className="alt compact" onClick={()=>onSelectFile(f)}>{fileName(f.path)}</button> <Path path={f.path}/>
        <Links links={f.links.filter(l=>l.criterionId===criterionId)} c={c} onOpenTab={onOpenTab}/>
      </li>)}</ul>
      <p className={styles.caveat}>{c.commandNote}</p>
    </section>
  </>;
}

function GapDetail({card,insight,impact,c}:{card:Extract<Card,{kind:"gap"}>;insight:Insight;impact:TaskImpact;c:ImpactCopy}){
  const body=c.gapBody[card.gap];
  const reason=card.gap==="noBase"&&card.detail?c.noBaseReason[card.detail as keyof typeof c.noBaseReason]:card.gap==="scanIncomplete"&&card.detail?c.scanReason[card.detail as ImpactScanReason]:card.gap==="fileUnreadable"&&card.detail?c.fileState[card.detail as keyof typeof c.fileState]:"";
  const crit=card.gap==="criterionWithoutFile"?insight.criteria.find(x=>x.id===card.detail):undefined;
  return <>
    <div className={styles.identity}><h5>{c.gap[card.gap]}</h5>{card.file&&<Path path={card.file}/>}</div>
    <section aria-labelledby="fi-gap"><h6 id="fi-gap"><Tag certainty="unknown" c={c}/> {c.sec.missing}</h6>
      <p>{typeof body==="function"?body(card.detail??""):body}</p>
      {reason&&<p>{reason}</p>}
      {crit&&<p><b>{c.evidenceTitle(crit.number,crit.text)}</b></p>}
      {card.gap==="scanIncomplete"&&<p>{impact.scan.scanned}</p>}
    </section>
  </>;
}

/** The decision view: scope and counts on top, findings as compact cards, and an inspector with where each claim comes from. */
export function FunctionalImpact({insight,impact,checkedAt,loading,c,context,language,onGraph,onOpenTab,onRefresh,stale,graphPreview,children}:{
  insight:Insight;impact:TaskImpact;checkedAt:number;loading:boolean;c:ImpactCopy;context:FileContext;language:"es"|"en";stale:boolean;
  onGraph:(key:string|null)=>void;onOpenTab:(tab:OpenTab)=>void;onRefresh:()=>void;graphPreview?:React.ReactNode;children?:React.ReactNode}){
  const [filter,setFilter]=useState<Filter>("all");
  const [picked,setPicked]=useState<string|null>(null);
  const [detail,setDetail]=useState(false);
  const [limit,setLimit]=useState(SHOWN);
  const root=useRef<HTMLDivElement>(null),heading=useRef<HTMLHeadingElement>(null),trigger=useRef<string|null>(null);
  const cards=useMemo(()=>insight.cards.filter(card=>filter==="all"||card.kind===filter),[insight,filter]);
  const selected=cards.find(card=>card.id===picked)??cards[0]??null;
  const narrow=()=>(root.current?.clientWidth??Infinity)<=NARROW_PX;
  useEffect(()=>{if(detail){heading.current?.focus();root.current?.scrollIntoView({block:"start"})}},[detail]);
  const choose=(id:string,open=true)=>{setPicked(id);trigger.current=id;setDetail(open&&narrow())};
  const back=()=>{
    setDetail(false);
    const from=trigger.current;
    window.requestAnimationFrame(()=>{if(from)root.current?.querySelector<HTMLElement>(`[data-card="${CSS.escape(from)}"]`)?.focus()});
  };
  const count=(kind:CardKind)=>insight.cards.filter(card=>card.kind===kind).length;
  const counts=insight.counts;
  const tiles:{id:CardKind;label:string;value:string;hint:string}[]=[
    {id:"contract",label:c.tiles.contracts,value:String(counts.contracts),hint:c.tileHint.contracts},
    {id:"consumers",label:c.tiles.consumers,value:String(counts.consumers),hint:c.tileHint.consumers(counts.consumerFiles)},
    {id:"evidence",label:c.tiles.evidence,value:`${counts.criteriaLinked}/${counts.criteriaTotal}`,hint:c.tileHint.evidence},
    {id:"gap",label:c.tiles.gaps,value:String(counts.gaps),hint:c.tileHint.gaps},
  ];
  const compared=insight.files.filter(f=>f.contracts?.state==="compared").length;
  const supportedTotal=insight.files.filter(f=>f.contracts&&f.contracts.state!=="unsupported").length;
  const time=new Date(checkedAt).toLocaleTimeString(language==="es"?"es":"en",{hour:"2-digit",minute:"2-digit"});
  const fileOf=(card:Card):FileView|undefined=>"file" in card&&card.file?insight.files.find(f=>f.path===card.file):undefined;
  const visible=cards.slice(0,limit);
  return <div ref={root} className={styles.host}>
    <header className={styles.head}>
      <div className={styles.titleRow}><h3>{c.title}</h3>
        <div className={styles.row}><button type="button" className="alt compact" onClick={()=>onGraph(null)}>{c.graph}</button>
          <button type="button" className="alt compact" disabled={loading} onClick={onRefresh}>{loading?c.refreshing:c.refresh}</button></div>
      </div>
      <p>{c.intro}</p>
      <ul className={styles.scope} aria-label={c.scope}>
        <li>{c.scopeFiles(counts.files)}</li>
        <li>{c.scopeCompared(compared,supportedTotal)}</li>
        <li data-warn={!impact.scan.complete||undefined}>{c.scopeScan(impact.scan.complete)}{!impact.scan.complete&&impact.scan.reason?` (${c.scanReason[impact.scan.reason]})`:""}</li>
        <li>{counts.criteriaTotal?c.scopeCriteria(counts.criteriaLinked,counts.criteriaTotal):c.scopeNoCriteria}</li>
        <li>{c.checkedAt} {time}</li>
      </ul>
      <p className={styles.noTokens}>{c.noTokens}</p>
      {stale&&<p role="status" className={styles.warning}>{c.outdated}</p>}
    </header>

    <ul className={styles.tiles} aria-label={c.summaryLabel}>{tiles.map(tile=><li key={tile.id}><button type="button" aria-pressed={filter===tile.id} onClick={()=>{setFilter(filter===tile.id?"all":tile.id);setLimit(SHOWN)}}>
      <small>{tile.label}</small><strong>{tile.value}</strong><span>{tile.hint}</span></button></li>)}</ul>

    {graphPreview}

    <div role="group" aria-label={c.filterLabel} className={styles.filters}>{(["all","contract","consumers","evidence","gap"] as Filter[]).map(f=>
      <button key={f} type="button" aria-pressed={filter===f} onClick={()=>{setFilter(f);setLimit(SHOWN)}}>{c.filters[f]}{f!=="all"?` ${count(f)}`:` ${insight.cards.length}`}</button>)}</div>

    <div className={styles.explorer} data-detail={detail?"open":"closed"}>
      <section className={styles.master} aria-label={c.listLabel}>
        {cards.length===0?<p>{c.empty[filter]}</p>:<ul className={styles.cards} aria-label={c.listLabel}>{visible.map(card=>{
          const view=describe(card,insight,c);
          return <li key={card.id}><button type="button" data-card={card.id} data-kind={view.kind} aria-pressed={selected?.id===card.id} onClick={()=>choose(card.id)}>
            <span className={styles.cardTop}><Tag certainty={view.certainty} c={c}/><small>{c.filters[view.kind]}</small></span>
            <strong>{view.title}</strong>{view.sub&&<span className={styles.sub}>{view.sub}</span>}
          </button></li>})}</ul>}
        {cards.length>limit&&<button type="button" className="alt compact" onClick={()=>setLimit(limit+SHOWN)}>{c.more(Math.min(SHOWN,cards.length-limit))}</button>}
      </section>
      <aside className={styles.inspector} aria-label={c.inspector}>
        <button type="button" className={styles.back} onClick={back}>← {c.back}</button>
        <h4 ref={heading} tabIndex={-1}>{c.inspector}</h4>
        {!selected?<p>{c.inspectorEmpty}</p>
          :selected.kind==="gap"?<GapDetail card={selected} insight={insight} impact={impact} c={c}/>
          :selected.kind==="evidence"?<EvidenceDetail criterionId={selected.criterionId} insight={insight} c={c} onOpenTab={onOpenTab} onSelectFile={f=>{setFilter("all");const card=insight.cards.find(x=>(x.kind==="contract"||x.kind==="consumers")&&x.file===f.path);if(card)choose(card.id,false)}}/>
          :(()=>{const file=fileOf(selected);return file?<FileDetail key={selected.id} card={selected} file={file} insight={insight} impact={impact} analysisFile={file.contracts} c={c} context={context} onGraph={onGraph} onOpenTab={onOpenTab}/>:null})()}
      </aside>
    </div>
    {children}
  </div>;
}
