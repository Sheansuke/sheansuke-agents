// Run: node --experimental-strip-types --test modules/agent-flow/ui/turns.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {activeIds,activate,deactivate,toggle,moveTo,activateAllInSceneOrder,turnNumbers,orderLocked,sceneTurns,flowProgress,finalDelivery,finalDeliveries,summarize,rememberDismissed,stagesOf,chain,allAtOnce,activateStage,deactivateStage,joinStage,newStageAt,moveAgent,stageNumbers,stagesText,flowStages} from "./turns.ts";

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
  assert.deepEqual(turns,{a:{position:2,parallel:false},b:{position:1,parallel:false},c:{position:null,parallel:false}});
  const done=sceneTurns([entry("a",1)] as any,flow("done",[step(1,"a","done","ok")]),["a","b"]);
  assert.deepEqual(done,{a:{position:1,parallel:false},b:{position:null,parallel:false}});
});

test("while a flow runs the badges follow its steps and states, not the saved order",()=>{
  const running=flow("running",[step(1,"b","done","r1"),step(2,"a","running"),step(3,"c","pending")]);
  const turns=sceneTurns([entry("a",1),entry("b",2),entry("c",null)] as any,running,["a","b","c","d"]);
  assert.deepEqual(turns,{a:{position:2,status:"running",parallel:false},b:{position:1,status:"done",parallel:false},c:{position:3,status:"pending",parallel:false},d:{position:null}});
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

// Parallel stages
const staged=(agentId:string,position:number|null,stage:number|null)=>({agentId,name:agentId,provider:"codex",position,stage});
const stepIn=(position:number,stage:number,agentId:string,status:string,result:string|null=null)=>({...step(position,agentId,status,result),stage});

test("saved stages group agents with the same stage; older entries without a stage are each their own",()=>{
  assert.deepEqual(stagesOf([staged("c",3,2),staged("a",1,1),staged("b",2,2),staged("x",null,null)] as any),[["a"],["b","c"]]);
  assert.deepEqual(stagesOf([entry("b",2),entry("a",1)] as any),[["a"],["b"]]);
  assert.deepEqual(stageNumbers([["a"],["b","c"]]),{a:1,b:2,c:2});
});

test("chain and all-at-once shortcuts keep the current order",()=>{
  assert.deepEqual(chain([["a"],["b","c"]]),[["a"],["b"],["c"]]);
  assert.deepEqual(allAtOnce([["a"],["b","c"]]),[["a","b","c"]]);
  assert.deepEqual(allAtOnce([]),[]);
});

test("activating adds a new last stage; removing drops empty stages",()=>{
  assert.deepEqual(activateStage([["a","b"]],"c"),[["a","b"],["c"]]);
  assert.deepEqual(activateStage([["a","b"]],"a"),[["a","b"]]);
  assert.deepEqual(deactivateStage([["a"],["b"]],"a"),[["b"]]);
});

test("drag onto a stage joins it; onto a gap makes a stage of its own",()=>{
  assert.deepEqual(joinStage([["a"],["b"],["c"]],"c",0),[["a","c"],["b"]]);
  assert.deepEqual(joinStage([["a","c"],["b"]],"c",1),[["a"],["b","c"]]);
  assert.deepEqual(newStageAt([["a","b"],["c"]],"b",0),[["b"],["a"],["c"]]);
  assert.deepEqual(newStageAt([["a","b"],["c"]],"b",2),[["a"],["c"],["b"]]);
  assert.deepEqual(newStageAt([["a"],["c"]],"a",1),[["a"],["c"]],"alone, next to its own stage: nothing changes");
});

test("arrow keys walk through 'own stage' and 'together' slots",()=>{
  // Alone: joins the neighbour stage.
  assert.deepEqual(moveAgent([["a"],["b"]],"b",-1),[["a","b"]]);
  // Shared: leaves to a new stage on that side.
  assert.deepEqual(moveAgent([["a","b"]],"b",-1),[["b"],["a"]]);
  assert.deepEqual(moveAgent([["a","b"]],"a",1),[["b"],["a"]]);
  // Edges change nothing.
  assert.deepEqual(moveAgent([["a"],["b"]],"a",-1),[["a"],["b"]]);
  assert.deepEqual(moveAgent([["a"],["b"]],"b",1),[["a"],["b"]]);
});

test("a parallel flow shows the same badge number for its stage and every delivery of the last stage",()=>{
  const running=flow("running",[stepIn(1,1,"a","done","A"),stepIn(2,2,"b","running"),stepIn(3,2,"c","waitingApproval"),stepIn(4,3,"d","pending")]);
  const turns=sceneTurns([],running,["a","b","c","d"]);
  assert.deepEqual([turns.b.position,turns.c.position,turns.b.parallel,turns.a.parallel],[2,2,true,false]);
  const p=flowProgress(running);
  assert.deepEqual([p.working.map(s=>s.agentId),p.stage,p.stages],[["b","c"],2,3]);
  assert.deepEqual(flowStages(running).map(g=>g.map(s=>s.agentId)),[["a"],["b","c"],["d"]]);
  const done=flow("done",[stepIn(1,1,"a","done","A"),stepIn(2,2,"b","done","B"),stepIn(3,2,"c","skipped"),stepIn(4,2,"d","done","D")]);
  assert.deepEqual(finalDeliveries(done).map(d=>d.agentId),["b","d"]);
  assert.equal(finalDelivery(done)?.agentId,"b");
  assert.equal(stagesText([["a"],["b","c"]],id=>id.toUpperCase()),"A → B + C");
});

import {flowMode,canRestoreCustom} from "./turns.ts";
test("flow mode: chain, all at once, custom, none",()=>{
  assert.equal(flowMode([]),null);
  assert.equal(flowMode([["a"]]),null);
  assert.equal(flowMode([["a"],["b"],["c"]]),"chain");
  assert.equal(flowMode([["a","b","c"]]),"allAtOnce");
  assert.equal(flowMode([["a"],["b","c"]]),"custom");
  assert.equal(flowMode([["a"],[],["b"]]),"chain");
});
test("a custom layout is restorable only with the same active agents",()=>{
  const custom=[["a"],["b","c"]];
  assert.equal(canRestoreCustom(custom,[["a"],["b"],["c"]]),true);
  assert.equal(canRestoreCustom(custom,[["a","b","c"]]),true);
  assert.equal(canRestoreCustom(custom,custom),false);
  assert.equal(canRestoreCustom(custom,[["a"],["b"]]),false);
  assert.equal(canRestoreCustom(custom,[["a"],["b"],["d"]]),false);
  assert.equal(canRestoreCustom([["a"],["b"]],[["a","b"]]),false);
  assert.equal(canRestoreCustom(null,[["a","b"]]),false);
});
import {chainInSceneOrder} from "./turns.ts";
test("chain from all at once follows the scene, left to right",()=>{
  assert.deepEqual(chainInSceneOrder([["a","c","b"]],["a","b","c"]),[["a"],["b"],["c"]]);
  assert.deepEqual(chainInSceneOrder([["x","c","a"]],["a","c"]),[["a"],["c"],["x"]]);
});
