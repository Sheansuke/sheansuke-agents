import test from "node:test";
import assert from "node:assert/strict";
import {pickActive,queueSummary,quickInfoFits,responsibleAgents,stagePosition,stepProgress} from "./quickInfoView.ts";
import type {QueueEntry,QueueView} from "./backlogApi.ts";
import type {TaskItem} from "./types.ts";

const task=(over:Partial<TaskItem>={}):TaskItem=>({id:"t1",source:"plan",departmentId:"d",title:"Build it",mode:"simulated",direct:false,status:"running",pause:null,reason:"running",actions:[],attention:false,detail:null,planId:"t1",planStatus:"approved",flowId:"f1",flowStatus:"running",stepsTotal:4,stepsDone:1,subtasksTotal:0,subtasksDone:0,subtasksFailed:0,stages:3,currentStage:2,working:["Ana"],paused:[],waiting:[],alsoRunningIn:[],createdAt:"",updatedAt:"",finishedAt:null,...over});
const entry=(over:Partial<QueueEntry>={}):QueueEntry=>({id:"q1",backlogId:"b1",state:"active",stage:"planning",position:0,title:"Queued title",criteriaCount:0,mode:"simulated",language:"en",origin:"app",tokenName:null,contentRevision:1,currentRevision:1,changed:false,reason:null,taskId:null,planId:null,flowId:null,createdAt:"",updatedAt:"",finishedAt:null,...over});
const queue=(over:Partial<QueueView>={}):QueueView=>({departmentId:"d",paused:false,pauseReason:null,policy:"finish",running:null,pending:[],recent:[],events:[],counts:{pending:0,running:0},planning:false,...over});

test("nothing running and no queue entry means no active task",()=>{
  assert.equal(pickActive([],null),null);
  assert.equal(pickActive([task({status:"done"}),task({id:"t2",status:"pending"})],queue()),null);
});
test("the task the queue runs wins over another running one",()=>{
  const other=task({id:"t9",planId:"t9",flowId:"f9"});
  const mine=task({id:"t2",planId:"p2",flowId:"f2"});
  const picked=pickActive([other,mine],queue({running:entry({planId:"p2"})}));
  assert.deepEqual(picked?.kind==="task"&&picked.task.id,"t2");
  assert.equal(picked?.kind==="task"&&picked.title,"Queued title","the queue's own title, not the task's [queue …] label");
});
test("a running task comes before one paused for the person, and a paused one still counts",()=>{
  const paused=task({id:"p",status:"paused",pause:"approval"});
  assert.equal((pickActive([paused,task({id:"r"})],null) as {task:TaskItem}).task.id,"r");
  assert.equal((pickActive([paused],null) as {task:TaskItem}).task.id,"p");
});
test("a queue entry without a task yet is shown by its stage only",()=>{
  const picked=pickActive([],queue({running:entry()}));
  assert.equal(picked?.kind,"entry");
});
test("progress is only the engine's steps and is absent without steps",()=>{
  assert.deepEqual(stepProgress({stepsDone:1,stepsTotal:4}),{done:1,total:4});
  assert.equal(stepProgress({stepsDone:0,stepsTotal:0}),null);
  assert.deepEqual(stepProgress({stepsDone:9,stepsTotal:4}),{done:4,total:4});
});
test("the stage is shown only for several real stages",()=>{
  assert.deepEqual(stagePosition({stages:3,currentStage:2}),{current:2,total:3});
  assert.equal(stagePosition({stages:1,currentStage:1}),null);
  assert.equal(stagePosition({stages:3,currentStage:null}),null);
});
test("the responsible agent is who works, else who waits, else whose step paused",()=>{
  assert.deepEqual(responsibleAgents(task({working:["Ana","Ana","Bo"]})),["Ana","Bo"]);
  assert.deepEqual(responsibleAgents(task({working:[],waiting:[{agentName:"Cy",op:"write",path:"a"}]})),["Cy"]);
  assert.deepEqual(responsibleAgents(task({working:[],paused:[{position:0,stage:1,agentName:"Di",kind:"error",error:null,actions:[]}]})),["Di"]);
  assert.deepEqual(responsibleAgents(task({working:[]})),[]);
});
test("the queue summary reads the engine's count, next entry and pause",()=>{
  const next=entry({id:"q2",state:"pending",title:"Next one"});
  assert.deepEqual(queueSummary(queue({counts:{pending:2,running:1},pending:[next,entry({id:"q3",state:"pending"})],paused:true})),{pending:2,next,paused:true});
  assert.deepEqual(queueSummary(queue()),{pending:0,next:null,paused:false});
});
test("the panel needs its own height, plus a margin to appear but not to stay",()=>{
  assert.equal(quickInfoFits(150,150,true),true);
  assert.equal(quickInfoFits(149,150,true),false);
  assert.equal(quickInfoFits(150,150,false),false);
  assert.equal(quickInfoFits(166,150,false),true);
});
