import {test} from "node:test";
import assert from "node:assert/strict";
import {buildEntries,initials,previewText,relativeTime} from "./conversationList.ts";

const chat=(id:string,agent:string|null,title:string,last_at:string,preview:string|null=null)=>({id,kind:agent?"private":"general",agent_id:agent,title,last_at,preview,created_at:last_at}) as never;
const label=(c:string)=>c==="general"?"General chat":`@- ${c}`;

test("general stays first and agents follow by latest activity; chats inside are newest first",()=>{
  const list=[chat("g","","General","2020-01-01 00:00:00"),chat("a1","a","Principal","2020-01-02 00:00:00"),chat("a2","a","Otro","2020-01-05 00:00:00"),chat("b1","b","Principal","2020-01-03 00:00:00")];
  list[0].agent_id=null;
  const entries=buildEntries(["general","a","b"] as never,list,label,"");
  assert.deepEqual(entries.map(e=>e.category),["general","a","b"]);
  assert.deepEqual(entries[1].chats.map(c=>c.id),["a2","a1"]);
  assert.deepEqual(buildEntries(["general","a","b"] as never,[...list].reverse(),label,"").map(e=>e.category),["general","a","b"]);
});
test("an agent with no chat still has an entry; a search drops entries without matches",()=>{
  const list=[chat("a1","a","Principal","2020-01-02 00:00:00","fixed the jump bug")];
  assert.equal(buildEntries(["a","b"] as never,list,label,"").length,2);
  assert.deepEqual(buildEntries(["a","b"] as never,list,label,"JUMP").map(e=>e.category),["a"]);
  assert.deepEqual(buildEntries(["a","b"] as never,list,label,"@- b").map(e=>e.category),["b"],"matching the agent name keeps all of its chats");
  assert.equal(buildEntries(["a"] as never,list,label,"zzz").length,0);
});
test("search ignores accents and case",()=>{
  const list=[chat("a1","a","Reunión","2020-01-02 00:00:00")];
  assert.equal(buildEntries(["a"] as never,list,label,"reunion").length,1);
});
test("relative time",()=>{
  const now=Date.parse("2020-01-10T12:00:00Z");
  assert.equal(relativeTime("2020-01-10 11:59:40",now,"en"),"now");
  assert.equal(relativeTime("2020-01-10 11:48:00",now,"en"),"12m");
  assert.equal(relativeTime("2020-01-10 09:00:00",now,"en"),"3h");
  assert.equal(relativeTime("2020-01-07 09:00:00",now,"en"),"Tue");
  assert.equal(relativeTime("2020-01-10 11:59:40",now,"es"),"ahora");
  assert.equal(relativeTime("garbage",now,"en"),"");
});
test("preview is one clean line",()=>{
  assert.equal(previewText("## Title\n\n**bold** and `code` [link](http://x)\n```js\nhidden\n```"),"Title bold and code link");
  assert.equal(previewText(null),"");
});
test("initials",()=>{
  assert.equal(initials("@- artista 2d"),"A2");
  assert.equal(initials("tester"),"TE");
});
