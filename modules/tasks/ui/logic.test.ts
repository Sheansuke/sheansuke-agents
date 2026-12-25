// Run: node --experimental-strip-types --test modules/tasks/ui/logic.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {reviewEvidence} from "./logic.ts";
import {BOARD_ORDER,isPlanDraft,cardKey,defaultTab,laneStages,loadView,movedCards,primaryAction,saveView,visibleTabs,subtaskSummary,appendPage,durationMs,fileCounts,firstLine,formatDuration,groupStages,isLive,mergeFirstPage,parseEngineTime,relativeTime,statusKey} from "./logic.ts";

const task=(id:string,over:object={})=>({id,source:"flow",departmentId:"d",title:id,mode:"simulated",direct:false,status:"done",pause:null,reason:"done",actions:[],attention:false,detail:null,planId:null,planStatus:null,flowId:id,flowStatus:"done",stepsTotal:1,stepsDone:1,stages:1,currentStage:null,working:[],paused:[],waiting:[],alsoRunningIn:[],createdAt:"",updatedAt:"",finishedAt:null,...over}) as any;
const step=(position:number,stage:number,over:object={})=>({position,stage,agentId:`a${position}`,agentName:`ag${position}`,provider:"claude",status:"done",summary:null,error:null,attempts:1,startedAt:null,finishedAt:null,model:null,effort:null,task:null,steering:"",result:null,...over}) as any;

test("review evidence keeps failed, skipped, pending and undone records separate",()=>{
  assert.deepEqual(reviewEvidence([{status:"done"},{status:"failed"},{status:"skipped"},{status:"stopped"},{status:"waitingApproval"}],
    [{undone:false},{undone:false},{undone:true}]),{done:1,failed:1,skipped:2,remaining:1,fileActions:2,undone:1});
  assert.deepEqual(reviewEvidence([],[]),{done:0,failed:0,skipped:0,remaining:0,fileActions:0,undone:0});
});

test("every pause has its own key, and the other statuses keep theirs",()=>{
  assert.equal(statusKey({status:"paused",pause:"approval"}),"pausedApproval");
  assert.equal(statusKey({status:"paused",pause:"needsAnswer"}),"pausedAnswer","a question is not an error");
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


test("the List/Board choice is remembered, with Board as the default",()=>{
  const store=new Map<string,string>();
  const storage={getItem:(k:string)=>store.get(k)??null,setItem:(k:string,v:string)=>{store.set(k,v)}};
  assert.equal(loadView(storage),"board");
  saveView(storage,"board");assert.equal(loadView(storage),"board");
  saveView(storage,"list");assert.equal(loadView(storage),"list");
  saveView(storage,"proposals");assert.equal(loadView(storage),"proposals");
  store.set("tasks-view","kanban");assert.equal(loadView(storage),"board");
  assert.equal(loadView({getItem:()=>{throw Error("blocked")}}),"board");
  assert.doesNotThrow(()=>saveView({setItem:()=>{throw Error("quota")}},"board"));
  assert.equal(loadView(null),"board");
});

test("the Inbox column only appears when an outside tool left something, and a narrow window opens where the user is needed",()=>{
  assert.deepEqual(visibleTabs([]),BOARD_ORDER.filter(t=>t!=="inbox"));
  assert.equal(visibleTabs([{id:"i"} as any])[0],"inbox");
  assert.equal(defaultTab({running:1,attention:1}),"attention");
  assert.equal(defaultTab({running:1,approve:2}),"approve");
  assert.equal(defaultTab({running:1,inbox:1}),"inbox");
  assert.equal(defaultTab({running:2}),"running");
  assert.equal(defaultTab({done:0}),"done");
});

test("a card offers one existing action, and never Stop",()=>{
  assert.deepEqual(primaryAction(task("p",{status:"pending",reason:"planDraft",actions:["openPlan"],flowId:null})),{kind:"openPlan"});
  assert.equal(primaryAction(task("s",{status:"pending",reason:"starting",actions:[],flowId:null})),null,"a plan whose flow never started has nothing to continue");
  assert.equal(primaryAction(task("r",{status:"running",actions:["stop"]})),null,"Stop lives in the detail only");
  assert.deepEqual(primaryAction(task("a",{status:"paused",pause:"approval",actions:["openApproval"]})),{kind:"openApproval"});
  assert.deepEqual(primaryAction(task("q",{status:"paused",pause:"needsAnswer",reason:"needsAnswer",actions:["openQuestion"],flowId:null})),{kind:"openQuestion"});
  const one=[{position:2,stage:1,agentName:"ana",kind:"error",error:"x",actions:["retry","skip"]}];
  assert.deepEqual(primaryAction(task("e",{status:"paused",pause:"error",actions:["retry","skip","stop"],paused:one})),{kind:"retry",flowId:"e",position:2});
  const two=[...one,{position:3,stage:1,agentName:"beto",kind:"noFiles",error:null,actions:["retry","accept"]}];
  assert.deepEqual(primaryAction(task("e2",{status:"paused",pause:"error",actions:["retry","skip","accept","stop"],paused:two})),{kind:"retry",flowId:"e2"},"a parallel stage retries every waiting step");
  assert.equal(primaryAction(task("d",{status:"done",actions:["viewResult","undo"]})),null);
  assert.equal(primaryAction(task("x",{status:"stopped",actions:[]})),null);
});

test("lanes are grouped by stage, cards that changed column are found, and keys include the department",()=>{
  const lane=(position:number,stage:number)=>({position,stage,agentName:`a${position}`,provider:"claude",model:null,status:"done"}) as any;
  assert.deepEqual(laneStages([lane(3,2),lane(1,1),lane(2,1)]).map(s=>s.map(l=>l.position)),[[1,2],[3]]);
  assert.deepEqual(laneStages(undefined),[]);
  const before=new Map([["d/1","running"],["d/2","approve"]]);
  const now=new Map([["d/1","done"],["d/2","approve"],["d/3","running"]]);
  assert.deepEqual(movedCards(before,now),["d/1"]);
  assert.equal(cardKey({departmentId:"d1",id:"x"}),"d1/x");
  assert.notEqual(cardKey({departmentId:"d1",id:"x"}),cardKey({departmentId:"d2",id:"x"}));
});

test("only a pending task with a drafted plan is reviewable in place",()=>{
  assert.equal(isPlanDraft(task("p",{status:"pending",reason:"planDraft",planId:"p"}) as any),true);
  // approved but its flow never started: pending too, but there is nothing left to approve
  assert.equal(isPlanDraft(task("p",{status:"pending",reason:"starting",planId:"p"}) as any),false);
  assert.equal(isPlanDraft(task("f",{status:"pending",reason:"planDraft",planId:null}) as any),false);
  assert.equal(isPlanDraft(task("r",{status:"running",reason:"running",planId:"r"}) as any),false);
});
