// Run: node --experimental-strip-types --test modules/agent-flow/ui/turns.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {activeIds,activate,deactivate,toggle,moveTo,activateAllInSceneOrder,turnNumbers,orderLocked,sceneTurns,flowProgress,finalDelivery,summarize,rememberDismissed} from "./turns.ts";

const entry=(agentId:string,position:number|null)=>({agentId,name:agentId,provider:"codex",position});
const step=(position:number,agentId:string,status:string,result:string|null=null)=>({position,agentId,agentName:agentId,provider:"codex",status,result,error:null,snapshot:null,steering:"",attempts:status==="pending"?0:1,startedAt:null,finishedAt:null});
const flow=(status:string,steps:any[])=>({id:"f1",departmentId:"d",conversationId:"c",mode:"simulated",language:"es",request:"hola",references:[],status,error:null,revision:1,createdAt:"",updatedAt:"",steps}) as any;

test("active ids follow positions, inactive ones are left out",()=>{
  assert.deepEqual(activeIds([entry("c",2),entry("x",null),entry("a",1)] as any),["a","c"]);
});

test("activating appends in activation order and never twice",()=>{
  assert.deepEqual(activate(["a"],"b"),["a","b"]);
  assert.deepEqual(activate(["a","b"],"a"),["a","b"]);
});

test("deactivating renumbers the agents after it",()=>{
  const ids=deactivate(["a","b","c"],"a");
  assert.deepEqual(ids,["b","c"]);
  assert.deepEqual(turnNumbers(ids),{b:1,c:2});
  assert.deepEqual(toggle(ids,"a"),["b","c","a"]);
  assert.deepEqual(toggle(["b","c","a"],"c"),["b","a"]);
});

test("moving reorders and ignores out-of-range moves",()=>{
  assert.deepEqual(moveTo(["a","b","c"],0,2),["b","c","a"]);
  assert.deepEqual(moveTo(["a","b","c"],2,0),["c","a","b"]);
  assert.deepEqual(moveTo(["a","b","c"],1,1),["a","b","c"]);
  assert.deepEqual(moveTo(["a","b","c"],0,5),["a","b","c"]);
  assert.deepEqual(moveTo(["a","b","c"],-1,0),["a","b","c"]);
});

test("activate all keeps the current turns and adds the rest left to right",()=>{
  assert.deepEqual(activateAllInSceneOrder(["c"],["a","b","c","d"]),["c","a","b","d"]);
  assert.deepEqual(activateAllInSceneOrder([],["a","b"]),["a","b"]);
});

test("the order is locked only while a flow is unfinished",()=>{
  assert.equal(orderLocked(null),false);
  for(const s of ["running","failed","interrupted"])assert.equal(orderLocked(flow(s,[])),true,s);
  for(const s of ["done","stopped"])assert.equal(orderLocked(flow(s,[])),false,s);
});

test("without an unfinished flow the badges show the saved order; agents outside it have none",()=>{
  const turns=sceneTurns([entry("a",2),entry("b",1),entry("c",null)] as any,null,["a","b","c"]);
  assert.deepEqual(turns,{a:{position:2},b:{position:1},c:{position:null}});
  const done=sceneTurns([entry("a",1)] as any,flow("done",[step(1,"a","done","ok")]),["a","b"]);
  assert.deepEqual(done,{a:{position:1},b:{position:null}});
});

test("while a flow runs the badges follow its steps and states, not the saved order",()=>{
  const running=flow("running",[step(1,"b","done","r1"),step(2,"a","running"),step(3,"c","pending")]);
  const turns=sceneTurns([entry("a",1),entry("b",2),entry("c",null)] as any,running,["a","b","c","d"]);
  assert.deepEqual(turns,{a:{position:2,status:"running"},b:{position:1,status:"done"},c:{position:3,status:"pending"},d:{position:null}});
  const p=flowProgress(running);
  assert.equal(p.done,1);assert.equal(p.total,3);assert.equal(p.current?.agentId,"a");
  const failed=flow("failed",[step(1,"b","done","r1"),step(2,"a","failed"),step(3,"c","pending")]);
  assert.equal(sceneTurns([],failed,["a"]).a.status,"failed");
  assert.equal(flowProgress(failed).current?.status,"failed");
});

test("the final delivery is the last done step of a finished flow",()=>{
  assert.equal(finalDelivery(null),null);
  assert.equal(finalDelivery(flow("running",[step(1,"a","running")])),null);
  assert.equal(finalDelivery(flow("stopped",[step(1,"a","done","x")])),null);
  const d=finalDelivery(flow("done",[step(1,"a","done","one"),step(2,"b","done","two")]));
  assert.deepEqual(d,{flowId:"f1",agentId:"b",agentName:"b",position:2,result:"two"});
  const skipped=finalDelivery(flow("done",[step(1,"a","done","one"),step(2,"b","skipped")]));
  assert.equal(skipped?.agentId,"a");
});

test("summaries drop Markdown and cut on a word",()=>{
  assert.equal(summarize("## Título\n\n**Hecho**: ver [informe](x.md) y `#outputs/a.md`"),"Título Hecho: ver informe y #outputs/a.md");
  const long=summarize("palabra ".repeat(60),40);
  assert.ok(long.endsWith("…")&&long.length<=40,long);
  assert.equal(summarize("```js\ncode\n```\nfin"),"fin");
});

test("dismissed deliveries are remembered without duplicates and capped",()=>{
  assert.deepEqual(rememberDismissed(["a","b"],"a"),["b","a"]);
  assert.deepEqual(rememberDismissed(["a","b","c"],"d",3),["b","c","d"]);
});
