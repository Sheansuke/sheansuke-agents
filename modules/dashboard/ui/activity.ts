import type {ActivityRow} from "./types";

/** A local model under the name the user picked (same rule as `modelDisplay` in web/types; kept here so this file loads without the app). */
const shownModel=(model:string|null)=>model===null?null:model.replace(/-ctx32k$/,"");
export type Period="24h"|"7d"|"30d"|"all";
export const PERIODS:readonly Period[]=["24h","7d","30d","all"];
const PERIOD_MS:Record<Exclude<Period,"all">,number>={"24h":86400000,"7d":7*86400000,"30d":30*86400000};
export type Facet="provider"|"model"|"agent"|"department";
export type Filters={period:Period}&Record<Facet,string>;
export const ALL="all";
export const NO_FILTERS:Filters={period:"30d",provider:ALL,model:ALL,agent:ALL,department:ALL};
/** The value a row has for a facet; "" is a run whose model/department is not known. */
export function facetValue(row:ActivityRow,facet:Facet):string{
  switch(facet){
    case "provider":return row.runtime==="ollama"?"ollama":row.provider;
    case "model":return shownModel(row.model)??"";
    case "agent":return row.agentId;
    case "department":return row.departmentId??"";
  }
}
export function facetLabel(row:ActivityRow,facet:Facet):string{
  return facet==="agent"?row.agentName:facet==="department"?row.departmentName??"":facetValue(row,facet);
}
export function applyFilters(rows:ActivityRow[],filters:Filters,now:number):ActivityRow[]{
  const cutoff=filters.period==="all"?-Infinity:now-PERIOD_MS[filters.period];
  return rows.filter(row=>{
    const at=Date.parse(row.at);
    if(!Number.isFinite(at)||at<cutoff)return false;
    return (["provider","model","agent","department"] as Facet[]).every(f=>filters[f]===ALL||facetValue(row,f)===filters[f]);
  });
}
/** Options of a filter, most used first. A filter is worth showing only when it can tell two things apart. */
export function facetOptions(rows:ActivityRow[],facet:Facet):{value:string;label:string;count:number}[]{
  const seen=new Map<string,{value:string;label:string;count:number}>();
  for(const row of rows){
    const value=facetValue(row,facet);
    const entry=seen.get(value);
    if(entry)entry.count++;else seen.set(value,{value,label:facetLabel(row,facet),count:1});
  }
  return [...seen.values()].sort((a,b)=>b.count-a.count||a.label.localeCompare(b.label));
}
export type Totals={requests:number;failed:number;withUsage:number;withInput:number;withOutput:number;input:number;output:number;cacheRead:number;cacheWrite:number};
/** Totals over the rows. Tokens add only what the provider reported: a run without usage adds nothing and is counted apart. */
export function summarize(rows:ActivityRow[]):Totals{
  const t:Totals={requests:rows.length,failed:0,withUsage:0,withInput:0,withOutput:0,input:0,output:0,cacheRead:0,cacheWrite:0};
  for(const row of rows){
    if(!row.ok)t.failed++;
    const u=row.usage;
    if(u&&(u.input!==null||u.output!==null||u.cacheRead!==null||u.cacheWrite!==null)){
      t.withUsage++;if(u.input!==null)t.withInput++;if(u.output!==null)t.withOutput++;t.input+=u.input??0;t.output+=u.output??0;t.cacheRead+=u.cacheRead??0;t.cacheWrite+=u.cacheWrite??0;
    }
  }
  return t;
}
