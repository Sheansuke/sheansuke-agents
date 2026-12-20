import test from "node:test";
import assert from "node:assert/strict";
import {TASK_TABS,tabAfterKey} from "./taskTabNavigation.ts";

test("arrow keys move between tabs and wrap at both ends",()=>{
  assert.equal(tabAfterKey(TASK_TABS,"summary","ArrowRight"),"changes");
  assert.equal(tabAfterKey(TASK_TABS,"execution","ArrowRight"),"summary");
  assert.equal(tabAfterKey(TASK_TABS,"summary","ArrowLeft"),"execution");
  assert.equal(tabAfterKey(TASK_TABS,"impact","ArrowLeft"),"changes");
});

test("Home and End jump to the first and last tab",()=>{
  assert.equal(tabAfterKey(TASK_TABS,"impact","Home"),"summary");
  assert.equal(tabAfterKey(TASK_TABS,"impact","End"),"execution");
});

test("other keys, unknown tabs and an empty list do nothing",()=>{
  assert.equal(tabAfterKey(TASK_TABS,"summary","Enter"),null);
  assert.equal(tabAfterKey(TASK_TABS,"summary","a"),null);
  assert.equal(tabAfterKey(["a","b"],"zzz","ArrowRight"),null);
  assert.equal(tabAfterKey([],"a","ArrowRight"),null);
});

test("Delivery and Acceptance sit between Impact and Execution",()=>{
  assert.deepEqual([...TASK_TABS],["summary","changes","impact","delivery","acceptance","execution"]);
  assert.equal(tabAfterKey(TASK_TABS,"impact","ArrowRight"),"delivery");
  assert.equal(tabAfterKey(TASK_TABS.filter(tab=>tab!=="delivery"),"impact","ArrowRight"),"acceptance");
  assert.equal(tabAfterKey(TASK_TABS,"execution","ArrowLeft"),"acceptance");
});
