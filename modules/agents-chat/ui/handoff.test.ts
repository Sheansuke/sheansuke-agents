import {test} from "node:test";
import assert from "node:assert/strict";
import {splitHandoff} from "./handoff.ts";

test("the final HANDOFF section is split off",()=>{
  assert.deepEqual(splitHandoff("# Guion\nescena 1\n\nHANDOFF:\nPara el animador 2d (Codex): anima la escena 1.\n"),{body:"# Guion\nescena 1",handoff:"Para el animador 2d (Codex): anima la escena 1."});
  assert.deepEqual(splitHandoff("result\r\n\r\n**HANDOFF:** For beto: use blue.\r\nAnd red."),{body:"result",handoff:"For beto: use blue.\nAnd red."});
  assert.equal(splitHandoff("r\n## Handoff:\n- a\n- b").handoff,"- a\n- b");
});
test("no marker, an empty section, a reply that is only a handoff, or a marker inside code: nothing is folded",()=>{
  for(const text of ["just a result","result\nHANDOFF:\n   ","HANDOFF:\nonly instructions","r\n```\nHANDOFF:\nx\n```\nend","the handoff: was fine"]){
    assert.deepEqual(splitHandoff(text),{body:text,handoff:null},text);
  }
});
test("the last marker wins",()=>{
  assert.equal(splitHandoff("a\nHANDOFF:\nold\nmore\nHANDOFF:\nnew").handoff,"new");
});
