import type {GitDetail,GitDiff,GitOverview,GitSide} from "../../git";
import {contractSupport,detectContracts,type ContractBasis,type ContractFinding} from "./contractDiff.ts";
import {reviewDiffs,reviewPath,reviewRepos,reviewTargets,type ReviewDiff} from "./reviewEvidence.ts";
import type {FileChange} from "./types";

/** Why a contract comparison could not be made for a file. The screen says it plainly: "cannot be determined", never "no change". */
export type NoBase="gitUnavailable"|"notInRepo"|"notListed"|"sensitive"|"binary"|"tooBig"|"unreadable"|"limit"|"error";
/** One piece of Git's diff for the file, kept so a finding can open the exact hunk. */
export type FileDiff={side:GitSide;repo:string;path:string;text:string;truncated:boolean;added:number;removed:number;basis:ContractBasis};
export type FileContracts={
  path:string;
  /** `compared`: at least one diff was read (findings may be empty). `undetermined`: no valid base. `unsupported`: the file type is not read. */
  state:"compared"|"undetermined"|"unsupported";
  reason?:NoBase;
  findings:ContractFinding[];diffs:FileDiff[];
  /** The diff was cut by Git's size limit: later changes of the file were not read. */
  partial:boolean;
};
export type ContractAnalysis={files:FileContracts[];checkedAt:number;
  /** Git said it is not available, so no file could be compared. */
  gitAvailable:boolean};

/** The three reads of the Git review API this analysis needs. Injected so the analysis runs without the app. */
export type GitReader={
  overview:(departmentId:string)=>Promise<GitOverview>;
  status:(departmentId:string,repo:string)=>Promise<GitDetail>;
  diff:(departmentId:string,repo:string,side:GitSide,path:string)=>Promise<GitDiff>;
};
/** Files whose diff is read at most; the rest are reported as not compared because of the limit. */
export const MAX_COMPARED=30;

const keyOf=(path:string)=>reviewPath(path);
const noBase=(path:string,reason:NoBase):FileContracts=>({path,state:"undetermined",reason,findings:[],diffs:[],partial:false});
const reasonOf=(kind:GitDiff["kind"]):NoBase=>kind==="sensitive"?"sensitive":kind==="tooBig"?"tooBig":kind==="binary"?"binary":"unreadable";

/** Compares the files the task recorded with Git's own base (the index for unstaged changes, HEAD for staged ones, nothing for a new file).
 *  Read only: it asks Git for status and diffs of files Git itself lists, and never starts a model. The diff is the CHECKOUT's, so it may also hold
 *  edits that are not the task's: the screen says so next to every finding. */
export async function analyzeContracts(departmentId:string,files:readonly FileChange[],reader:GitReader,now=()=>Date.now()):Promise<ContractAnalysis>{
  const current=files.filter(f=>!f.undone&&f.kind!=="folder");
  const paths=[...new Map(current.map(f=>{const p=f.to??f.path;return [keyOf(p),{path:p,file:f}] as const})).values()];
  const supported=paths.filter(p=>contractSupport(p.path).length>0);
  const result:FileContracts[]=paths.filter(p=>!supported.includes(p)).map(p=>({path:p.path,state:"unsupported",findings:[],diffs:[],partial:false}));
  if(!supported.length)return {files:result,checkedAt:now(),gitAvailable:true};
  let overview:GitOverview;
  try{overview=await reader.overview(departmentId)}
  catch{return {files:[...result,...supported.map(p=>noBase(p.path,"error"))],checkedAt:now(),gitAvailable:false}}
  if(!overview.git.available)return {files:[...result,...supported.map(p=>noBase(p.path,"gitUnavailable"))],checkedAt:now(),gitAvailable:false};

  const repos=reviewRepos(overview);
  const grouped=reviewTargets(supported.map(p=>p.file),repos);
  const where=new Map<string,string>();
  for(const [repo,set] of grouped)for(const p of set)where.set(p,repo);
  const diffsByFile=new Map<string,ReviewDiff[]>();
  const failed=new Set<string>();
  await Promise.all([...grouped].map(async([repo,wanted])=>{
    try{
      const detail=await reader.status(departmentId,repo);
      if(detail.state!=="ok"){wanted.forEach(p=>failed.add(p));return}
      for(const diff of reviewDiffs(detail,wanted)){const key=reviewPath(diff.root+"/"+diff.path);const list=diffsByFile.get(key)??[];list.push(diff);diffsByFile.set(key,list)}
    }catch{wanted.forEach(p=>failed.add(p))}
  }));

  let budget=MAX_COMPARED;
  for(const entry of supported){
    const key=keyOf(entry.path);
    if(!where.has(key)){result.push(noBase(entry.path,"notInRepo"));continue}
    if(failed.has(key)){result.push(noBase(entry.path,"error"));continue}
    const listed=diffsByFile.get(key)??[];
    if(!listed.length){result.push(noBase(entry.path,"notListed"));continue}
    if(budget<=0){result.push(noBase(entry.path,"limit"));continue}
    budget-=1;
    const out:FileContracts={path:entry.path,state:"compared",findings:[],diffs:[],partial:false};
    let problem:NoBase|null=null;
    for(const item of listed){
      if(item.side==="conflict"){problem="unreadable";continue}
      try{
        const diff=await reader.diff(departmentId,item.repo,item.side,item.path);
        if(diff.kind!=="text"){problem=reasonOf(diff.kind);continue}
        const basis:ContractBasis=item.side==="untracked"?"newFile":"diff";
        out.diffs.push({side:item.side,repo:item.repo,path:item.path,text:diff.text,truncated:diff.truncated,added:diff.added,removed:diff.removed,basis});
        if(diff.truncated)out.partial=true;
        out.findings.push(...detectContracts(entry.path,diff.text,basis).map(f=>({...f,id:`${item.side}:${f.id}`})));
      }catch{problem="error"}
    }
    // Nothing readable at all: the comparison is unavailable (a partly read file keeps what it found and says it is partial).
    if(!out.diffs.length&&problem){result.push(noBase(entry.path,problem));continue}
    if(problem)out.partial=true;
    result.push(out);
  }
  return {files:result,checkedAt:now(),gitAvailable:true};
}

/** The diff that holds a finding, to open exactly its hunk. */
export function diffOf(file:FileContracts|undefined,finding:ContractFinding):FileDiff|undefined{
  return file?.diffs.find(d=>finding.id.startsWith(d.side+":"))??file?.diffs[0];
}
