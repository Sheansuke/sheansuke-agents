// Run: node --experimental-strip-types --test modules/tasks/ui/logic.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {subtaskSummary,appendPage,durationMs,fileCounts,firstLine,formatDuration,groupStages,isLive,mergeFirstPage,parseEngineTime,relativeTime,statusKey} from "./logic.ts";

const task=(id:string,over:object={})=>({id,source:"flow",departmentId:"d",title:id,mode:"simulated",direct:false,status:"done",pause:null,reason:"done",actions:[],attention:false,detail:null,planId:null,planStatus:null,flowId:id,flowStatus:"done",stepsTotal:1,stepsDone:1,stages:1,currentStage:null,working:[],paused:[],waiting:[],alsoRunningIn:[],createdAt:"",updatedAt:"",finishedAt:null,...over}) as any;
const step=(position:number,stage:number,over:object={})=>({position,stage,agentId:`a${position}`,agentName:`ag${position}`,provider:"claude",status:"done",summary:null,error:null,attempts:1,startedAt:null,finishedAt:null,model:null,effort:null,task:null,steering:"",result:null,...over}) as any;

test("every pause has its own key, and the other statuses keep theirs",()=>{
  assert.equal(statusKey({status:"paused",pause:"approval"}),"pausedApproval");
  assert.equal(statusKey({status:"paused",pause:"error"}),"pausedError");
  assert.equal(statusKey({status:"paused",pause:"noFiles"}),"pausedNoFiles");
  assert.equal(statusKey({status:"paused",pause:"interrupted"}),"pausedInterrupted");
  assert.equal(statusKey({status:"paused",pause:null}),"pausedError","a pause that names nothing is still a pause with an error");
  for(const status of ["pending","running","done","stopped","notRun"] as const)assert.equal(statusKey({status,pause:null}),status);
});

test("engine times are UTC and a duration needs both ends",()=>{
  assert.equal(parseEngineTime("2026-01-02 03:04:05"),Date.UTC(2026,0,2,3,4,5));
  assert.equal(parseEngineTime("2026-01-02T03:04:05Z"),Date.UTC(2026,0,2,3,4,5));
  assert.equal(parseEngineTime("nope"),null);assert.equal(parseEngineTime(null),null);assert.equal(parseEngineTime(""),null);
  assert.equal(durationMs("2026-01-02 03:04:05","2026-01-02 03:04:50"),45000);
  assert.equal(durationMs("2026-01-02 03:04:05",null),null,"a running step has no duration yet");
  assert.equal(durationMs("2026-01-02 03:04:50","2026-01-02 03:04:05"),null,"a clock that went backwards says nothing");
  assert.equal(formatDuration(45000),"45 s");assert.equal(formatDuration(184000),"3 min 4 s");assert.equal(formatDuration(180000),"3 min");assert.equal(formatDuration(3900000),"1 h 05 min");
});

test("relative times use the language and fall back to a date after a day",()=>{
  const now=Date.UTC(2026,5,10,12,0,0);
  assert.equal(relativeTime(now-20000,now,"en"),"just now");assert.equal(relativeTime(now-20000,now,"es"),"hace instantes");
  assert.equal(relativeTime(now-5*60000,now,"en"),"5 min ago");assert.equal(relativeTime(now-3*3600000,now,"es"),"hace 3 h");
  assert.equal(relativeTime(now-26*3600000,now,"en"),"yesterday");assert.equal(relativeTime(now-26*3600000,now,"es"),"ayer");
  assert.ok(relativeTime(now-10*86400000,now,"en").length>0);assert.equal(relativeTime(null,now,"en"),"");
  assert.equal(relativeTime(now+60000,now,"en"),"just now","a clock slightly ahead is not negative");
});

test("pages are merged without repeating a task or losing the older ones",()=>{
  const first=[task("5"),task("4")],older=[task("3"),task("2")];
  assert.deepEqual(appendPage(first,older).map(t=>t.id),["5","4","3","2"]);
  // A new task arrived at the top: the next page repeats the one that moved down.
  assert.deepEqual(appendPage([task("6"),task("5"),task("4")],[task("4"),task("3")]).map(t=>t.id),["6","5","4","3"]);
  // A refresh of the first page replaces its tasks (new status) and keeps what was loaded below.
  const refreshed=mergeFirstPage([task("5",{status:"running"}),task("4"),task("3"),task("2")],[task("6"),task("5",{status:"done"}),task("4")]);
  assert.deepEqual(refreshed.map(t=>t.id),["6","5","4","3","2"]);
  assert.equal(refreshed[1].status,"done");
});

test("steps are grouped by stage, parallel steps together",()=>{
  const groups=groupStages([step(3,2),step(1,1),step(2,2)]);
  assert.deepEqual(groups.map(g=>[g.stage,g.steps.map(s=>s.position)]),[[1,[1]],[2,[2,3]]]);
  assert.deepEqual(groupStages([]),[]);
});

test("file counts are per step or for the whole task, and know what Undo took back",()=>{
  const files=[{entryId:"1",step:1,kind:"created",path:"a",undone:false},{entryId:"2",step:1,kind:"edited",path:"b",undone:true},{entryId:"3",step:2,kind:"edited",path:"c",undone:false},{entryId:"4",step:2,kind:"deleted",path:"d",undone:false},{entryId:"5",step:null,kind:"moved",path:"e",undone:false}] as any;
  assert.deepEqual(fileCounts(files),{created:1,edited:2,deleted:1,moved:1,folder:0,total:5,undone:1});
  assert.deepEqual(fileCounts(files,1),{created:1,edited:1,deleted:0,moved:0,folder:0,total:2,undone:1});
  assert.equal(fileCounts(files,9).total,0);assert.equal(fileCounts([]).total,0);
});

test("a collapsed step shows its first useful line",()=>{
  assert.equal(firstLine("## Resumen\n\n**Hice** la tabla"),"Resumen");
  assert.equal(firstLine("\n\n> - texto"),"texto");
  assert.equal(firstLine(null),"");assert.equal(firstLine("x".repeat(300),20).length,20);
});

test("only a task that can still change is refreshed while it is open",()=>{
  for(const status of ["pending","running","paused"] as const)assert.equal(isLive({status}),true);
  for(const status of ["done","stopped","notRun"] as const)assert.equal(isLive({status}),false);
});

test("a checklist counts only what the agent reported: pending and not reported are never done",()=>{
  const list=["done","done","failed","notReported","pending"].map(state=>({state}));
  assert.deepEqual(subtaskSummary(list),{total:5,done:2,failed:1,notReported:1,pending:1});
  assert.deepEqual(subtaskSummary([]),{total:0,done:0,failed:0,notReported:0,pending:0});
});
