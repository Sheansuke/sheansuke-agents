// Run: node --experimental-strip-types --test modules/virtual-department/ui/existing.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {existingAgents} from "./existing.ts";

const agent=(id:string,departmentId:string|null,over:object={})=>({id,name:id,departmentId,...over});

test("groups lobby and other-department agents, leaving out this department and coordinators",()=>{
  const g=existingAgents([agent("here","d"),agent("l1",null),agent("o1","e"),agent("co","e",{isCoordinator:true}),agent("lc",null,{isCoordinator:true})],"d");
  assert.deepEqual(g.lobby.map(x=>x.agent.id),["l1"]);
  assert.deepEqual(g.elsewhere.map(x=>x.agent.id),["o1"]);
});
test("a name that repeats one of the department (case and spaces ignored) is flagged",()=>{
  const g=existingAgents([agent("a","d",{name:"Ana Lu"}),agent("b",null,{name:"ana  lu"}),agent("c","e",{name:"ANA_LU"}),agent("x","e",{name:"zoe"})],"d");
  assert.deepEqual(g.lobby.map(x=>x.nameTaken),[true]);
  assert.deepEqual(g.elsewhere.map(x=>[x.agent.id,x.nameTaken]),[["c",true],["x",false]]);
});
test("an empty list gives empty groups",()=>{assert.deepEqual(existingAgents([],"d"),{lobby:[],elsewhere:[]})});
