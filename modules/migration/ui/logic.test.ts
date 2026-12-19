import test from "node:test";
import assert from "node:assert/strict";
import {applyBlockers,defaultSelection,groupBySection,needsConfirmation,readiness,toggle} from "./logic.ts";
import type {MigrationItem,MigrationPlan} from "./types.ts";

const row=(id:string,section:MigrationItem["section"],over:Partial<MigrationItem>={}):MigrationItem=>({id,section,kind:"x",action:"create",title:id,evidence:[],inferred:false,selectable:true,defaultSelected:true,dependsOn:[],problems:[],flags:[],meta:null,...over});
const plan=(items:MigrationItem[],over:Partial<MigrationPlan>={}):MigrationPlan=>({planHash:"sha256:a",source:{},departmentId:null,departmentName:"D",willCreateDepartment:true,items,gaps:[],assumptions:[],manual:[],warnings:[],limits:{changes:items.length,maxChanges:40,textChars:0,maxTextChars:120000},readiness:{verdict:"operational",missing:[]},wouldBeNoop:false,...over});
const full=()=>plan([
  row("department","department"),row("coordinator","coordinator",{provides:"coordinator",dependsOn:["department"]}),
  row("agent:a","agents",{provides:"agent",dependsOn:["department"]}),row("instructions:a","instructions",{dependsOn:["agent:a"]}),
  row("flow","flow",{provides:"flow",dependsOn:["agent:a"]}),
]);

test("default selection skips update rows and rows with problems",()=>{
  const p=plan([row("a","agents"),row("b","instructions",{defaultSelected:false,action:"update"}),row("c","agents",{problems:["providerUnavailable"]}),row("d","agents",{selectable:false,action:"reuse"})]);
  assert.deepEqual(defaultSelection(p),["a"]);
});
test("unticking a row unticks what depends on it; ticking brings its dependencies",()=>{
  const p=full();const all=defaultSelection(p);
  const after=toggle(p,all,"agent:a");
  assert.deepEqual(after,["department","coordinator"]);
  assert.deepEqual(toggle(p,after,"flow"),["department","coordinator","agent:a","flow"]);
});
test("a row with a problem cannot be ticked, nor one that needs it",()=>{
  const p=plan([row("agent:a","agents",{problems:["x"],provides:"agent"}),row("flow","flow",{dependsOn:["agent:a"],provides:"flow"})]);
  assert.deepEqual(toggle(p,[],"flow"),[]);assert.deepEqual(toggle(p,[],"agent:a"),[]);
});
test("a migration without coordinator, agents or flow is incomplete, never operational",()=>{
  const p=full();
  assert.equal(readiness(p,defaultSelection(p)).verdict,"operational");
  const r=readiness(p,["department"]);
  assert.equal(r.verdict,"incomplete");assert.deepEqual(r.missing,["coordinator","agents","flow"]);
});
test("blocking gaps and blocking manual items keep it incomplete; non blocking ones are listed",()=>{
  const g=full();g.gaps=[{about:"x",what:"y",severity:"blocking"}];
  assert.equal(readiness(g,defaultSelection(g)).verdict,"incomplete");
  const m=full();m.manual=[{kind:"k",note:"n",blocking:false}];
  assert.equal(readiness(m,defaultSelection(m)).verdict,"operational_with_manual_items");
  const b=full();b.manual=[{kind:"k",note:"n",blocking:true}];
  assert.deepEqual(readiness(b,defaultSelection(b)).missing,["blockingManual"]);
});
test("a ticked row with a problem blocks",()=>{
  const p=full();p.items[2].problems=["nameTaken"];
  assert.equal(readiness(p,["department","agent:a"]).verdict,"blocked");
  assert.ok(applyBlockers(p,["agent:a"]).includes("blocked"));
});
test("nothing selected blocks Apply; sections keep the card order",()=>{
  const p=full();
  assert.deepEqual(applyBlockers(p,[]),["nothingSelected","incomplete"]);
  assert.deepEqual(groupBySection(p).map(g=>g.section),["department","coordinator","agents","instructions","flow"]);
});

test("a flagged row needs its own confirmation and an incomplete set needs the explicit choice",()=>{
  const p=full();p.items[3].flags=["link"];
  const all=defaultSelection(p);
  assert.deepEqual(needsConfirmation(p,all).map(i=>i.id),["instructions:a"]);
  assert.deepEqual(applyBlockers(p,all),["needsConfirmation"]);
  assert.deepEqual(applyBlockers(p,all,["instructions:a"]),[]);
  const partial=["department","agent:a"];
  assert.ok(applyBlockers(p,partial,[]).includes("incomplete"));
  assert.ok(!applyBlockers(p,partial,[],true).includes("incomplete"));
});
