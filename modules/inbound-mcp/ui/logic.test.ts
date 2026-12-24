// Run: node --experimental-strip-types --test modules/inbound-mcp/ui/logic.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {maskSecret,TOKEN_PLACEHOLDER,waitingIn,CONFIG_TOOLS,MCP_TOOLS,cooldownLabel,mergePending,SERVER_NAME,callersLabel,clientExamples,errorCode,newPending,parseEngineTime,parsePort,pendingIn,pendingTotal,tokenReach,newActivity,reviewChanges,reviewChangeText,REVIEW_CHANGE_KINDS} from "./logic.ts";

const overview=(pending:{departmentId:string;count:number;callers:string[]}[])=>({enabled:true,running:true,port:4391,defaultPort:4391,url:"http://127.0.0.1:4391/mcp",error:null,tokens:[],pending,configRevision:0,dataFingerprint:"x",proposalsPending:[],defaults:{cooldownSecs:0,burstDepartments:10,burstAgents:30,callsPerMin:0,maxProposals:0},log:[]}) as any;

test("the error code is found inside whatever the transport wraps it in",()=>{
  assert.equal(errorCode("inbound.coordinatorOff"),"inbound.coordinatorOff");
  assert.equal(errorCode(new Error("Error: inbound.portBusy: port 4391 is not available (x)")),"inbound.portBusy");
  assert.equal(errorCode("plan.busy"),"plan.busy");
  assert.equal(errorCode("something else"),"");
});

test("engine times are UTC and a bad one is nothing",()=>{
  assert.equal(parseEngineTime("2026-01-02 03:04:05"),Date.UTC(2026,0,2,3,4,5));
  assert.equal(parseEngineTime("2026-01-02T03:04:05Z"),Date.UTC(2026,0,2,3,4,5));
  assert.equal(parseEngineTime(null),null);assert.equal(parseEngineTime("nope"),null);
});

test("pending counts per department and in total",()=>{
  const o=overview([{departmentId:"a",count:2,callers:["x","y"]},{departmentId:"b",count:1,callers:["z"]}]);
  assert.equal(pendingTotal(o),3);assert.equal(pendingTotal(null),0);
  assert.equal(pendingIn(o,"a")?.count,2);assert.equal(pendingIn(o,"c"),null);assert.equal(pendingIn(null,"a"),null);
  assert.equal(callersLabel(["a","b"]),"a, b");assert.equal(callersLabel(["a","b","c","d","e"]),"a, b, c +2");
});

test("a notification is due only when a department holds more than before",()=>{
  const before=new Map([["a",2]]);
  assert.deepEqual(newPending(before,[{departmentId:"a",count:2,callers:["x"]}]),[]);
  assert.equal(newPending(before,[{departmentId:"a",count:3,callers:["x"]}]).length,1);
  assert.equal(newPending(before,[{departmentId:"b",count:1,callers:["x"]}]).length,1,"a department seen for the first time");
  assert.deepEqual(newPending(before,[{departmentId:"a",count:1,callers:["x"]}]),[],"fewer is not news");
});

test("only the Inbox submission writes, and an all-departments token has no department name",()=>{
  assert.deepEqual(MCP_TOOLS.map(t=>t.name),["list_departments","submit_task","list_tasks","get_task_status","get_plan","get_app_context","get_office_status","get_office_events"]);
  assert.deepEqual(MCP_TOOLS.filter(t=>t.write).map(t=>t.name),["submit_task"]);
  assert.equal(tokenReach({scope:"all",departmentName:null}),null);
  assert.equal(tokenReach({scope:"department",departmentName:"Ventas"}),"Ventas");
});

test("ports are 1024 to 65535",()=>{
  assert.equal(parsePort("4391"),4391);assert.equal(parsePort(" 4391 "),4391);
  for(const bad of ["80","1023","65536","abc","","43.91","-4391"])assert.equal(parsePort(bad),null,bad);
  assert.equal(parsePort("1024"),1024);assert.equal(parsePort("65535"),65535);
});

test("the examples name the server sheansuke-agents and carry the url and the token",()=>{
  const e=clientExamples("http://127.0.0.1:4391/mcp","shg_abc");
  assert.equal(SERVER_NAME,"sheansuke-agents");
  assert.match(e.claude,/^claude mcp add --transport http sheansuke-agents http:\/\/127\.0\.0\.1:4391\/mcp --header "Authorization: Bearer shg_abc"$/);
  for(const codex of [e.codexWindows,e.codexUnix]){
    assert.match(codex,/codex mcp add sheansuke-agents --url http:\/\/127\.0\.0\.1:4391\/mcp --bearer-token-env-var SHEANSUKE_MCP_TOKEN/);
    assert.ok(codex.includes("shg_abc"));
  }
  assert.match(e.codexWindows,/^setx SHEANSUKE_MCP_TOKEN/,"saved for new windows, not just this one");
  assert.equal(JSON.parse(e.json).mcpServers["sheansuke-agents"].headers.Authorization,"Bearer shg_abc");
  assert.ok(e.testUnix.includes("tools/list")&&e.testWindows.includes("curl.exe"));
  assert.ok(!JSON.stringify(e).includes("sheansuke-codex"));
});

test("pending items and proposals count together per department",()=>{
  const m=mergePending([{departmentId:"a",count:1,callers:["x"]}],[{departmentId:"a",count:2,callers:["x","y"]},{departmentId:"b",count:1,callers:["z"]}]);
  assert.deepEqual(m,[{departmentId:"a",count:3,callers:["x","y"]},{departmentId:"b",count:1,callers:["z"]}]);
  assert.deepEqual(mergePending([],[]),[]);
});

test("configuration tools never include deleting, folders, approvals, MCP, tokens or running things",()=>{
  for(const t of CONFIG_TOOLS)assert.ok(!/delete|folder|approv|mcp|token|start|stop|run|path/.test(t.name),t.name);
  assert.deepEqual(CONFIG_TOOLS.filter(t=>t.level==="read").map(t=>t.name).sort(),["get_agent","get_coordinator","get_flow","get_proposal_status","list_agents","list_models"]);
  assert.ok(CONFIG_TOOLS.filter(t=>t.level==="read").every(t=>!t.write));
  assert.equal(cooldownLabel(0,"en"),"Off");assert.equal(cooldownLabel(30,"en"),"30 s");assert.equal(cooldownLabel(600,"es"),"10 min");
});

test("the Tasks badge counts Inbox requests and proposed changes together",()=>{
  const o={...overview([{departmentId:"a",count:2,callers:["x"]}]),proposalsPending:[{departmentId:"a",count:3,callers:["x"]},{departmentId:"b",count:1,callers:["y"]}]};
  assert.equal(waitingIn(o,"a"),5);assert.equal(waitingIn(o,"b"),1);assert.equal(waitingIn(o,"c"),0);assert.equal(waitingIn(null,"a"),0);
});

test("Antigravity and Claude Desktop snippets are valid JSON with the url, and the screen copy never shows the token",()=>{
  const e=clientExamples("http://127.0.0.1:4391/mcp","shg_abc");
  const ag=JSON.parse(e.antigravity).mcpServers["sheansuke-agents"];
  assert.equal(ag.serverUrl,"http://127.0.0.1:4391/mcp");assert.equal(ag.headers.Authorization,"Bearer shg_abc");
  const cd=JSON.parse(e.claudeDesktop).mcpServers["sheansuke-agents"];
  assert.equal(cd.command,"npx");assert.ok(cd.args.includes("http://127.0.0.1:4391/mcp")&&cd.args.includes("http-only")&&cd.args.includes("--header"));
  assert.ok(!cd.args.some((a:string)=>a.includes("shg_abc")||/\s/.test(a)),"no token and no space inside args (Windows)");
  assert.equal(cd.env.SHEANSUKE_AUTH,"Bearer shg_abc");
  for(const text of Object.values(e))assert.ok(!maskSecret(text,"shg_abc").includes("shg_abc"));
  assert.equal(maskSecret("x","") ,"x");
  assert.ok(clientExamples("u",TOKEN_PLACEHOLDER).claude.includes("YOUR_TOKEN"));
});

test("another tool's activity: creations always, tasks and changes only when applied on their own, never reads or refusals",()=>{
  const row=(id:number,tool:string,outcome="ok",detail="")=>({id,tokenName:"claude",tool,outcome,detail});
  const log=[row(6,"propose_add_skill","ok","auto"),row(5,"submit_task","ok",""),row(4,"create_agent"),row(3,"create_agent"),row(2,"list_agents"),row(1,"create_agent","refused","inbound.cooldown")];
  assert.deepEqual(newActivity(0,log),{last:6,groups:[{token:"claude",created:2,tasks:0,changes:1}]});
  assert.deepEqual(newActivity(6,log),{last:6,groups:[]},"already seen");
  assert.deepEqual(newActivity(3,log).groups,[{token:"claude",created:1,tasks:0,changes:1}]);
});

test("what changed in a coordinator approval is named: instructions, added, removed and changed skills, and unreadable ones",()=>{
  const base={instructions:"a",skills:[{origin:"own",name:"x",description:"d",content:"c"},{origin:"shared",name:"y",description:"d",content:"c"}],notices:[],others:[]};
  assert.deepEqual(reviewChanges(base,base),[]);
  assert.deepEqual(reviewChanges(base,{...base,instructions:"b"}),[{kind:"instructions"}]);
  assert.deepEqual(reviewChanges({...base,setup:{model:"a"}},{...base,setup:{model:"b"}}),[{kind:"setup"}],"a model change is a change too");
  const one={...base,skills:[base.skills[0]]};
  assert.deepEqual(reviewChanges({...one,skills:[{...one.skills[0],files:[]}]},{...one,skills:[{...one.skills[0],files:[{path:"scripts/x.sh",bytes:3,executable:true,sha256:"ab",text:"x"}]}]}),[{kind:"changed",name:"x"}],"a bundled file added to a skill is a change of that skill");
  assert.deepEqual(reviewChanges(base,{...base,skills:[base.skills[0],{...base.skills[1],description:"other"},{origin:"own",name:"z",description:"d",content:"c"}]}),[{kind:"changed",name:"y"},{kind:"added",name:"z"}]);
  assert.deepEqual(reviewChanges(base,{...base,skills:[base.skills[1]]}),[{kind:"removed",name:"x"}]);
  assert.deepEqual(reviewChanges(base,{...base,notices:[{kind:"read",origin:"agent",code:"skill.unreadable"}]}),[{kind:"problems"}]);
  assert.deepEqual(reviewChanges(base,{...base,others:[{origin:"shared",name:"z",status:"off",shadowedBy:null}]}),[{kind:"others"}],"a skill switched off or replaced is a change of what the card lists");
  assert.deepEqual(reviewChanges(base,{...base,skills:[{...base.skills[0],origin:"shared"},base.skills[1]]}).map(c=>c.kind),["added","removed"],"the same name from another place is another skill");
});

test("every kind of change in a coordinator approval has a sentence in both languages",()=>{
  assert.deepEqual([...REVIEW_CHANGE_KINDS].sort(),["added","changed","instructions","others","problems","removed","setup"]);
  for(const language of ["es","en"] as const){
    for(const kind of REVIEW_CHANGE_KINDS){
      const change=(kind==="added"||kind==="removed"||kind==="changed")?{kind,name:"mi-skill"}:{kind};
      const text=reviewChangeText(change as never,language);
      assert.ok(text.length>5&&!/undefined|\[object/.test(text),`${kind} ${language}: ${text}`);
      if("name" in change)assert.ok(text.includes("mi-skill"));
    }
  }
  assert.ok(reviewChangeText({kind:"nope"} as never,"en").length>0,"an unknown kind still says something");
});
