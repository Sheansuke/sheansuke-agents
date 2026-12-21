import test from "node:test";
import assert from "node:assert/strict";
import {buildInsight,linksFor,type AcceptanceInput,type Inputs} from "./impactInsight.ts";
import {analyzeContracts,MAX_COMPARED,type GitReader} from "./contractEvidence.ts";
import type {FileChange,TaskAcceptance,TaskImpact,ImpactFile} from "./types";
import type {CommandRun} from "../../agent-commands";

const root="C:\\work\\app";
const abs=(rel:string)=>root+"\\"+rel.replace(/\//g,"\\");
const change=(rel:string,over:Partial<FileChange>={}):FileChange=>({entryId:"e-"+rel,step:1,kind:"edited",path:abs(rel),undone:false,...over});
const scan={complete:true,reason:null,scanned:4,skipped:0,roots:1} as TaskImpact["scan"];
const impactFile=(rel:string,over:Partial<ImpactFile>={}):ImpactFile=>({path:abs(rel),state:"analyzed",dependencies:[],dependenciesTruncated:false,change:"edited",freshness:"current",...over});
const impact=(over:Partial<TaskImpact>={}):TaskImpact=>({files:[],omittedFiles:0,dependents:[],scan,supported:["ts"],...over});
const dependent=(importer:string,imports:string)=>({path:abs(importer),specifier:"./x",line:3,text:"import x from './x'",imports:abs(imports)});

function criterion(over:Record<string,unknown>={}){
  return {id:"c1",number:1,text:"Sessions expire",version:1,status:"pending" as const,review:null,history:[],evidenceFingerprint:"fp",agentClaim:"met" as const,evidenceCount:1,
    claims:[{id:"cl1",kind:"agentClaim" as const,step:1,agent:"ana",claim:"met" as const,note:"done",createdAt:"t",stale:false,staleReason:null,evidence:[
      {id:"f1",kind:"automatic" as const,type:"file" as const,subject:abs("src/session.ts"),facts:{change:"edited"},stale:false,staleReason:null},
      {id:"r1",kind:"automatic" as const,type:"command" as const,subject:"npm test",facts:{status:"done",exitCode:0},stale:false,staleReason:null}]}],...over};
}
const accepted=(...criteria:ReturnType<typeof criterion>[]):AcceptanceInput=>({state:"ok",data:{criteria,summary:{total:criteria.length,met:0,notMet:0,pending:criteria.length,withoutEvidence:0}} as unknown as TaskAcceptance});
const run=(command:string,over:Partial<CommandRun>={}):CommandRun=>({id:"run1",departmentId:"d",agentId:"a",agentName:"ana",flowId:"flow",command,cwd:root,status:"done",result:{exitCode:0,cancelled:false,timedOut:false,stdout:"",stderr:"",stdoutTruncated:false,stderrTruncated:false},error:null,...over});
const base=(over:Partial<Inputs>={}):Inputs=>({files:[],impact:null,contracts:null,acceptance:{state:"none"},runs:[],flowId:"flow",...over});

// ---------------------------------------------------------------------------------------------------------------
// Links between a changed file, a criterion and a command

test("the chain file → consumer → criterion → command is built only from the explicit claim and the engine's own records",()=>{
  const files=[change("src/session.ts")];
  const insight=buildInsight(base({files,flowId:"flow",
    impact:impact({files:[impactFile("src/session.ts")],dependents:[dependent("src/auth.ts","src/session.ts")]}),
    acceptance:accepted(criterion()),runs:[run("npm test")]}));
  const file=insight.files[0];
  assert.deepEqual(file.consumers.map(d=>d.path),[abs("src/auth.ts")]);
  assert.equal(file.links.length,1);
  assert.deepEqual([file.links[0].number,file.links[0].claim,file.links[0].outdated],[1,"met",false]);
  assert.deepEqual(file.links[0].commands.map(c=>[c.subject,c.outcome]),[["npm test","passed"]]);
  assert.equal(file.links[0].status,"pending","a claim and a passing command do not make the criterion met: only the user's review does");
  assert.deepEqual(insight.cards.filter(c=>c.kind!=="gap").map(c=>c.kind),["consumers","evidence"]);
});

test("nothing is linked by name or by words: a criterion that never named the file has no link",()=>{
  const other=criterion({id:"c2",number:2,text:"session.ts must validate the session",claims:[]});
  const insight=buildInsight(base({files:[change("src/session.ts")],impact:impact({files:[impactFile("src/session.ts")]}),acceptance:accepted(other)}));
  assert.deepEqual(insight.files[0].links,[]);
  const gaps=insight.cards.filter(c=>c.kind==="gap").map(c=>c.kind==="gap"?c.gap:"");
  assert.ok(gaps.includes("noEvidence")&&gaps.includes("criterionWithoutFile"));
  assert.equal(insight.counts.criteriaLinked,0);
});

test("a command's outcome comes from the run record when present and a failed run is shown as failed, not hidden",()=>{
  const input=accepted(criterion());
  const failed=linksFor(abs("src/session.ts"),"current",input,[run("npm test",{status:"failed",result:{exitCode:1} as CommandRun["result"]})],"flow");
  assert.equal(failed[0].commands[0].outcome,"failed");
  const noRecord=linksFor(abs("src/session.ts"),"current",input,[],"flow");
  assert.equal(noRecord[0].commands[0].outcome,"passed","without the run the recorded facts are used");
  const elsewhere=linksFor(abs("src/session.ts"),"current",input,[run("npm test",{flowId:"another",status:"failed"})],"flow");
  assert.equal(elsewhere[0].commands[0].outcome,"passed","a run of another task is not this task's result");
  const unknownExit=accepted(criterion({claims:[{...criterion().claims[0],evidence:[criterion().claims[0].evidence[0],{...criterion().claims[0].evidence[1],facts:{status:"done",exitCode:null}}]}]}));
  assert.equal(linksFor(abs("src/session.ts"),"current",unknownExit,null,"flow")[0].commands[0].outcome,"other");
});

test("stale evidence, an undone file and a file changed after the task are outdated, never current",()=>{
  const staleFact=criterion({claims:[{...criterion().claims[0],evidence:[{...criterion().claims[0].evidence[0],stale:true,staleReason:"fileUndone"}]}]});
  const links=linksFor(abs("src/session.ts"),"current",accepted(staleFact),[],"flow");
  assert.deepEqual([links[0].outdated,links[0].staleReason],[true,"fileUndone"]);
  const outside=linksFor(abs("src/session.ts"),"changedAfter",accepted(criterion()),[],"flow");
  assert.equal(outside[0].outdated,true,"the file was edited after the agent's last write");
  const insight=buildInsight(base({files:[change("src/session.ts")],impact:impact({files:[impactFile("src/session.ts",{freshness:"changedAfter"})]}),acceptance:accepted(criterion())}));
  assert.ok(insight.cards.some(c=>c.kind==="gap"&&c.gap==="outdated"&&c.detail==="file"));
  assert.equal(insight.cards.find(c=>c.kind==="evidence")?.certainty,"unknown");
});

test("a review made on older evidence is flagged on the link",()=>{
  const reviewed=criterion({status:"pending",review:{verdict:"met",note:null,reviewedAt:"t",stale:true,staleReason:"evidenceChanged"}});
  assert.equal(linksFor(abs("src/session.ts"),"current",accepted(reviewed),[],"flow")[0].reviewStale,"evidenceChanged");
});

test("a task without criteria, or whose criteria could not be read, says so instead of showing empty evidence",()=>{
  const none=buildInsight(base({files:[change("a.ts")],impact:impact({files:[impactFile("a.ts")]}),acceptance:{state:"none"}}));
  assert.ok(none.cards.some(c=>c.kind==="gap"&&c.gap==="noCriteria"));
  const broken=buildInsight(base({files:[change("a.ts")],impact:impact({files:[impactFile("a.ts")]}),acceptance:{state:"error"}}));
  assert.ok(broken.cards.some(c=>c.kind==="gap"&&c.gap==="acceptanceUnavailable"));
  assert.ok(!broken.cards.some(c=>c.kind==="gap"&&c.gap==="noEvidence"),"absence of evidence is not claimed when the evidence could not be read");
});

test("an incomplete search, omitted files, unreadable files and unsupported types are reported as unknowns",()=>{
  const insight=buildInsight(base({files:[change("a.ts"),change("gone.ts",{kind:"deleted"}),change("styles.css")],
    impact:impact({scan:{...scan,complete:false,reason:"depth"},omittedFiles:3,files:[impactFile("a.ts"),impactFile("gone.ts",{state:"missing",change:"deleted",freshness:"unknown"}),impactFile("styles.css",{state:"unsupported"})]}),
    acceptance:{state:"none"}}));
  const codes=insight.cards.filter(c=>c.kind==="gap").map(c=>c.kind==="gap"?c.gap:"");
  for(const code of ["scanIncomplete","omittedFiles","fileUnreadable","unsupportedFiles"])assert.ok(codes.includes(code),code);
});

test("a deleted file is not reported as lacking evidence and an undone or folder entry is not a file",()=>{
  const insight=buildInsight(base({files:[change("x.ts",{kind:"deleted"}),change("u.ts",{undone:true}),change("dir",{kind:"folder"})],
    impact:impact({files:[impactFile("x.ts",{state:"missing",change:"deleted",freshness:"unknown"})]}),acceptance:accepted(criterion({claims:[]}))}));
  assert.deepEqual(insight.files.map(f=>f.path),[abs("x.ts")]);
  assert.ok(!insight.cards.some(c=>c.kind==="gap"&&c.gap==="noEvidence"));
});

// ---------------------------------------------------------------------------------------------------------------
// Contract comparison against Git

const overview=(available=true)=>({git:{available,version:"2"},repos:[{id:"r1",name:"app",root,state:"ok"}],worktrees:[],withoutGit:[],omitted:0,generatedAt:0}) as never;
const status=(over:Record<string,unknown>={})=>({id:"r1",root,state:"ok",staged:[],unstaged:[],untracked:[],conflicts:[],...over}) as never;
const textDiff=(text:string,over:Record<string,unknown>={})=>({kind:"text",text,truncated:false,added:1,removed:1,generatedAt:0,...over}) as never;
const hunk="@@ -1,2 +1,2 @@\n-export function login(a: string) {}\n+export function login(a: string, b: boolean) {}\n";

function reader(over:Partial<GitReader>={}):GitReader&{calls:string[]}{
  const calls:string[]=[];
  return {calls,overview:async()=>{calls.push("overview");return overview()},status:async()=>{calls.push("status");return status({unstaged:[{path:"src/auth.ts",status:"modified"}]})},
    diff:async(_d,_r,side,path)=>{calls.push(`diff:${side}:${path}`);return textDiff(hunk)},...over};
}

test("a changed contract is found from Git's own diff and keeps the hunk that proves it",async()=>{
  const git=reader();
  const result=await analyzeContracts("d",[change("src/auth.ts")],git,()=>7);
  const file=result.files[0];
  assert.equal(file.state,"compared");
  assert.deepEqual(file.findings.map(f=>[f.kind,f.change,f.symbol,f.basis]),[["exports","changed","login","diff"]]);
  assert.equal(file.diffs[0].side,"unstaged");
  assert.ok(file.findings[0].id.startsWith("unstaged:"));
  assert.deepEqual(git.calls,["overview","status","diff:unstaged:src/auth.ts"]);
});

test("without a valid base the comparison is reported as undetermined, never as no change",async()=>{
  const clean=await analyzeContracts("d",[change("src/auth.ts")],reader({status:async()=>status()}));
  assert.deepEqual([clean.files[0].state,clean.files[0].reason],["undetermined","notListed"]);
  const outside=await analyzeContracts("d",[{...change("x.ts"),path:"D:\\elsewhere\\x.ts"}],reader());
  assert.equal(outside.files[0].reason,"notInRepo");
  const noGit=await analyzeContracts("d",[change("src/auth.ts")],reader({overview:async()=>overview(false)}));
  assert.deepEqual([noGit.gitAvailable,noGit.files[0].reason],[false,"gitUnavailable"]);
  const broken=await analyzeContracts("d",[change("src/auth.ts")],reader({overview:async()=>{throw Error("x")}}));
  assert.equal(broken.files[0].reason,"error");
  const failing=await analyzeContracts("d",[change("src/auth.ts")],reader({status:async()=>{throw Error("x")}}));
  assert.equal(failing.files[0].reason,"error");
  for(const [kind,reason] of [["sensitive","sensitive"],["binary","binary"],["tooBig","tooBig"],["symlink","unreadable"]] as const){
    const result=await analyzeContracts("d",[change("src/auth.ts")],reader({diff:async()=>({kind,text:"",truncated:false,added:0,removed:0,generatedAt:0}) as never}));
    assert.deepEqual([result.files[0].state,result.files[0].reason],["undetermined",reason],kind);
  }
});

test("a new file has no previous version: its findings are added and marked as not compared",async()=>{
  const created="--- /dev/null\n+++ b/src/new.ts\n@@ -0,0 +1,1 @@\n+export const a = 1;\n";
  const git=reader({status:async()=>status({untracked:[{path:"src/new.ts",status:"added"}]}),diff:async()=>textDiff(created)});
  const result=await analyzeContracts("d",[change("src/new.ts",{kind:"created"})],git);
  assert.deepEqual(result.files[0].findings.map(f=>[f.change,f.basis]),[["added","newFile"]]);
});

test("a diff cut by Git is partial, and a file type that is not read is not compared or sent to Git",async()=>{
  const git=reader({diff:async()=>textDiff(hunk,{truncated:true})});
  const result=await analyzeContracts("d",[change("src/auth.ts"),change("notes.md")],git);
  assert.equal(result.files.find(f=>f.path.endsWith("auth.ts"))?.partial,true);
  assert.equal(result.files.find(f=>f.path.endsWith("notes.md"))?.state,"unsupported");
  assert.ok(!git.calls.some(c=>c.includes("notes.md")));
  const none=reader();
  await analyzeContracts("d",[change("notes.md")],none);
  assert.deepEqual(none.calls,[],"nothing to compare, so Git is not even asked");
});

test("at most MAX_COMPARED diffs are read; the rest are reported as not compared",async()=>{
  const names=Array.from({length:MAX_COMPARED+2},(_,i)=>`src/f${i}.ts`);
  const git=reader({status:async()=>status({unstaged:names.map(path=>({path,status:"modified"}))})});
  const result=await analyzeContracts("d",names.map(n=>change(n)),git);
  assert.equal(result.files.filter(f=>f.state==="compared").length,MAX_COMPARED);
  assert.equal(result.files.filter(f=>f.reason==="limit").length,2);
});

test("contract findings reach the screen as observed cards and an undetermined file as an unknown",async()=>{
  const git=await analyzeContracts("d",[change("src/auth.ts"),change("src/other.ts")],reader({status:async()=>status({unstaged:[{path:"src/auth.ts",status:"modified"}]})}));
  const insight=buildInsight(base({files:[change("src/auth.ts"),change("src/other.ts")],impact:impact({files:[impactFile("src/auth.ts"),impactFile("src/other.ts")]}),contracts:git}));
  assert.deepEqual(insight.cards.filter(c=>c.kind==="contract").map(c=>c.certainty),["observed"]);
  assert.ok(insight.cards.some(c=>c.kind==="gap"&&c.gap==="noBase"&&c.detail==="notListed"));
  assert.equal(insight.counts.contracts,1);
  assert.equal(insight.counts.undetermined,1);
});
