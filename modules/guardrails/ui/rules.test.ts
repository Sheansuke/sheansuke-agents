import {test} from "node:test";
import assert from "node:assert/strict";
import {addRule,approxTokens,canAdd,cleanRule,editRule,flattenPaste,MAX_RULE_CHARS,MAX_RULES,moveRule,removeRule,ruleProblem,toggleRule,toInput,type RuleInput} from "./rules.ts";

const list=(...texts:string[]):RuleInput[]=>texts.map(text=>({text,enabled:true}));

test("a rule is one short line, like the engine requires",()=>{
  assert.equal(ruleProblem("always use typescript"),null);
  assert.equal(ruleProblem("   "),"empty");
  assert.equal(ruleProblem(""),"empty");
  assert.equal(ruleProblem("two\nlines"),"invalid");
  assert.equal(ruleProblem("a\u001b[31mred"),"invalid");
  assert.equal(ruleProblem("tab\tinside"),"invalid");
  assert.equal(ruleProblem("ñ".repeat(MAX_RULE_CHARS)),null,"characters, not bytes");
  assert.equal(ruleProblem("x".repeat(MAX_RULE_CHARS+1)),"tooLong");
  assert.equal(ruleProblem("😀".repeat(MAX_RULE_CHARS)),null,"an emoji counts as one character, as in the engine");
  assert.equal(ruleProblem("  padded  "),null,"surrounding blank space is cleaned, not rejected");
});

test("pasted text is flattened to one line",()=>{
  assert.equal(flattenPaste("a\r\nb\tc\n\nd"),"a b c d");
  assert.equal(ruleProblem(flattenPaste("never\ninstall packages")),null);
  assert.equal(cleanRule("  x "),"x");
});

test("reordering moves one rule and keeps the others in order",()=>{
  const rules=["a","b","c","d"];
  assert.deepEqual(moveRule(rules,2,0),["c","a","b","d"]);
  assert.deepEqual(moveRule(rules,0,1),["b","a","c","d"]);
  assert.deepEqual(moveRule(rules,3,99),rules,"clamped: already last");
  assert.deepEqual(moveRule(rules,0,-5),rules,"clamped: already first");
  assert.equal(moveRule(rules,9,0),rules,"unknown index changes nothing");
  assert.deepEqual(rules,["a","b","c","d"],"the original list is untouched");
});

test("add, edit, switch and delete produce new lists in order",()=>{
  let rules=list("one","two");
  rules=addRule(rules,"  three ");
  assert.deepEqual(rules.map(r=>r.text),["one","two","three"]);
  assert.equal(rules[2].enabled,true,"new rules start enabled");
  rules=editRule(rules,1,"  TWO ");
  assert.equal(rules[1].text,"TWO");
  rules=toggleRule(rules,0);
  assert.deepEqual(rules.map(r=>r.enabled),[false,true,true]);
  rules=removeRule(rules,1);
  assert.deepEqual(rules.map(r=>r.text),["one","three"]);
});

test("the list stops at the engine's limit",()=>{
  assert.equal(canAdd(Array(MAX_RULES-1).fill(0)),true);
  assert.equal(canAdd(Array(MAX_RULES).fill(0)),false);
});

test("saving sends only text and switch, in order",()=>{
  const stored=[{id:"x1",kind:"guidance" as const,text:"don't touch tests",enabled:true},{id:"x2",kind:"guidance" as const,text:"no packages",enabled:false}];
  assert.deepEqual(toInput(stored),[{text:"don't touch tests",enabled:true},{text:"no packages",enabled:false}]);
});

test("the token estimate is a rounded-up fourth of the characters",()=>{
  assert.equal(approxTokens(0),0);
  assert.equal(approxTokens(1),1);
  assert.equal(approxTokens(400),100);
});
