import {test} from "node:test";
import assert from "node:assert/strict";
import {DEFAULT_POLICY,countPolicyText,draftFor,overLimit,samePolicy,type PolicyState} from "./coordinatorPolicy.ts";

const state=(over:Partial<PolicyState>={}):PolicyState=>({effective:DEFAULT_POLICY,source:"default",global:null,department:null,hasPrevious:{department:false,global:false},limits:{customChars:2000,maxQuestions:3},...over});

test("a scope opens on its own policy, else on what applies now",()=>{
  const global={...DEFAULT_POLICY,team:"whole_team" as const};
  const own={...DEFAULT_POLICY,askMode:"plan_first" as const};
  assert.deepEqual(draftFor("global",state()),DEFAULT_POLICY);
  assert.deepEqual(draftFor("department",state({effective:global,source:"global",global})),global,"a department without its own starts from the global one");
  assert.deepEqual(draftFor("department",state({department:own,global})),own);
  assert.deepEqual(draftFor("global",state({global})),global);
});

test("trailing blank space and line ends do not count as changes",()=>{
  assert.ok(samePolicy({...DEFAULT_POLICY,customRules:"a\nb"},{...DEFAULT_POLICY,customRules:"  a\r\nb\n"}));
  assert.ok(!samePolicy(DEFAULT_POLICY,{...DEFAULT_POLICY,maxQuestions:2}));
  assert.ok(!samePolicy(DEFAULT_POLICY,{...DEFAULT_POLICY,parallelHints:true}));
});

test("an emoji counts once and a moved long text stays valid only while unchanged",()=>{
  assert.equal(countPolicyText(" 😀😀 "),2);
  const long={...DEFAULT_POLICY,customRules:"x".repeat(3000),legacy:true};
  assert.ok(!overLimit(long,long,2000),"the migrated text may stay");
  assert.ok(overLimit({...long,customRules:"x".repeat(3001)},long,2000),"but not be edited and stay long");
  assert.ok(overLimit({...DEFAULT_POLICY,customRules:"x".repeat(2001)},DEFAULT_POLICY,2000));
  assert.ok(!overLimit({...DEFAULT_POLICY,customRules:"x".repeat(2000)},null,2000));
});
