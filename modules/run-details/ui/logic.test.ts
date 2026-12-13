import {test} from "node:test";
import assert from "node:assert/strict";
import {elapsed,modelShown,skillCounts,tokens,usageSource} from "./logic.ts";
import type {RunRecord} from "./types.ts";

const run=(over:Partial<RunRecord>={}):RunRecord=>({provider:"claude",requestedModel:null,requestedEffort:null,reportedModel:null,elapsedMs:0,ok:true,usage:null,instructionsChars:0,skillsBudget:16000,skills:[],guardrailsDepartment:0,guardrailsAgent:0,guardrailsChars:0,...over});

test("missing token counts stay missing, never zero",()=>{
  assert.equal(tokens(null),null);
  assert.equal(tokens(undefined),null);
  assert.equal(tokens(-1),null);
  assert.equal(tokens(0),"0");
  assert.equal(tokens(2104),"2,104");
  assert.equal(tokens(12_345),"12.3k");
  assert.equal(tokens(130_000),"130k");
  assert.equal(tokens(1_250_000),"1.3M");
});

test("time reads naturally",()=>{
  assert.equal(elapsed(850),"850 ms");
  assert.equal(elapsed(4200),"4.2 s");
  assert.equal(elapsed(42_000),"42 s");
  assert.equal(elapsed(125_000),"2 min 5 s");
});

test("the model shown says where it comes from",()=>{
  assert.deepEqual(modelShown(run({reportedModel:"claude-x",requestedModel:"sonnet"})),{model:"claude-x",source:"reported"});
  assert.deepEqual(modelShown(run({requestedModel:"sonnet"})),{model:"sonnet",source:"requested"});
  assert.deepEqual(modelShown(run()),{model:null,source:"none"});
});

test("usage source: reported, derived or none",()=>{
  const usage={input:1,output:2,cacheRead:null,cacheWrite:null,derived:false,inputCounts:null};
  assert.equal(usageSource(run({usage})),"reported");
  assert.equal(usageSource(run({usage:{...usage,derived:true}})),"derived");
  assert.equal(usageSource(run()),"none");
});

test("skills are counted per delivery, in a fixed order",()=>{
  const skills=[{name:"a",origin:"agent",delivery:"omitted"},{name:"b",origin:"agent",delivery:"full"},{name:"c",origin:"department",delivery:"full"}] as RunRecord["skills"];
  assert.deepEqual(skillCounts(skills),[{delivery:"full",count:2},{delivery:"omitted",count:1}]);
  assert.deepEqual(skillCounts([]),[]);
});

import {providerName,platformName} from "./logic.ts";
test("a run on a local model reads Ollama with the platform aside, and its model without the 32k copy suffix",()=>{
  assert.equal(providerName("claude","ollama"),"Ollama");
  assert.equal(providerName("claude"),"Claude");
  assert.equal(platformName("claude","ollama"),"Claude Code");
  assert.equal(platformName("claude",null),null);
  assert.deepEqual(modelShown(run({runtime:"ollama",reportedModel:"gemma4:e4b-ctx32k"})),{model:"gemma4:e4b",source:"reported"});
  assert.deepEqual(modelShown(run({requestedModel:"gemma4:e4b-ctx32k"})),{model:"gemma4:e4b",source:"requested"});
});
