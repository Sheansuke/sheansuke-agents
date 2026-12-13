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

import {pickOllamaModel,nextOllamaModel,newAgentDraft,canCreateLocal} from "./model.ts";

test("the starting model is the last used one if still installed, else the first that can chat",()=>{
  assert.equal(pickOllamaModel(["a:1","b:2"],"b:2"),"b:2");
  assert.equal(pickOllamaModel(["a:1","b:2"],"gone:9"),"a:1","a remembered model that was removed is not offered");
  assert.equal(pickOllamaModel(["nomic-embed-text:latest","qwen3:8b"],null),"qwen3:8b","embedding models cannot chat");
  assert.equal(pickOllamaModel(["nomic-embed-text:latest"],null),"nomic-embed-text:latest","but are better than nothing");
  assert.equal(pickOllamaModel([],"a:1"),"","nothing installed: no model");
});

test("the shown model is kept while installed and replaced when the list changes",()=>{
  assert.equal(nextOllamaModel("b:2",["a:1","b:2"],"a:1"),"b:2");
  assert.equal(nextOllamaModel("b:2",["a:1"],null),"a:1");
  assert.equal(nextOllamaModel("b:2",[],null),"");
  assert.equal(nextOllamaModel("",["a:1"],"a:1"),"a:1");
});

test("a local agent is created with the ollama runtime, its platform as provider and its model; others stay plain",()=>{
  // Regression: the scene's form dropped the runtime and created a plain Claude agent (needed Claude enabled, showed Claude models).
  assert.deepEqual(newAgentDraft({local:true,ollamaEnabled:true,provider:"codex",platform:"claude",model:"gemma4:e4b"}),{provider:"claude",runtime:"ollama",model:"gemma4:e4b"});
  assert.deepEqual(newAgentDraft({local:false,ollamaEnabled:true,provider:"codex",platform:"claude",model:"gemma4:e4b"}),{provider:"codex"});
  assert.deepEqual(newAgentDraft({local:true,ollamaEnabled:false,provider:"codex",platform:"claude",model:"x"}),{provider:"codex"},"Ollama switched off in Settings");
});

test("Create waits for a model only when the agent is local",()=>{
  assert.equal(canCreateLocal({local:true,ollamaEnabled:true,model:""}),false);
  assert.equal(canCreateLocal({local:true,ollamaEnabled:true,model:"a:1"}),true);
  assert.equal(canCreateLocal({local:false,ollamaEnabled:true,model:""}),true);
  assert.equal(canCreateLocal({local:true,ollamaEnabled:false,model:""}),true);
});

import {providerLabel,providerKey,viaPlatform,modelDisplay} from "../../../web/types.ts";

test("a local-model agent is labelled Ollama, with its platform as secondary text, and keeps its own style key",()=>{
  const local={provider:"claude",runtime:"ollama"};
  assert.equal(providerLabel(local),"Ollama");
  assert.equal(providerKey(local),"ollama");
  assert.equal(viaPlatform(local,"en"),"via Claude Code");
  assert.equal(viaPlatform({provider:"codex",runtime:"ollama"},"es"),"vía Codex CLI");
  assert.equal(providerLabel({provider:"claude"}),"Claude");
  assert.equal(providerKey({provider:"codex",runtime:null}),"codex");
  assert.equal(viaPlatform({provider:"claude"},"en"),null);
});

test("the app's 32k copy is shown under the model the user picked",()=>{
  assert.equal(modelDisplay("gemma4:e4b-ctx32k"),"gemma4:e4b");
  assert.equal(modelDisplay("gemma4:e4b"),"gemma4:e4b");
  assert.equal(modelDisplay(null),null);
  assert.equal(modelDisplay(undefined),undefined);
});
