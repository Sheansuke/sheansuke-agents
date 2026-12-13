// Run: node --experimental-strip-types --test modules/ollama/ui/OllamaChoice.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {catalogKey} from "../../../web/types.ts";

test("a local-model agent uses the Ollama catalog, any other agent its provider's",()=>{
  assert.equal(catalogKey({provider:"claude",runtime:"ollama"}),"ollama");
  assert.equal(catalogKey({provider:"codex",runtime:"ollama"}),"ollama");
  assert.equal(catalogKey({provider:"claude",runtime:null}),"claude");
  assert.equal(catalogKey({provider:"antigravity"}),"antigravity");
});
