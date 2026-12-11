import assert from "node:assert/strict";
import {test} from "node:test";
import {CLOSE_VALUES,DEFAULT_CLOSE,parseClose,selectableClose} from "./closeSetting.ts";

test("every known value parses to itself",()=>{for(const v of CLOSE_VALUES)assert.equal(parseClose(v),v)});
test("unknown or missing values read as the default (smart), never as always",()=>{
  for(const v of [undefined,null,"","ALWAYS","x",3])assert.equal(parseClose(v),DEFAULT_CLOSE);
  assert.equal(DEFAULT_CLOSE,"smart");
});
test("without a tray only quitting on close is offered",()=>{
  assert.deepEqual(selectableClose(false),["quit"]);
  assert.deepEqual(selectableClose(true),CLOSE_VALUES);
});
