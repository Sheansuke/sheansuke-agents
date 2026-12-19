import type {FileChange,ImpactDependency,ImpactDependent,ImpactFile,TaskImpact} from "./types";

/** Recorded entries the engine can look at: still current (not undone) and not just a created folder. */
export function impactEligible(files:readonly FileChange[]):number{
  return files.filter(f=>!f.undone&&f.kind!=="folder").length;
}

const unavailable=new Set<ImpactFile["state"]>(["missing","outside","sensitive","link","tooBig","binary","unreadable"]);
export type ImpactEmpty="noFiles"|"nothingReadable"|"noRelations";
export type ImpactSummary={
  analyzed:number;unsupported:number;unavailable:number;
  /** Imports found in changed files that point to a file the engine could name. */
  observed:number;
  /** Imports found in changed files whose target was not found or is not shown. */
  unresolved:number;
  dependents:number;
  /** The search for dependents covered every folder it set out to cover. */
  searchComplete:boolean;
  /** Why there is nothing to list; null when something is listed. */
  empty:ImpactEmpty|null;
};
export function impactSummary(impact:TaskImpact):ImpactSummary{
  const files=impact.files;
  const analyzed=files.filter(f=>f.state==="analyzed").length;
  const all=files.flatMap(f=>f.dependencies);
  const observed=all.filter(d=>d.resolution==="resolved").length;
  const unresolved=all.length-observed;
  const dependents=impact.dependents.length;
  // A changed file this analysis cannot read (a stylesheet, say) can still have dependents, so they count as something to list.
  const empty:ImpactEmpty|null=files.length===0?"noFiles":(analyzed===0&&dependents===0)?"nothingReadable":(all.length===0&&dependents===0)?"noRelations":null;
  return {analyzed,unsupported:files.filter(f=>f.state==="unsupported").length,unavailable:files.filter(f=>unavailable.has(f.state)).length,observed,unresolved,dependents,searchComplete:impact.scan.complete,empty};
}

/** Possible-impact files grouped under the changed file they import, in order of first appearance. */
export function groupDependents(dependents:readonly ImpactDependent[]):{imports:string;items:ImpactDependent[]}[]{
  const groups=new Map<string,ImpactDependent[]>();
  for(const item of dependents){const list=groups.get(item.imports)??[];list.push(item);groups.set(item.imports,list)}
  return [...groups].map(([imports,items])=>({imports,items}));
}

/** Paths from the engine can differ only by separator or case (Windows), so files are matched on this key. */
export const pathKey=(path:string)=>path.replace(/\\/g,"/").toLowerCase();

/** One file of the relationship view: a file the task recorded (or, when the engine names an importer's target that is not among them, that target),
 *  with only what the engine observed: the imports found in its text and the unchanged files whose text imports it. */
export type ImpactNode={key:string;path:string;
  /** null: the engine named this file as an import target of a dependent but did not analyze it. */
  state:ImpactFile["state"]|null;
  imports:ImpactDependency[];importsTruncated:boolean;importers:ImpactDependent[]};
export function impactNodes(impact:TaskImpact):ImpactNode[]{
  const nodes=new Map<string,ImpactNode>();
  for(const file of impact.files){
    const key=pathKey(file.path);
    if(nodes.has(key))continue;
    nodes.set(key,{key,path:file.path,state:file.state,imports:file.dependencies,importsTruncated:file.dependenciesTruncated,importers:[]});
  }
  for(const item of impact.dependents){
    const key=pathKey(item.imports);
    const node=nodes.get(key)??{key,path:item.imports,state:null,imports:[],importsTruncated:false,importers:[]};
    node.importers.push(item);nodes.set(key,node);
  }
  return [...nodes.values()];
}

/** What the inspector shows: a whole file, one import found in it, or one unchanged file that imports it. */
export type ImpactSelection={node:string;relation:null|{kind:"import"|"importer";index:number}};
/** The selection if it still points at something in `nodes` (a refresh may drop it); otherwise the first file. */
export function resolveSelection(nodes:readonly ImpactNode[],selection:ImpactSelection|null):ImpactSelection|null{
  if(nodes.length===0)return null;
  const node=nodes.find(n=>n.key===selection?.node);
  if(!node||!selection)return {node:nodes[0].key,relation:null};
  const rel=selection.relation;
  if(rel&&rel.index>=(rel.kind==="import"?node.imports.length:node.importers.length))return {node:node.key,relation:null};
  return selection;
}

/** The last `parts` segments of a path, for narrow panels. The full path stays available as the element title. */
export function shortPath(path:string,parts=3):string{
  const segments=path.replace(/\\/g,"/").split("/").filter(Boolean);
  return segments.length>parts?"…/"+segments.slice(-parts).join("/"):segments.join("/");
}
