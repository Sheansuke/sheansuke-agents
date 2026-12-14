import {test} from "node:test";
import assert from "node:assert/strict";
import {applyFilters,facetOptions,summarize,NO_FILTERS} from "./activity.ts";
import type {ActivityRow} from "./types.ts";

const NOW=Date.parse("2026-12-10T12:00:00Z");
const row=(over:Partial<ActivityRow>):ActivityRow=>({source:"chat",at:"2026-12-10T10:00:00Z",departmentId:"d1",departmentName:"Dev",agentId:"a1",agentName:"Ana",provider:"claude",runtime:null,model:"sonnet",ok:true,elapsedMs:1,usage:null,...over});
const rows=[
  row({}),
  row({at:"2026-12-05T10:00:00Z",provider:"codex",model:"gpt",usage:{input:10,output:5,cacheRead:null,cacheWrite:null,derived:false}}),
  row({at:"2026-10-01T10:00:00Z",ok:false,source:"flow",agentId:"a2",agentName:"Beto",runtime:"ollama",model:"gemma4:e4b-ctx32k"}),
  row({model:null,departmentId:null,departmentName:null}),
];
test("periods cut by the run's own time",()=>{
  const at=(period:"24h"|"7d"|"30d"|"all")=>applyFilters(rows,{...NO_FILTERS,period},NOW).length;
  assert.deepEqual([at("24h"),at("7d"),at("30d"),at("all")],[2,3,3,4]);
});
test("facets group local models under Ollama and keep unknown values apart",()=>{
  assert.deepEqual(facetOptions(rows,"provider").map(o=>[o.value,o.count]),[["claude",2],["ollama",1],["codex",1]].sort((a,b)=>(b[1] as number)-(a[1] as number)||String(a[0]).localeCompare(String(b[0]))));
  assert.deepEqual(facetOptions(rows,"model").map(o=>o.value).sort(),["","gemma4:e4b","gpt","sonnet"]);
  assert.equal(applyFilters(rows,{...NO_FILTERS,period:"all",provider:"ollama"},NOW).length,1);
});
test("totals add only reported tokens and count failures",()=>{
  const t=summarize(rows);
  assert.deepEqual([t.requests,t.failed,t.withUsage,t.input,t.output],[4,1,1,10,5]);
  assert.deepEqual(summarize([]),{requests:0,failed:0,withUsage:0,withInput:0,withOutput:0,input:0,output:0,cacheRead:0,cacheWrite:0});
});
test("missing input and output counts remain distinguishable from zero",()=>{
  const t=summarize([row({usage:{input:null,output:0,cacheRead:null,cacheWrite:null,derived:false}})]);
  assert.equal(t.withInput,0);assert.equal(t.withOutput,1);assert.equal(t.output,0);
});
