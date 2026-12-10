import {test} from "node:test";
import assert from "node:assert/strict";
import {mergeNewest,prependOlder,oldestSeq,fetchWholeChat,type PagedMessage} from "./messagePages.ts";

type M=PagedMessage&{n?:string};
const m=(thread:string,seq:number|undefined,text:string,extra:Partial<M>={}):M=>({thread,role:"assistant",text,seq,...extra});
const range=(thread:string,from:number,to:number)=>Array.from({length:to-from+1},(_,i)=>m(thread,from+i,`t${from+i}`));
const texts=(list:M[],thread:string)=>list.filter(x=>x.thread===thread).map(x=>x.text);

test("a poll keeps older pages, other chats and the usage of replies shown in this session",()=>{
  const current:M[]=[...range("a",1,5),m("b",100,"other"),m("a",6,"t6",{usage:{input_tokens:3},elapsedMs:900}),m("a",undefined,"t6b")];
  const page={messages:[m("a",6,"t6"),m("a",7,"t7"),m("a",8,"t8")],hasMore:true};
  const out=mergeNewest(current,"a",page,true);
  assert.deepEqual(texts(out.messages,"a"),["t1","t2","t3","t4","t5","t6","t7","t8"]);
  assert.deepEqual(texts(out.messages,"b"),["other"]);
  assert.deepEqual(out.messages.find(x=>x.text==="t6")?.usage,{input_tokens:3});
  assert.equal(out.added,2,"t7 and t8 are new; t6 was already loaded");
  assert.equal(out.hasMore,true);
});
test("a local message that the engine saved is matched by role and text and not counted as new",()=>{
  const current:M[]=[m("a",undefined,"hello",{role:"user",usage:undefined})];
  const out=mergeNewest(current,"a",{messages:[m("a",9,"hello",{role:"user"})],hasMore:false},undefined);
  assert.equal(out.added,0);
  assert.equal(out.messages[0].seq,9);
  assert.equal(out.hasMore,false);
});
test("a message the engine no longer has disappears, an older one outside the page stays",()=>{
  const current=range("a",1,6);
  const out=mergeNewest(current,"a",{messages:[m("a",4,"t4"),m("a",6,"t6")],hasMore:true},true);
  assert.deepEqual(texts(out.messages,"a"),["t1","t2","t3","t4","t6"]);
  const whole=mergeNewest(current,"a",{messages:[m("a",6,"t6")],hasMore:false},undefined);
  assert.deepEqual(texts(whole.messages,"a"),["t6"],"the whole chat is in the page, so only it is left");
});
test("if the page does not reach the loaded range the older part is dropped instead of leaving a hole",()=>{
  const out=mergeNewest(range("a",1,5),"a",{messages:range("a",200,249),hasMore:true},false);
  assert.equal(out.messages.length,50);
  assert.equal(oldestSeq(out.messages,"a"),200);
  assert.equal(out.hasMore,true,"older messages can be loaded again from the cursor");
});
test("the first load takes the page and its has-more flag",()=>{
  const out=mergeNewest([],"a",{messages:range("a",51,100),hasMore:true},undefined);
  assert.equal(out.messages.length,50);assert.equal(out.hasMore,true);assert.equal(out.added,50);
  assert.equal(mergeNewest([],"a",{messages:[],hasMore:false},undefined).messages.length,0);
});
test("an older page goes in front of its chat, without repeats, leaving other chats alone",()=>{
  const current:M[]=[m("b",100,"other"),...range("a",51,60)];
  const out=prependOlder(current,"a",{messages:range("a",41,51),hasMore:true});
  assert.equal(out.added,10,"seq 51 was already loaded");
  assert.deepEqual(texts(out.messages,"a"),Array.from({length:20},(_,i)=>`t${41+i}`));
  assert.deepEqual(texts(out.messages,"b"),["other"]);
  assert.equal(prependOlder(out.messages,"a",{messages:[],hasMore:false}).messages,out.messages);
  assert.equal(oldestSeq(out.messages,"a"),41);
  assert.equal(oldestSeq(out.messages,"zzz"),undefined);
});
test("the whole chat is read page by page, oldest first",async()=>{
  const all=Array.from({length:1203},(_,i)=>m("a",i+1,`t${i+1}`));
  const calls:Array<[number|undefined,number]>=[];
  const fetchPage=async(before:number|undefined,limit:number)=>{
    calls.push([before,limit]);
    const upto=all.filter(x=>before===undefined||x.seq!<before);
    return {messages:upto.slice(-limit),hasMore:upto.length>limit};
  };
  const out=await fetchWholeChat(fetchPage);
  assert.equal(out.length,1203);
  assert.deepEqual(out.map(x=>x.seq),all.map(x=>x.seq));
  assert.equal(calls.length,3);
});
test("a cursor that does not move is an error, not an endless loop",async()=>{
  await assert.rejects(fetchWholeChat(async()=>({messages:[m("a",5,"x")],hasMore:true})),/history.cursor/);
});
test("run details: the engine's stored copy wins, the one received in this session is kept until then",()=>{
  const current:M[]=[m("a",undefined,"reply",{run:{elapsedMs:1}}),m("a",undefined,"other",{run:{elapsedMs:2}})];
  const out=mergeNewest(current,"a",{messages:[m("a",1,"reply"),m("a",2,"other",{run:{elapsedMs:20}})],hasMore:false},false);
  assert.deepEqual(out.messages.map(x=>x.run),[{elapsedMs:1},{elapsedMs:20}]);
  const plain=mergeNewest([m("a",3,"x")],"a",{messages:[m("a",3,"x")],hasMore:false},false);
  assert.equal("run" in plain.messages[0],false,"no run details: no field");
});
