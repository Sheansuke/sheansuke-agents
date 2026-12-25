// Run: node --experimental-strip-types --test modules/agent-flow/ui/plan.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {cleanSubtasks,moveSubtask,MAX_SUBTASKS,messageRoute,coordinatorKey,toggleState,coordinatorCandidates,candidateCount,planRows,draftsOf,planEdits,draftProblem,canApprove,visiblePlan,hasDraft} from "./plan.ts";

const state=(over:object={})=>({agentId:"k",enabled:true,busy:false,error:null,turns:0,plan:null,...over}) as any;
const task=(agentId:string,text:string,over:object={})=>({agentId,agentName:agentId,task:text,expectedOutput:"",uses:[],skip:false,skipReason:null,...over});
const plan=(over:object={})=>({id:"p1",departmentId:"d",conversationId:"c",status:"draft",revision:1,request:"haz el informe",goal:"Informe",summary:"",
  layout:[[{agentId:"a",name:"ana"}],[{agentId:"b",name:"beto"},{agentId:"c",name:"caro"}]],tasks:[task("a","Investiga"),task("b","Escribe"),task("c","Revisa")],
  assumptions:[],risks:[],suggestions:[],direct:false,mode:"simulated",language:"es",references:[],flowId:null,file:null,createdAt:"",updatedAt:"t1",...over}) as any;
const agent=(id:string,departmentId:string|null,over:object={})=>({id,name:id,provider:"claude",departmentId,enabled:true,flowPosition:null,...over}) as any;

test("a message without @ goes to the coordinator only when planning is on and there is one",()=>{
  assert.equal(messageRoute(state()),"coordinator");
  assert.equal(messageRoute(state({enabled:false})),"flow");
  assert.equal(messageRoute(state({agentId:null})),"flow","the engine refuses it without a coordinator");
  assert.equal(messageRoute(null),"flow");
  assert.equal(messageRoute(undefined),"flow");
});

test("the key changes with anything the chat or the cards have to show",()=>{
  const base=coordinatorKey(state());
  assert.equal(base,coordinatorKey(state()));
  for(const change of [{busy:true},{turns:1},{error:"x"},{enabled:false},{agentId:"z"},{plan:plan()}])assert.notEqual(coordinatorKey(state(change)),base);
  assert.notEqual(coordinatorKey(state({plan:plan({revision:2})})),coordinatorKey(state({plan:plan()})));
  assert.notEqual(coordinatorKey(state({plan:plan({status:"running"})})),coordinatorKey(state({plan:plan()})));
  const blocker={id:"b",revision:1} as any;
  assert.notEqual(coordinatorKey(state({blockers:[blocker]})),base);
  assert.notEqual(coordinatorKey(state({blockers:[blocker]})),coordinatorKey(state({blockers:[{...blocker,revision:2}]})));
  assert.notEqual(coordinatorKey(state({blockers:[blocker]})),coordinatorKey(state({blockers:[blocker,{...blocker,id:"c"}]})));
  assert.equal(coordinatorKey(state({blockers:[]})),base,"none is the same as absent (older engine)");
  assert.equal(coordinatorKey(undefined),"");
});

test("the switch needs a coordinator and is locked while a flow is unfinished",()=>{
  assert.deepEqual(toggleState(state(),false),{on:true,allowed:true,reason:null});
  assert.deepEqual(toggleState(state({enabled:false}),false),{on:false,allowed:true,reason:null});
  assert.deepEqual(toggleState(state({agentId:null,enabled:false}),false),{on:false,allowed:false,reason:"noCoordinator"});
  assert.deepEqual(toggleState(state(),true),{on:true,allowed:false,reason:"locked"});
  assert.equal(toggleState(undefined,false).allowed,false);
});

test("candidates are grouped; those with a turn lose it and a move with a taken name is flagged",()=>{
  const agents=[agent("ana","d",{flowPosition:1}),agent("beto","d"),agent("k","d",{isCoordinator:true}),agent("hid","d",{enabled:false}),agent("grok","d",{provider:"grok"}),
    agent("lobby1",null),agent("beto2",null,{name:"Beto"}),agent("zoe","other",{provider:"codex"}),agent("zoe2","other",{name:"ana"})];
  const c=coordinatorCandidates(agents,"d");
  assert.deepEqual(c.here.map(x=>[x.agent.id,x.losesTurn]),[["ana",true],["beto",false]],"not the coordinator, hidden or unsupported agents");
  assert.deepEqual(c.lobby.map(x=>[x.agent.id,x.nameTaken]),[["lobby1",false],["beto2",true]],"a lobby agent named like one of the department cannot come");
  assert.deepEqual(c.elsewhere.map(x=>[x.agent.id,x.nameTaken]),[["zoe",false],["zoe2",true]]);
  assert.equal(candidateCount(c),6);
  // The coordinator of another department can be brought here (it moves); the department's own is never offered.
  const withOther=coordinatorCandidates([...agents,agent("boss","other",{isCoordinator:true})],"d");
  assert.deepEqual(withOther.elsewhere.map(x=>x.agent.id),["zoe","zoe2","boss"]);
  assert.equal(candidateCount(coordinatorCandidates([],"d")),0);
});

test("stage edits regroup a draft without mutating the default layout",()=>{
  const p=plan();
  const drafts=draftsOf(p);
  drafts.b.stage=1;
  assert.deepEqual(planEdits(p,drafts),[{agentId:"b",stage:1}]);
  p.tasks[1].stage=1;
  assert.deepEqual(planRows(p).map(row=>row.agents.map(a=>a.agentId)),[["a","b"],["c"]]);
  assert.equal(p.layout[0].length,1);
});

test("the plan is shown by stage with each agent's task",()=>{
  const rows=planRows(plan({tasks:[task("a","Investiga"),task("b","Escribe",{skip:true,skipReason:"ya está"})]}));
  assert.deepEqual(rows.map(r=>[r.stage,r.parallel,r.agents.map(a=>a.name)]),[[1,false,["ana"]],[2,true,["beto","caro"]]]);
  assert.equal(rows[1].agents[0].task?.skip,true);
  assert.equal(rows[1].agents[1].task,undefined,"an agent the plan does not mention has no task");
});

test("only the tasks the user changed are sent, and the editor says what blocks saving",()=>{
  const p=plan();
  const drafts=draftsOf(p);
  assert.deepEqual(planEdits(p,drafts),[]);
  drafts.a={...drafts.a,task:"Investiga a fondo"};
  drafts.c={...drafts.c,skip:true,skipReason:"no hace falta"};
  assert.deepEqual(planEdits(p,drafts),[{agentId:"a",task:"Investiga a fondo"},{agentId:"c",skip:true,skipReason:"no hace falta"}]);
  assert.equal(planEdits(p,{...drafts,a:{...drafts.a,task:" Investiga "}}).some(e=>e.agentId==="a"),false,"blank space is not a change");
  assert.equal(draftProblem(drafts),null);
  assert.equal(draftProblem({...drafts,c:{...drafts.c,skipReason:" "}}),"missingReason");
  assert.equal(draftProblem({...drafts,b:{...drafts.b,task:""}}),"missingTask");
  assert.equal(draftProblem({a:{...drafts.a,skip:true,skipReason:"x"},b:{...drafts.b,skip:true,skipReason:"x"},c:drafts.c.skip?drafts.c:{...drafts.c,skip:true,skipReason:"x"}}),"nobodyWorks");
});

test("a draft is approved only while no flow is unfinished, and finished plans can be closed",()=>{
  assert.equal(canApprove(plan(),false),true);
  assert.equal(canApprove(plan(),true),false);
  assert.equal(canApprove(plan({status:"running"}),false),false);
  assert.equal(canApprove(null,false),false);
  assert.equal(visiblePlan(state({plan:plan()}),null)?.id,"p1");
  assert.equal(visiblePlan(state({plan:plan({status:"running"})}),"p1")?.id,"p1","a running plan cannot be hidden");
  assert.equal(visiblePlan(state({plan:plan({status:"done"})}),"p1"),null);
  assert.equal(visiblePlan(state({plan:plan({status:"done"})}),null)?.status,"done");
  assert.equal(hasDraft(state({plan:plan()})),true);
  assert.equal(hasDraft(state({plan:plan({status:"done"})})),false);
});

test("with planning on and nobody active, the inactive agents are offered in scene order; the activation appends one stage each",async()=>{
  const {activationOffer,stagesWith}=await import("./plan.ts");
  const c=(over:object={})=>state({noActiveAgents:true,inactiveAgents:[{agentId:"b",name:"beto"},{agentId:"a",name:"ana"},{agentId:"x",name:"fuera"}],...over});
  assert.deepEqual(activationOffer(c(),["a","b"]),{kind:"offer",agents:[{agentId:"a",name:"ana"},{agentId:"b",name:"beto"},{agentId:"x",name:"fuera"}]});
  assert.deepEqual(activationOffer(c({inactiveAgents:[]}),[]),{kind:"none"});
  assert.equal(activationOffer(c({enabled:false}),[]),null,"only while planning is on");
  assert.equal(activationOffer(c({noActiveAgents:false}),[]),null,"only when nobody is active");
  assert.equal(activationOffer(c({agentId:null}),[]),null);
  assert.equal(activationOffer(null,[]),null);
  assert.deepEqual(stagesWith([["z"],[]],["a","b"]),[["z"],["a"],["b"]]);
});

test("the editor changes the checklist as a whole and ignores blank items and untouched lists",()=>{
  const p=plan({tasks:[task("a","Investiga",{subtasks:["uno","dos"]}),task("b","Escribe"),task("c","Revisa")]});
  const drafts=draftsOf(p);
  assert.deepEqual(drafts.a.subtasks,["uno","dos"]);assert.deepEqual(drafts.b.subtasks,[],"plans saved before have none");
  assert.deepEqual(planEdits(p,drafts),[],"nothing changed");
  assert.deepEqual(planEdits(p,{...drafts,a:{...drafts.a,subtasks:["uno","dos","  "]}}),[],"a blank new item is not a change");
  assert.deepEqual(planEdits(p,{...drafts,a:{...drafts.a,subtasks:["dos","uno"]}}),[{agentId:"a",subtasks:["dos","uno"]}],"reordering is a change");
  assert.deepEqual(planEdits(p,{...drafts,b:{...drafts.b,subtasks:[" nueva "]}}),[{agentId:"b",subtasks:["nueva"]}]);
  assert.deepEqual(planEdits(p,{...drafts,a:{...drafts.a,subtasks:[]}}),[{agentId:"a",subtasks:[]}],"an empty list removes them all");
  assert.deepEqual(planEdits(p,{...drafts,a:{...drafts.a,skip:true,skipReason:"no",subtasks:["uno","dos"]}}),[{agentId:"a",skip:true,skipReason:"no",subtasks:[]}],"a skipped agent keeps none");
});

test("subtasks move one place and stop at the ends",()=>{
  assert.deepEqual(moveSubtask(["a","b","c"],1,-1),["b","a","c"]);
  assert.deepEqual(moveSubtask(["a","b","c"],1,1),["a","c","b"]);
  assert.deepEqual(moveSubtask(["a","b"],0,-1),["a","b"]);assert.deepEqual(moveSubtask(["a","b"],1,1),["a","b"]);
  assert.deepEqual(cleanSubtasks([" a ","","  "]),["a"]);assert.equal(MAX_SUBTASKS,8);
});

test("the autonomous run switch, a refusal reason and 'started by itself' change the key, so the screen reloads",()=>{
  const base=coordinatorKey(state());
  assert.notEqual(coordinatorKey(state({autoRun:true})),base);
  assert.notEqual(coordinatorKey(state({autoNote:"plan.autoCap"})),base);
  assert.notEqual(coordinatorKey(state({planAuto:true})),base);
  assert.equal(coordinatorKey(state({autoRun:false,autoNote:null,planAuto:false})),base,"off is the same as absent (older engine)");
});
