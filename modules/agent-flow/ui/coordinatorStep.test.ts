// Run: node --experimental-strip-types --test modules/agent-flow/ui/coordinatorStep.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {coordinatorStepText,coordinatorWorkingText,elapsedText} from "./coordinatorStep.ts";

test("every step the engine reports has words in both languages, and an unknown one falls back to thinking",()=>{
  for(const language of ["es","en"] as const){
    const seen=new Set<string>();
    for(const kind of ["team","files","plan","config","agent","skill","instructions"] as const){
      const text=coordinatorStepText({kind,detail:null},language);
      assert.ok(text.endsWith("…"),text);assert.ok(!seen.has(text),text);seen.add(text);
    }
    assert.equal(coordinatorStepText(null,language),coordinatorStepText({kind:"thinking",detail:null},language));
    assert.equal(coordinatorStepText({kind:"somethingNew" as never,detail:"x"},language),coordinatorStepText(null,language));
  }
  assert.equal(coordinatorStepText(null,"es"),"pensando…");
  assert.equal(coordinatorStepText({kind:"config",detail:null},"en"),"preparing the configuration proposal…");
});

test("a step names the Skill or agent it reads when the engine sends it",()=>{
  assert.equal(coordinatorStepText({kind:"skill",detail:"game-review"},"es"),"leyendo la Skill «game-review»…");
  assert.equal(coordinatorStepText({kind:"skill",detail:"game-review"},"en"),"reading the Skill “game-review”…");
  assert.equal(coordinatorStepText({kind:"instructions",detail:"Ana"},"es"),"leyendo las instrucciones de Ana…");
  assert.equal(coordinatorStepText({kind:"agent",detail:"  "},"en"),"looking at an agent…");
  assert.equal(coordinatorWorkingText("Coord","es"),"Coord está trabajando");
});

test("the elapsed time reads as minutes and seconds",()=>{
  assert.equal(elapsedText(0),"0:00");
  assert.equal(elapsedText(42),"0:42");
  assert.equal(elapsedText(725.9),"12:05");
  assert.equal(elapsedText(null),"");
  assert.equal(elapsedText(-1),"");
});
