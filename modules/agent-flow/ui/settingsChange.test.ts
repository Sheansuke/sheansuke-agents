// Run: node --experimental-strip-types --test modules/agent-flow/ui/settingsChange.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {fieldRows,isSeriousRisk,isSettingsKind} from "./settingsChange.ts";

test("a settings change lists every field from and to, marking only what changes",()=>{
  const rows=fieldRows({from:{provider:"claude",model:"m1",effort:"high"},to:{provider:"claude",model:"m1",effort:"medium"}});
  assert.deepEqual(rows.map(r=>[r.field,r.from,r.to,r.changed]),[["provider","claude","claude",false],["model","m1","m1",false],["effort","high","medium",true]]);
  assert.deepEqual(fieldRows({to:{provider:"codex",model:null,effort:null}}),[],"an agent that is gone shows no rows");
  const switched=fieldRows({from:{provider:"claude",model:"m1",effort:"high"},to:{provider:"codex",model:null,effort:null}});
  assert.equal(switched.filter(r=>r.changed).length,3,"a new provider resets the model and the level");
});
test("only the settings kind is recognised and only switch and empty quota are serious",()=>{
  assert.equal(isSettingsKind("agent.settings"),true);
  assert.equal(isSettingsKind("agent.create"),false);
  assert.deepEqual((["newSession","providerSwitch","effortUp","quotaLow","quotaExhausted"] as const).filter(isSeriousRisk),["providerSwitch","quotaExhausted"]);
});
