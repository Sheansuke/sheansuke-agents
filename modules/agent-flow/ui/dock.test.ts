// Run: node --experimental-strip-types --test modules/agent-flow/ui/dock.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {dockSummary as summary,dockItems as items,planStageCount,isStaleAutoPlanConflict} from "./dock.ts";
import {flowProgress} from "./turns.ts";
import {visiblePlan} from "./plan.ts";

type In={flow:any;coordinator:any;planError?:string;approvals?:number;closedFlow?:string|null;closedPlan?:string|null};
const withState=(i:In)=>({...i,progress:i.flow?flowProgress(i.flow):null,plan:visiblePlan(i.coordinator,i.closedPlan??null)});
const dockSummary=(i:In)=>summary(withState(i));
const dockItems=(i:In)=>items(withState(i));
const step=(position:number,status:string,over:object={})=>({position,stage:position,agentId:`a${position}`,agentName:`ag${position}`,provider:"codex",status,result:null,error:null,snapshot:null,steering:"",attempts:1,startedAt:null,finishedAt:null,...over});
const flow=(status:string,steps:any[],id="f1")=>({id,departmentId:"d",conversationId:"c",mode:"simulated",language:"es",request:"hola",references:[],status,error:null,revision:1,createdAt:"",updatedAt:"",steps}) as any;
const plan=(status:string,over:object={})=>({id:"p1",status,revision:1,layout:[[{agentId:"a",name:"a"}],[{agentId:"b",name:"b"}]],...over}) as any;
const co=(over:object={})=>({agentId:"k",enabled:true,busy:false,error:null,turns:0,plan:null,...over}) as any;

test("nothing to say means no dock, and a draft plan keeps its own card",()=>{
  assert.equal(dockSummary({flow:null,coordinator:null}),null);
  assert.equal(dockSummary({flow:null,coordinator:co({plan:plan("draft")})}),null);
});

test("a running flow is one calm-but-busy line naming who works",()=>{
  const s=dockSummary({flow:flow("running",[step(1,"done"),step(2,"running")]),coordinator:co()})!;
  assert.equal(s.tone,"busy");
  assert.deepEqual(s.primary,{kind:"running",done:1,total:2,agents:["ag2"],stage:2,stages:2});
  assert.equal(s.extra,0);
});

test("the dock names the coordinator during final parallel consolidation",()=>{
  const f=flow("running",[step(1,"done"),step(2,"done")]);
  f.consolidation={coordinatorId:"k",coordinatorName:"coord",status:"running",result:null,error:null,attempts:1};
  assert.deepEqual(dockSummary({flow:f,coordinator:co()})!.primary,{kind:"consolidating",coordinator:"coord"});
});

test("failures, empty-step pauses and approvals are urgent and come first",()=>{
  const failed=dockSummary({flow:flow("failed",[step(1,"done"),step(2,"failed",{error:"boom"})]),coordinator:co()})!;
  assert.equal(failed.tone,"urgent");
  assert.deepEqual(failed.primary,{kind:"failed",done:1,total:2,agents:["ag2"],noFiles:false,interrupted:false});
  const noFiles=dockSummary({flow:flow("failed",[step(1,"failed",{error:"flow.noFiles"})]),coordinator:co()})!;
  assert.equal((noFiles.primary as any).noFiles,true);
  const interrupted=dockSummary({flow:flow("interrupted",[step(1,"failed",{error:"flow.interrupted"})]),coordinator:co()})!;
  assert.equal((interrupted.primary as any).interrupted,true);
  const both=dockSummary({flow:flow("running",[step(1,"running")]),coordinator:co(),approvals:2})!;
  assert.equal(both.primary.kind,"approvals");
  assert.equal(both.tone,"urgent","the tone is the most pressing of all the items");
  assert.equal(both.extra,1);
});

test("the settled plan is a short line with its stage count, and closing a finished plan or flow removes it",()=>{
  const approved=dockSummary({flow:null,coordinator:co({plan:plan("approved")})})!;
  assert.deepEqual(approved.primary,{kind:"plan",status:"approved",stages:2});
  assert.equal(approved.tone,"calm");
  assert.equal(dockSummary({flow:null,coordinator:co({plan:plan("done")}),closedPlan:"p1"}),null);
  assert.equal(dockSummary({flow:flow("done",[step(1,"done")]),coordinator:co(),closedFlow:"f1"}),null);
  assert.equal(dockSummary({flow:flow("done",[step(1,"done")]),coordinator:co()})!.primary.kind,"finished");
  assert.equal(planStageCount(plan("approved",{layout:[[],[{agentId:"a",name:"a"}]]})),1);
});

test("the planning line carries the coordinator's current step and running time",()=>{
  const p=summary({flow:null,progress:null,plan:null,coordinator:co({busy:true,step:{kind:"skill",detail:"review"},elapsed:42})})!.primary;
  assert.deepEqual(p,{kind:"planning",step:{kind:"skill",detail:"review"},elapsed:42});
  assert.deepEqual(summary({flow:null,progress:null,plan:null,coordinator:co({busy:true})})!.primary,{kind:"planning",step:null,elapsed:null});
});

test("planning and its failures are reported, but a failure to approve a draft stays on the draft",()=>{
  assert.equal(dockSummary({flow:null,coordinator:co({busy:true})})!.primary.kind,"planning");
  assert.equal(dockSummary({flow:null,coordinator:co({error:"x"})})!.primary.kind,"planError");
  assert.equal(dockSummary({flow:null,coordinator:co({plan:plan("draft")}),planError:"plan.notDraft"}),null);
  assert.equal(dockSummary({flow:null,coordinator:co(),planError:"plan.busy"})!.primary.kind,"planError");
  assert.deepEqual(dockItems({flow:null,coordinator:co({busy:true,error:"x"})}).map(i=>i.kind),["planning"]);
});

test("a late plan.notDraft after auto-start finished the plan is stale and not reported, any other failure still is",()=>{
  const done=co({planAuto:true,plan:plan("done")});
  assert.equal(isStaleAutoPlanConflict("plan.notDraft",done),true);
  assert.equal(dockItems({flow:null,coordinator:done,planError:"plan.notDraft"}).some(i=>i.kind==="planError"),false);
  assert.equal(dockItems({flow:null,coordinator:co({planAuto:true,plan:plan("done"),error:"plan.notDraft"})}).some(i=>i.kind==="planError"),false);
  assert.equal(isStaleAutoPlanConflict("plan.notDraft",co({plan:plan("done")})),false,"without auto-start it is a real conflict");
  assert.equal(isStaleAutoPlanConflict("plan.notDraft",co({planAuto:true,plan:plan("approved")})),false);
  assert.equal(isStaleAutoPlanConflict("plan.busy",done),false);
  assert.equal(dockItems({flow:null,coordinator:done,planError:"plan.busy"}).some(i=>i.kind==="planError"),true);
});
