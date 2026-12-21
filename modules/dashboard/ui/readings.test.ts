import {test} from "node:test";
import assert from "node:assert/strict";
import {average,interventionGroups,read,spanText} from "./readings.ts";
import type {KindCounts,Outcomes} from "./types.ts";

const kinds=(over:Partial<KindCounts>={}):KindCounts=>({planApproval:0,commandApproval:0,deliveryAction:0,commandRejection:0,reviewRejection:0,steering:0,retry:0,skip:0,continue:0,stop:0,...over});
const outcomes=(over:Partial<Outcomes>={}):Outcomes=>({since:null,department:null,limit:5000,truncated:false,
  tasks:{started:3,withCriteria:2,withoutCriteria:1,accepted:1,awaiting:1,awaitingFinished:1,reopened:0,closed:3},
  acceptance:{elapsedSeconds:{n:1,min:60,median:60,p90:60,max:60},reviewLagSeconds:null,agentMs:null,excluded:{withoutCriteria:1,awaiting:1,inconsistentDates:0},acceptedBeforeFlowEnd:0,agentTimeMissing:0},
  firstReview:{accepted:1,first:1,afterRejection:0,afterRevalidation:0,experimental:true},
  attemptHistory:{expected:0,recorded:0,retries:0,tasksRetried:0,usage:[]},planApprovalWaitSeconds:null,fileApprovalWait:{tasks:0,ms:0},comparisons:{totalGroups:0,ungrouped:3,groups:[]},
  interventions:{since:null,closedTasks:3,counted:3,partialHistory:0,lostEvents:0,unverified:0,stillOpen:0,total:0,perTask:{mean:0,median:0,max:0,withNone:3},byKind:kinds(),excluded:{commandAutomatic:0,commandExpired:0,deliveryQuery:0,automaticNote:0},commandWait:{tasks:0,ms:0}},
  providers:[],multiProvider:0,departments:[],...over});

test("spans use the two largest whole units and a missing value is a dash",()=>{
  assert.equal(spanText(null),"—");assert.equal(spanText(undefined),"—");assert.equal(spanText(Number.NaN),"—");
  assert.equal(spanText(0),"<1 s");assert.equal(spanText(45),"45 s");assert.equal(spanText(59.6),"1 min");assert.equal(spanText(95),"1 min 35 s");
  assert.equal(spanText(12*60),"12 min");assert.equal(spanText(3600),"1 h");assert.equal(spanText(3*3600+20*60),"3 h 20 min");
  assert.equal(spanText(86400),"1 d");assert.equal(spanText(2*86400+4*3600+59*60),"2 d 4 h");assert.equal(spanText(-5),"<1 s");
});
test("interventions are grouped into approvals, rejections and corrections without losing any",()=>{
  const k=kinds({planApproval:1,commandApproval:2,deliveryAction:3,commandRejection:4,reviewRejection:5,steering:6,retry:7,skip:8,continue:9,stop:10});
  const g=interventionGroups(k);
  assert.deepEqual(g,{approvals:6,rejections:9,corrections:40});
  assert.equal(g.approvals+g.rejections+g.corrections,Object.values(k).reduce((a,b)=>a+b,0));
});
test("the reading lists every reason the numbers are a partial picture",()=>{
  const clean=read(outcomes({tasks:{started:2,withCriteria:2,withoutCriteria:0,accepted:2,awaiting:0,awaitingFinished:0,reopened:0,closed:2}}));
  assert.deepEqual(clean.caveats,[]);assert.equal(clean.hasTimes,true);assert.equal(clean.hasInterventions,true);
  const partial=read(outcomes({truncated:true,interventions:{...outcomes().interventions,partialHistory:2,counted:0,perTask:null},acceptance:{...outcomes().acceptance,agentTimeMissing:1,excluded:{withoutCriteria:1,awaiting:0,inconsistentDates:1}}}));
  assert.deepEqual(partial.caveats,["truncated","unverifiable","partialHistory","agentTime","inconsistent"]);
  const unknown=read(outcomes({interventions:{...outcomes().interventions,partialHistory:3,unverified:3,counted:0,perTask:null}}));
  assert.deepEqual(unknown.caveats,["unverifiable","unverified"],"unreadable marks are reported as such, not as old history");
  const lost=read(outcomes({interventions:{...outcomes().interventions,partialHistory:1,lostEvents:1,counted:2}}));
  assert.deepEqual(lost.caveats,["unverifiable","lostEvents"],"a task partial only because a write failed is not described as older than the journal");
  assert.equal(partial.hasInterventions,false,"no complete history means no average, not an average of zero");
  assert.equal(read(outcomes({tasks:{...outcomes().tasks,started:0}})).empty,true);
  assert.equal(read(outcomes({acceptance:{...outcomes().acceptance,elapsedSeconds:null}})).hasTimes,false);
});
test("averages show one decimal at most",()=>{assert.equal(average(1.5,"en"),"1.5");assert.equal(average(2,"en"),"2");assert.equal(average(0.34,"en"),"0.3")});
