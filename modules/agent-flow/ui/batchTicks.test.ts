// Run: node --experimental-strip-types --test modules/agent-flow/ui/batchTicks.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {compositionOf,dependentsOf,toggleChange,type BatchChange} from "./batchTicks.ts";

// agent (0) <- skill (1) <- note (2); an unrelated change (3).
const changes:BatchChange[]=[{id:"a",index:0,dependsOn:[]},{id:"s",index:1,dependsOn:[0]},{id:"n",index:2,dependsOn:[1]},{id:"x",index:3,dependsOn:[]}];
const all=new Set(changes.map(c=>c.id));

test("unticking a parent unticks everything that depends on it, and only that",()=>{
  assert.deepEqual([...toggleChange(changes,all,"a")].sort(),["x"]);
  assert.deepEqual([...toggleChange(changes,all,"s")].sort(),["a","x"]);
  assert.deepEqual([...toggleChange(changes,all,"x")].sort(),["a","n","s"]);
});
test("ticking a child ticks the parents it belongs to",()=>{
  assert.deepEqual([...toggleChange(changes,new Set(["x"]),"n")].sort(),["a","n","s","x"]);
  assert.deepEqual([...toggleChange(changes,new Set(),"s")].sort(),["a","s"]);
});
test("an unknown id changes nothing and the dependents are listed for the note",()=>{
  assert.deepEqual([...toggleChange(changes,all,"zz")].sort(),["a","n","s","x"]);
  assert.deepEqual(dependentsOf(changes,"a").sort(),["n","s"]);
  assert.deepEqual(dependentsOf(changes,"x"),[]);
});
test("the composition counts new agents, the flow order and Skills separately",()=>{
  const kinds=[{kind:"agent.create"},{kind:"agent.create"},{kind:"agent.create"},{kind:"flow.layout"}];
  assert.deepEqual(compositionOf(kinds),{agents:3,flow:1,skills:0,settings:0,instructions:0,other:0});
  assert.deepEqual(compositionOf([{kind:"skill.create"},{kind:"skill.edit"},{kind:"demo.setting"}]),{agents:0,flow:0,skills:2,settings:0,instructions:0,other:1});
  assert.deepEqual(compositionOf([{kind:"agent.settings"},{kind:"agent.settings"}]),{agents:0,flow:0,skills:0,settings:2,instructions:0,other:0});
});
