import test from "node:test";
import assert from "node:assert/strict";
import {charsInfo,isInstructionsKind} from "./instructionsChange.ts";
import {applyCheck,confirmedToSend} from "./skillChange.ts";
import {compositionOf} from "./batchTicks.ts";

test("only agent.instructions is an instructions change",()=>{
  assert.equal(isInstructionsKind("agent.instructions"),true);
  for(const k of ["agent.settings","agent.create","skill.edit"])assert.equal(isInstructionsKind(k),false);
});

test("the counter says when the text is close to the limit",()=>{
  assert.deepEqual(charsInfo({chars:100,limit:8000}),{chars:100,limit:8000,near:false});
  assert.equal(charsInfo({chars:7200,limit:8000})?.near,true);
  assert.equal(charsInfo({}),null);
});

test("a flagged instructions row needs its second tick and a secret blocks Apply",()=>{
  const rows=[{id:"i",flags:["url"],problems:[]},{id:"s",flags:[],problems:["secretInText"]}];
  const ticked=new Set(["i"]);
  assert.deepEqual(applyCheck(rows,ticked,new Set()),{blocked:false,unconfirmed:["i"]});
  assert.deepEqual(applyCheck(rows,ticked,new Set(["i"])),{blocked:false,unconfirmed:[]});
  assert.deepEqual(confirmedToSend(rows,ticked,new Set(["i"])),["i"]);
  assert.equal(applyCheck(rows,new Set(["i","s"]),new Set(["i"])).blocked,true);
});

test("the card counts instructions changes on their own",()=>{
  assert.deepEqual(compositionOf([{kind:"agent.instructions"},{kind:"agent.settings"}]),{agents:0,flow:0,skills:0,settings:1,instructions:1,other:0});
});
