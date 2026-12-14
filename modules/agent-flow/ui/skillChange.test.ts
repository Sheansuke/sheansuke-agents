// Run: node --experimental-strip-types --test modules/agent-flow/ui/skillChange.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {applyCheck,confirmedToSend,diffCounts,foldDiff,isSkillKind,type DiffLine} from "./skillChange.ts";

const same=(t:string):DiffLine=>({op:"same",text:t});
test("a diff counts added and removed lines and folds long unchanged runs",()=>{
  const diff:DiffLine[]=[same("1"),same("2"),same("3"),same("4"),same("5"),{op:"del",text:"6"},{op:"add",text:"six"},same("7"),same("8"),same("9"),same("10")];
  assert.deepEqual(diffCounts(diff),{added:1,removed:1});
  const shown=foldDiff(diff);
  assert.deepEqual(shown[0],{op:"skip",count:3});
  assert.deepEqual(shown.slice(1,7).map(l=>"text" in l?l.text:"…"),["4","5","6","six","7","8"]);
  assert.deepEqual(shown[7],{op:"skip",count:2});
  assert.deepEqual(foldDiff([same("a")]),[{op:"skip",count:1}]);
});
test("flagged rows need a second confirmation and problems block Apply",()=>{
  const changes=[{id:"a",flags:["url"],problems:[]},{id:"b",flags:[],problems:[]},{id:"c",problems:["secretInText"]}];
  assert.deepEqual(applyCheck(changes,new Set(["a","b"]),new Set()),{blocked:false,unconfirmed:["a"]});
  assert.deepEqual(applyCheck(changes,new Set(["a","b"]),new Set(["a"])),{blocked:false,unconfirmed:[]});
  assert.equal(applyCheck(changes,new Set(["c"]),new Set()).blocked,true);
  assert.equal(applyCheck(changes,new Set(["b"]),new Set()).blocked,false,"an unticked problem row does not block");
  assert.deepEqual(confirmedToSend(changes,new Set(["b"]),new Set(["a","b"])),[],"an unticked or unflagged row is never sent as confirmed");
  assert.deepEqual(confirmedToSend(changes,new Set(["a"]),new Set(["a"])),["a"]);
});
test("only the two Skill kinds use the Skill view",()=>{
  assert.ok(isSkillKind("skill.create")&&isSkillKind("skill.edit"));
  assert.ok(!isSkillKind("agent.create")&&!isSkillKind("flow.layout"));
});
