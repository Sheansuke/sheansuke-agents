// Run: node --experimental-strip-types --test modules/dashboard/ui/limits.test.ts modules/dashboard/ui/activity.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {remainingPercent,levelOf,durationLabel,resetTime,timeLeft,cardState,attentionRank,tightest,sortCards} from "./limits.ts";

test("remaining percent is clamped and unknown numbers stay unknown",()=>{
  assert.equal(remainingPercent({used_percent:31}),69);
  assert.equal(remainingPercent({used_percent:130}),0);
  assert.equal(remainingPercent({used_percent:-5}),100);
  assert.equal(remainingPercent({used_percent:Number.NaN}),null);
  assert.equal(remainingPercent({used_percent:undefined as unknown as number}),null);
});
test("levels use the same thresholds as the office batteries",()=>{
  assert.deepEqual([levelOf(5),levelOf(19.9),levelOf(20),levelOf(49),levelOf(50)],["critical","critical","low","low","ok"]);
});
test("durations and reset times read both provider formats",()=>{
  assert.deepEqual([durationLabel(300),durationLabel(10080),durationLabel(45),durationLabel(null),durationLabel(0)],["5h","7d","45m",null,null]);
  assert.equal(resetTime("1730947200"),1730947200000);
  assert.equal(resetTime("2026-12-04T12:00:00Z"),Date.parse("2026-12-04T12:00:00Z"));
  assert.equal(resetTime("soon"),null);
  assert.equal(resetTime(null),null);
});
test("time left is rounded up and absent once the reset passed",()=>{
  assert.deepEqual(timeLeft(61*60000,0),{days:0,hours:1,minutes:1});
  assert.deepEqual(timeLeft(26*3600000,0),{days:1,hours:2,minutes:0});
  assert.equal(timeLeft(1000,2000),null);
});
test("a card without a reading is loading or unavailable, never an empty percentage",()=>{
  const w=[{kind:"primary",used_percent:10,window_minutes:300,resets_at:null}];
  assert.equal(cardState(undefined),"loading");
  assert.equal(cardState({windows:[],loading:true,error:false,okAt:null}),"loading");
  assert.equal(cardState({windows:[],loading:false,error:true,okAt:null}),"unavailable");
  assert.equal(cardState({windows:[],loading:false,error:false,okAt:1}),"empty");
  assert.equal(cardState({windows:w,loading:false,error:true,okAt:1}),"ready","the last good reading is kept when a check fails");
  assert.equal(cardState({windows:w,loading:true,error:false,okAt:1}),"ready");
});
test("cards needing attention come first",()=>{
  const cards=[
    {id:"ok",rank:attentionRank("ready",80),remaining:80},
    {id:"none",rank:attentionRank("empty",null),remaining:null},
    {id:"low",rank:attentionRank("ready",30),remaining:30},
    {id:"down",rank:attentionRank("unavailable",null),remaining:null},
    {id:"critical",rank:attentionRank("ready",4),remaining:4},
    {id:"ollama",rank:attentionRank("local-on",null),remaining:null},
  ];
  assert.deepEqual(sortCards(cards).map(c=>c.id),["critical","low","down","ok","ollama","none"]);
  assert.equal(tightest([{kind:"a",used_percent:20,window_minutes:null,resets_at:null},{kind:"b",used_percent:90,window_minutes:null,resets_at:null}]),10);
  assert.equal(tightest([]),null);
});
