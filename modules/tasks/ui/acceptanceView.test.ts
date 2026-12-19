import test from "node:test";
import assert from "node:assert/strict";
import {acceptanceEmpty,appendDraft,canReview,correctionDraft,filterCounts,filterCriteria,splitStale} from "./acceptanceView.ts";
import type {AcceptanceCriterion} from "./types.ts";

const c=(number:number,status:AcceptanceCriterion["status"],evidenceCount=0):AcceptanceCriterion=>({id:"id"+number,number,text:"Criterio "+number,version:1,status,review:null,agentClaim:null,evidenceCount,claims:[]});
const all=[c(1,"met",2),c(2,"pending"),c(3,"notMet",1),c(4,"pending",1)];

test("filters follow the engine's statuses and 'no evidence' is its own view",()=>{
  assert.deepEqual(filterCriteria(all,"all").map(x=>x.number),[1,2,3,4]);
  assert.deepEqual(filterCriteria(all,"pending").map(x=>x.number),[2,4]);
  assert.deepEqual(filterCriteria(all,"met").map(x=>x.number),[1]);
  assert.deepEqual(filterCriteria(all,"noEvidence").map(x=>x.number),[2]);
});
test("counts come from the engine's summary",()=>{
  assert.deepEqual(filterCounts({criteria:all,summary:{total:4,met:1,notMet:1,pending:2,withoutEvidence:1}}),{all:4,pending:2,met:1,notMet:1,noEvidence:1});
});
test("empty states: a task without a plan, a plan without criteria, and a list",()=>{
  assert.equal(acceptanceEmpty({criteria:[],supported:false}),"unsupported");
  assert.equal(acceptanceEmpty({criteria:[]}),"none","an old plan has none");
  assert.equal(acceptanceEmpty({criteria:all,supported:true}),null);
});
test("review controls need a task that started",()=>{
  assert.equal(canReview({started:false,supported:true}),false);
  assert.equal(canReview({started:true,supported:true}),true);
  assert.equal(canReview({supported:false}),false);
});
test("stale items are split off, never dropped",()=>{
  const {current,stale}=splitStale([{id:1,stale:false},{id:2,stale:true}]);
  assert.deepEqual([current.length,stale.length],[1,1]);
});
test("the correction request carries the criterion and the user's words, and keeps what was typed",()=>{
  const text=correctionDraft(all[2],"Hacer el informe","falta la fuente",true);
  assert.match(text,/Criterio de aceptación 3: «Criterio 3»/);
  assert.match(text,/Motivo: falta la fuente/);
  assert.doesNotMatch(correctionDraft(all[2],"x","  ",false),/Reason/);
  assert.equal(appendDraft("",text),text);
  assert.equal(appendDraft("hola  \n","B"),"hola\n\nB");
});

import {progressOf,uniqueFacts} from "./acceptanceView.ts";
import type {AcceptanceClaim} from "./types.ts";
test("progress counts only current verdicts as reviewed",()=>{
  assert.deepEqual(progressOf({total:4,met:1,notMet:1,pending:2,withoutEvidence:3}),{reviewed:2,total:4,pending:2,withoutEvidence:3,percent:50});
  assert.equal(progressOf({total:0,met:0,notMet:0,pending:0,withoutEvidence:0}).percent,0);
});
test("a fact named by two statements is listed once, with both names, and outdated facts go last",()=>{
  const fact=(id:string,subject:string,stale=false)=>({id,kind:"automatic" as const,type:"file" as const,subject,facts:null,stale,staleReason:stale?"retried" as const:null});
  const claim=(id:string,step:number,evidence:ReturnType<typeof fact>[]):AcceptanceClaim=>({id,kind:"agentClaim",step,agent:"Ana",claim:"met",note:null,createdAt:"",stale:false,staleReason:null,evidence});
  const facts=uniqueFacts([claim("a",1,[fact("f1","r.md",true),fact("f2","r.md")]),claim("b",2,[fact("f3","r.md")])]);
  assert.deepEqual(facts.map(f=>[f.subject,f.stale,f.namedBy.length]),[["r.md",false,2],["r.md",true,1]]);
});
