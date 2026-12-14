// Run: node --experimental-strip-types --test modules/agent-flow/ui/agentOrigin.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {originOf} from "./agentOrigin.ts";

test("an agent with a source is a copy of it",()=>{
  assert.deepEqual(originOf({copiesFrom:"ana"}),{kind:"copy",from:"ana"});
});
test("the first agent of an empty department has no source and is made from scratch",()=>{
  assert.deepEqual(originOf({copiesFrom:null}),{kind:"scratch"});
});
