import test from "node:test";
import assert from "node:assert/strict";
import {cleanCriteria,criteriaDraftOf,criteriaEdits,criteriaProblem,moveCriterion,MAX_CRITERIA} from "./criteria.ts";

const plan={criteria:[{id:"a",text:"Abre la página",version:1},{id:"b",text:"Hay README",version:1}]};

test("a plan saved before criteria existed reads as an empty list",()=>{
  assert.deepEqual(criteriaDraftOf({}),[]);
  assert.equal(criteriaEdits({},[]),undefined,"nothing to send for nothing");
});
test("an unchanged list is not sent, so a task-only edit never touches the criteria",()=>{
  assert.equal(criteriaEdits(plan,criteriaDraftOf(plan)),undefined);
  assert.equal(criteriaEdits(plan,[{id:"a",text:"  Abre la página "},{id:"b",text:"Hay README"}]),undefined,"surrounding spaces are not a change");
});
test("rewording, adding, removing and reordering are sent as the whole new list with ids kept",()=>{
  assert.deepEqual(criteriaEdits(plan,[{id:"a",text:"Abre sin errores"},{id:"b",text:"Hay README"}]),[{id:"a",text:"Abre sin errores"},{id:"b",text:"Hay README"}]);
  assert.deepEqual(criteriaEdits(plan,[{id:"b",text:"Hay README"},{text:"Nuevo"}]),[{id:"b",text:"Hay README"},{text:"Nuevo"}]);
  assert.deepEqual(criteriaEdits(plan,[]),[],"the user may remove them all");
  assert.deepEqual(criteriaEdits(plan,[plan.criteria[1],plan.criteria[0]].map(c=>({id:c.id,text:c.text}))),[{id:"b",text:"Hay README"},{id:"a",text:"Abre la página"}]);
});
test("blank lines are dropped and the limit is checked after that",()=>{
  assert.deepEqual(cleanCriteria([{text:"  "},{text:"x"}]),[{text:"x"}]);
  const many=Array.from({length:MAX_CRITERIA+1},(_,i)=>({text:`c${i}`}));
  assert.equal(criteriaProblem(many),"tooMany");
  assert.equal(criteriaProblem([...many.slice(0,MAX_CRITERIA),{text:" "}]),null);
});
test("moving a line stays inside the list",()=>{
  assert.deepEqual(moveCriterion(["a","b","c"],0,1),["b","a","c"]);
  assert.deepEqual(moveCriterion(["a","b","c"],0,-1),["a","b","c"]);
  assert.deepEqual(moveCriterion(["a","b","c"],2,1),["a","b","c"]);
});
