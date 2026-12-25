// Run: node --experimental-strip-types --test modules/agent-flow/ui/departments.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {signalOf,needsAttention,markActiveSeen,seedSeen,type DepartmentSummary} from "./departments.ts";

const brief=(id:string,status:string,extra:object={})=>({id,status,mode:"simulated",error:null,revision:1,updatedAt:"",total:2,done:status==="done"?2:1,current:null,failed:null,delivery:null,...extra}) as any;
const dep=(departmentId:string,flow:any,approvals:any[]=[]):DepartmentSummary=>({departmentId,flow,approvals});
const ask=(id:string)=>({id,agentId:"a",agentName:"zoe",op:"ask",path:"publicar",flowId:"f"});

test("an approval wins over everything, then a failure, then work in progress",()=>{
  assert.equal(signalOf(dep("d",brief("f","running"),[ask("1")]),undefined),"approval");
  assert.equal(signalOf(dep("d",brief("f","failed")),undefined),"failed");
  assert.equal(signalOf(dep("d",brief("f","interrupted")),undefined),"failed");
  assert.equal(signalOf(dep("d",brief("f","running")),undefined),"running");
  assert.equal(signalOf(dep("d",null),undefined),null);
  assert.equal(signalOf(dep("d",null,[ask("1")]),undefined),"approval","a direct chat can also wait for an approval");
});

test("a finished flow is news until the department is opened; a stopped one never is",()=>{
  assert.equal(signalOf(dep("d",brief("f","done")),undefined),"done");
  assert.equal(signalOf(dep("d",brief("f","done")),"f"),null);
  assert.equal(signalOf(dep("d",brief("f2","done")),"f"),"done","a newer flow is news again");
  assert.equal(signalOf(dep("d",brief("f","stopped")),undefined),null);
  assert.ok(needsAttention("done")&&needsAttention("failed")&&needsAttention("approval")&&!needsAttention("running")&&!needsAttention(null));
});

test("the active department's finished flow is marked seen, a running one is not",()=>{
  const seen={};
  assert.equal(markActiveSeen(seen,[dep("a",brief("f","running"))],"a"),seen);
  assert.deepEqual(markActiveSeen(seen,[dep("a",brief("f","done")),dep("b",brief("g","done"))],"a"),{a:"f"});
  const already={a:"f"};
  assert.equal(markActiveSeen(already,[dep("a",brief("f","done"))],"a"),already,"same object when nothing changes");
});

test("on first use, flows that already ended are not announced",()=>{
  assert.deepEqual(seedSeen([dep("a",brief("f","done")),dep("b",brief("g","running")),dep("c",null)]),{a:"f"});
});

test("a plan waiting for the user is reported after approvals and before a failure",()=>{
  const base={departmentId:"d",flow:null,approvals:[]} as any;
  assert.equal(signalOf({...base,planDraft:true},undefined),"plan");
  assert.equal(signalOf({...base,planDraft:false},undefined),null);
  const blockers=[{id:"b",revision:1,agentName:"Leo",question:"?"}];
  assert.equal(signalOf({...base,planDraft:true,blockers},undefined),"question","a question goes before a plan");
  assert.equal(signalOf({...base,blockers,approvals:[{id:"a"}]},undefined),"approval");
  assert.equal(needsAttention("question"),true);
  assert.equal(signalOf({...base,planDraft:true,approvals:[{id:"a"}]},undefined),"approval");
  assert.equal(signalOf({...base,planDraft:true,flow:{id:"f",status:"failed"}},undefined),"plan");
  assert.equal(needsAttention("plan"),true);
});
