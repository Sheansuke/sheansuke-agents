import {expect,test,type Page} from "@playwright/test";

// The dashboard: plan limits first, recorded activity after. Provider and usage calls are answered by the test (no real client is
// asked, nothing consumes quota); the office stays mounted underneath the dashboard.
const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const soon=String(Math.floor(Date.now()/1000)+2*3600+600);
const providers=["codex","claude","antigravity"].map(id=>({id,enabled:true,selectedModels:null,canEnable:true}));
const recent=(hours:number)=>new Date(Date.now()-hours*3600000).toISOString();
const activity={rows:[
  {source:"chat",at:recent(2),departmentId:"d1",departmentName:"Dev",agentId:"a1",agentName:"Ana",provider:"claude",runtime:null,model:"claude-x",ok:true,elapsedMs:900,usage:{input:1200,output:300,cacheRead:null,cacheWrite:null,derived:false}},
  {source:"flow",at:recent(30),departmentId:"d1",departmentName:"Dev",agentId:"a2",agentName:"Beto",provider:"codex",runtime:null,model:"gpt-x",ok:false,elapsedMs:50,usage:null},
  {source:"flow",at:recent(24*20),departmentId:"d2",departmentName:"Ops",agentId:"a3",agentName:"Cleo",provider:"claude",runtime:"ollama",model:"gemma4:e4b",ok:true,elapsedMs:70,usage:null},
],coverage:{chatRepliesWithoutDetails:4,flowStepsWithoutDetails:0,truncated:false}};

async function mock(page:Page,options:{activity?:unknown;activityStatus?:number;usageDelay?:number;ollama?:boolean;allHealthy?:boolean}={}){
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if(url.origin!==origin)return route.abort();
    const json=(body:unknown,status=200)=>route.fulfill({status,contentType:"application/json",body:JSON.stringify(body)});
    if(url.pathname==="/api/providers")return json(providers);
    if(options.ollama&&url.pathname==="/api/ollama/models")return json({enabled:true,platform:"codex",models:[{id:"gemma",label:"gemma"},{id:"qwen",label:"qwen"}],error:null,platforms:["codex","claude"]});
    if(url.pathname.startsWith("/api/models/"))return json([]);
    if(url.pathname==="/api/usage/codex"){if(options.usageDelay)await new Promise(r=>setTimeout(r,options.usageDelay));return json([{kind:"primary",used_percent:92,window_minutes:300,resets_at:soon},{kind:"secondary",used_percent:40,window_minutes:10080,resets_at:null}])}
    if(url.pathname==="/api/usage/claude")return json([{kind:"five_hour",used_percent:10,window_minutes:300,resets_at:new Date(Date.now()+3600000).toISOString()}]);
    if(url.pathname==="/api/usage/antigravity")return options.allHealthy?json([{kind:"primary",used_percent:66,window_minutes:300,resets_at:soon}]):route.fulfill({status:502,body:"Usage unavailable"});
    if(url.pathname==="/api/dashboard/activity")return options.activityStatus?route.fulfill({status:options.activityStatus,body:"boom"}):json(options.activity??activity);
    if(url.pathname==="/api/chat"||url.pathname==="/api/chat/steer")return route.fulfill({status:503,body:"Provider calls are disabled in Playwright."});
    return route.continue();
  });
}
const open=async(page:Page)=>{await page.goto("/?token=playwright-fixture-token-not-a-secret");await page.getByRole("button",{name:"Open the dashboard"}).click();await expect(page.getByRole("heading",{name:"Dashboard",level:2})).toBeVisible()};

test("current work groups real board totals and keeps stale data on refresh failure",async({page},testInfo)=>{
  await mock(page);
  let fail=false;
  const board={departments:2,inbox:[],columns:[
    {id:"attention",total:1,hasMore:false,items:[{id:"t1",departmentId:"d1",departmentName:"Development",title:"Review authentication",stepsDone:2,stepsTotal:3}]},
    {id:"approve",total:0,hasMore:false,items:[]},
    {id:"running",total:1,hasMore:false,items:[{id:"t2",departmentId:"d2",departmentName:"Platform",title:"Build release",stepsDone:1,stepsTotal:2}]}
  ]};
  await page.route("**/api/tasks/board?*",route=>route.fulfill({status:fail?503:200,contentType:"application/json",body:JSON.stringify(board)}));
  await open(page);
  const work=page.getByRole("region",{name:"Current work"});
  await expect(work.getByRole("button",{name:"Paused 1"})).toBeVisible();
  await expect(work.getByText("Review authentication")).toBeVisible();
  await work.getByRole("button",{name:"Running 1"}).click();
  await expect(work.getByText("Build release")).toBeVisible();
  await expect(work.getByText("Review authentication")).toHaveCount(0);
  await work.getByRole("button",{name:"Paused 1"}).click();
  await page.screenshot({path:testInfo.outputPath("current-work.png")});
  fail=true;
  await work.getByRole("button",{name:"Refresh work"}).click();
  await expect(work.getByRole("alert")).toContainText("Showing the last available data");
  await expect(work.getByText("Review authentication")).toBeVisible();
  const department=await page.evaluate(async()=>((await (await fetch("/api/departments/active")).json()) as {departmentId:string}).departmentId);
  board.columns[0].items[0].departmentId=department;
  fail=false;
  await work.getByRole("button",{name:"Refresh work"}).click();
  await expect(work.getByRole("alert")).toHaveCount(0);
  const detail=page.waitForRequest(req=>new URL(req.url()).pathname===`/api/departments/${department}/tasks/t1`);
  await work.getByRole("button",{name:"Open task"}).click();
  await detail;
  await expect(page.getByRole("heading",{name:"Dashboard",level:2})).toBeHidden();
});

test("current work remains usable in a narrow dark dashboard",async({page},testInfo)=>{
  await page.setViewportSize({width:420,height:850});
  await page.addInitScript(()=>{localStorage.setItem("department-theme","dark")});
  await mock(page);
  await page.route("**/api/tasks/board?*",route=>route.fulfill({contentType:"application/json",body:JSON.stringify({
    departments:1,inbox:[],columns:[{id:"running",total:1,hasMore:false,items:[{id:"t2",departmentId:"d1",departmentName:"Development",title:"Build release",stepsDone:1,stepsTotal:2}]}]
  })}));
  await open(page);
  await expect(page.locator("html")).toHaveAttribute("data-theme","dark");
  const work=page.getByRole("region",{name:"Current work"});
  await work.getByRole("button",{name:"Running 1"}).click();
  await expect(work.getByText("Build release")).toBeVisible();
  expect(await work.evaluate(el=>el.scrollWidth<=el.clientWidth)).toBe(true);
  await work.screenshot({path:testInfo.outputPath("current-work-dark-narrow.png")});
});

test("limits come first, ordered by what needs attention, and unknown data is never a percentage",async({page})=>{
  await mock(page);await open(page);
  const cards=page.locator(".dash-card");
  await expect(cards).toHaveCount(3);
  await expect(cards.nth(0).getByRole("heading")).toHaveText("Codex");
  await expect(cards.nth(0)).toContainText("Needs attention");
  await expect(cards.nth(0).getByRole("meter",{name:/5h window: 8% remaining/})).toBeVisible();
  await expect(cards.nth(0)).toContainText("Resets in 2h");
  await expect(cards.nth(0)).toContainText("Reset unknown");
  await expect(cards.nth(1).getByRole("heading")).toHaveText("Antigravity");
  await expect(cards.nth(1)).toContainText("Unavailable");
  await expect(cards.nth(1).getByRole("meter")).toHaveCount(0);
  await expect(cards.nth(2).getByRole("heading")).toHaveText("Claude");
  await expect(cards.nth(2)).toContainText("90% remaining");
});

test("the activity says what it covers, filters only where it can tell values apart, and never fabricates tokens",async({page})=>{
  await mock(page);await open(page);
  const section=page.getByRole("region",{name:"Recorded activity"});
  await expect(section).toContainText("not necessarily everything your accounts used");
  await expect(section.getByText("What is missing from this data")).toBeVisible();
  await section.getByText("What is missing from this data").click();
  await expect(section).toContainText("4 replies saved before run details existed are not counted.");
  await expect(section.locator(".dash-stats dd").nth(0)).toHaveText("3");
  await expect(section.locator(".dash-stats dd").nth(1)).toHaveText("1");
  await expect(section.locator(".dash-stats dd").nth(2)).toHaveText("1,200");
  await expect(section).toContainText("1 of 3 requests reported tokens");
  await section.getByLabel("Period").selectOption("7d");
  await expect(section.locator(".dash-stats dd").nth(0)).toHaveText("2");
  await section.getByLabel("Period").selectOption("30d");
  await section.getByLabel("Provider").selectOption("ollama");
  await expect(section.locator(".dash-stats dd").nth(0)).toHaveText("1");
  await expect(section.locator(".dash-stats dd").nth(2)).toHaveText("—");
  await expect(section).toContainText("No provider reported tokens in this period.");
});

test("the department choice scopes the activity, keeps limits as they are, and lists that department's agents",async({page},testInfo)=>{
  const rows=[...activity.rows,{...activity.rows[1],at:recent(5),agentId:"gone",agentName:"Dora",agentDeleted:true,departmentFrom:"ran",ok:true,elapsedMs:125000,usage:{input:40,output:9,cacheRead:null,cacheWrite:null,derived:false}}];
  await mock(page,{activity:{...activity,rows}});await open(page);
  const section=page.getByRole("region",{name:"Recorded activity"});
  const department=section.getByLabel("Department");
  await expect(department).toHaveValue("all");
  await expect(section).toContainText("failed direct chat replies are not saved");
  await expect(section).not.toContainText("Private chat replies count in the agent's current department");
  const agents=section.getByRole("table",{name:"By agent"});
  await expect(agents.getByRole("row")).toHaveCount(5);
  await department.selectOption("d1");
  await expect(section.locator(".dash-stats dd").nth(0)).toHaveText("3");
  await expect(page.locator(".dash-card")).toHaveCount(3);
  await expect(agents.getByRole("row")).toHaveCount(4);
  const dora=agents.getByRole("row",{name:/Dora/});
  await expect(dora).toContainText("deleted agent");
  await expect(dora).toContainText("Codex 40 / 9");
  await expect(dora).toContainText("2 min 5 s");
  await section.locator(".dash-scope").scrollIntoViewIfNeeded();
  await page.screenshot({path:testInfo.outputPath("dashboard-department.png")});
  await agents.screenshot({path:testInfo.outputPath("dashboard-agents.png")});
  await expect(agents.getByRole("row").nth(1)).toContainText("Beto"); // equal requests: failures break the tie
  await section.getByLabel("Period").selectOption("24h");
  await section.getByRole("button",{name:"Clear filters"}).click();
  await expect(department).toHaveValue("d1");
  await department.selectOption("d2");
  await expect(agents.getByRole("row")).toHaveCount(2);
  await expect(agents).toContainText("Cleo");
});

test("empty and failing activity are explained, and Back returns to the untouched office",async({page})=>{
  await mock(page,{activity:{rows:[],coverage:{chatRepliesWithoutDetails:0,flowStepsWithoutDetails:0,truncated:false}}});await open(page);
  await expect(page.getByText("No requests recorded yet.")).toBeVisible();
  await page.unrouteAll();
  await mock(page,{activityStatus:500});
  await page.getByRole("button",{name:"Back to the office"}).click();
  await expect(page.locator("#dashboard-view")).toBeHidden();
  await expect(page.locator("main.dashboard")).not.toHaveAttribute("inert");
  await expect(page.getByRole("button",{name:"Open the dashboard"})).toBeFocused();
  await page.getByRole("button",{name:"Open the dashboard"}).click();
  await expect(page.locator("main.dashboard")).toHaveAttribute("inert","");
});

for(const [name,size] of [["narrow",{width:390,height:800}],["tablet",{width:820,height:900}]] as const){
  test(`the dashboard keeps every control reachable on a ${name} window`,async({page},testInfo)=>{
    await page.setViewportSize(size);await mock(page);await open(page);
    for(const control of [page.getByRole("button",{name:"Back to the office"}),page.getByRole("button",{name:"Refresh all"}),page.getByRole("button",{name:"Open the dashboard"})])await expect(control).toBeInViewport();
    const overflow=await page.evaluate(()=>document.querySelector<HTMLElement>("#dashboard-view")!.scrollWidth-document.querySelector<HTMLElement>("#dashboard-view")!.clientWidth);
    expect(overflow).toBeLessThanOrEqual(1);
    await page.screenshot({path:testInfo.outputPath(`dashboard-${name}.png`)});
    await page.locator("#dash-activity").scrollIntoViewIfNeeded();
    await expect(page.getByRole("heading",{name:"Recorded activity"})).toBeInViewport();
    await page.screenshot({path:testInfo.outputPath(`dashboard-${name}-activity.png`)});
  });
}

test("a slow first reading shows checking, not a value",async({page})=>{
  await mock(page,{usageDelay:1500});await open(page);
  await expect(page.locator(".dash-card",{hasText:"Codex"})).toContainText("Checking");
  await expect(page.locator(".dash-card",{hasText:"Codex"}).getByRole("meter").first()).toBeVisible({timeout:8000});
});

test("dark dashboard shows provider and token breakdown",async({page},testInfo)=>{
  await page.addInitScript(()=>localStorage.setItem("department-theme","dark"));
  await page.setViewportSize({width:1243,height:900});
  await mock(page,{ollama:true,allHealthy:true});await open(page);
  await expect(page.locator("html")).toHaveAttribute("data-theme","dark");
  const local=page.locator(".dash-card",{hasText:"Ollama"});
  await expect(local).toContainText("2 installed models");
  await expect(local.getByRole("meter")).toHaveCount(0);
  await expect(page.locator(".dash-card")).toHaveCount(4);
  await expect(page.locator(".dash-card",{hasText:"Antigravity"}).getByRole("meter").first()).toBeVisible();
  await local.getByText("View models",{exact:true}).click();
  await expect(local.getByText("gemma",{exact:true})).toBeVisible();
  await local.getByText("View models",{exact:true}).click();
  const about=page.getByLabel("About provider limits");
  await about.focus();await page.keyboard.press("Enter");
  await expect(page.getByText(/These are each account's plan limits/)).toBeVisible();
  await page.keyboard.press("Enter");
  const table=page.getByRole("table",{name:"By provider"});
  await expect(table.getByRole("columnheader",{name:"Input tokens"})).toBeVisible();
  await expect(table.getByRole("columnheader",{name:"Output tokens"})).toBeVisible();
  await page.screenshot({path:testInfo.outputPath("dashboard-dark.png"),fullPage:true});
});

test("light dashboard preserves the same provider controls and missing token values",async({page},testInfo)=>{
  await page.addInitScript(()=>localStorage.setItem("department-theme","light"));
  await page.setViewportSize({width:1243,height:900});
  const partial={...activity,rows:[{...activity.rows[0],usage:{input:null,output:0,cacheRead:null,cacheWrite:null,derived:false}}]};
  await mock(page,{ollama:true,allHealthy:true,activity:partial});await open(page);
  await expect(page.locator("html")).toHaveAttribute("data-theme","light");
  await expect(page.locator(".dash-stats dd").nth(2)).toHaveText("—");
  await expect(page.locator(".dash-stats dd").nth(3)).toHaveText("0");
  await expect(page.locator(".dash-card",{hasText:"Ollama"})).toContainText("No plan quota");
  await page.screenshot({path:testInfo.outputPath("dashboard-light.png")});
});

test("Spanish dashboard remains usable with larger interface text",async({page},testInfo)=>{
  await page.addInitScript(()=>{localStorage.setItem("department-language","es");localStorage.setItem("department-theme","dark");localStorage.setItem("department-ui-scale","115")});
  await page.setViewportSize({width:820,height:900});
  await mock(page,{ollama:true,allHealthy:true});
  await page.goto("/?token=playwright-fixture-token-not-a-secret");
  await page.getByRole("button",{name:"Abrir el dashboard"}).click();
  await expect(page.getByRole("heading",{name:"Límites actuales"})).toBeVisible();
  await expect(page.getByRole("button",{name:"Volver a la oficina"})).toBeVisible();
  await expect(page.getByLabel("Periodo")).toBeVisible();
  const overflow=await page.evaluate(()=>document.querySelector<HTMLElement>("#dashboard-view")!.scrollWidth-document.querySelector<HTMLElement>("#dashboard-view")!.clientWidth);
  expect(overflow).toBeLessThanOrEqual(1);
  await page.screenshot({path:testInfo.outputPath("dashboard-es-large.png")});
});

// Work outcomes: the engine's aggregated numbers (time to acceptance, human interventions) with their denominators. Answered by the test:
// no real client is asked and nothing consumes quota.
const kinds=(over:Record<string,number>={})=>({planApproval:0,commandApproval:0,deliveryAction:0,commandRejection:0,reviewRejection:0,steering:0,retry:0,skip:0,continue:0,stop:0,...over});
const outcomes={since:null,department:null,limit:5000,truncated:false,
  tasks:{started:7,withCriteria:5,withoutCriteria:2,accepted:3,awaiting:2,awaitingFinished:1,reopened:1,closed:6},
  acceptance:{elapsedSeconds:{n:3,min:900,median:12000,p90:20000,max:20000},reviewLagSeconds:{n:2,min:60,median:3600,p90:3600,max:3600},agentMs:null,
    excluded:{withoutCriteria:2,awaiting:2,inconsistentDates:0},acceptedBeforeFlowEnd:1,agentTimeMissing:1},
  firstReview:{accepted:3,first:1,afterRejection:1,afterRevalidation:1,experimental:true},
  attemptHistory:{expected:4,recorded:3,retries:1,tasksRetried:1,usage:[{provider:"codex",runtime:null,model:"example",inputCounts:"includesCache",attempts:3,timed:3,elapsedMs:1000,derived:0,quotaSignals:0,rateSignals:1,input:{samples:3,tokens:100},output:{samples:2,tokens:20},cacheRead:{samples:1,tokens:10},cacheWrite:{samples:0,tokens:null}}]},
  planApprovalWaitSeconds:{n:1,min:60,median:60,p90:60,max:60},fileApprovalWait:{tasks:1,ms:2000},comparisons:{totalGroups:0,ungrouped:7,groups:[]},
  interventions:{since:"2026-12-01T00:00:00Z",closedTasks:6,counted:4,partialHistory:2,lostEvents:1,unverified:0,stillOpen:1,total:6,perTask:{mean:1.5,median:1,max:3,withNone:1},
    byKind:kinds({commandApproval:2,deliveryAction:1,commandRejection:1,steering:2}),excluded:{commandAutomatic:4,commandExpired:0,deliveryQuery:2,automaticNote:1},commandWait:{tasks:1,ms:95000}},
  providers:[{provider:"claude",tasks:5,accepted:3,steps:9},{provider:"codex",tasks:2,accepted:1,steps:3}],multiProvider:2,
  departments:[{id:"d1",name:"Dev",tasks:5},{id:"d2",name:"Ops",tasks:2}]};
const outcomeTask=(id:string,over:Record<string,unknown>={})=>({id,flowId:"f-"+id,departmentId:"d1",departmentName:"Dev",title:"Task "+id,status:"done",createdAt:recent(30),finishedAt:recent(29),acceptedAt:recent(26),
  attempts:{total:2,retries:1,recorded:2},planApprovalWaitSeconds:null,fileApprovalWaitMs:null,comparisonGroup:null,
  criteria:2,reopened:false,elapsedSeconds:12000,reviewLagSeconds:3600,agentMs:null,steps:{ran:2,timed:1},providers:[{provider:"claude",steps:1},{provider:"codex",steps:1}],
  interventions:{total:2,byKind:kinds({commandApproval:1,steering:1}),complete:true,coverage:"complete"},firstReview:"first",...over});

async function mockOutcomes(page:Page,options:{summary?:unknown;status?:number}={}){
  const requests:string[]=[];
  await page.route("**/api/dashboard/outcomes**",route=>{
    const url=new URL(route.request().url());
    requests.push(url.pathname+url.search);
    if(options.status)return route.fulfill({status:options.status,body:"boom"});
    if(url.pathname.endsWith("/tasks")){
      const filter=url.searchParams.get("filter");const offset=Number(url.searchParams.get("offset"));
      const items=filter==="retried"?[outcomeTask("retry",{attempts:{total:2,recorded:2,retries:1}})]:filter==="accepted"?[outcomeTask("a1"),outcomeTask("a2",{reopened:false,interventions:{total:0,byKind:kinds(),complete:true,coverage:"complete"}})]:filter==="partial"?[outcomeTask("old",{acceptedAt:null,interventions:{total:1,byKind:kinds({commandApproval:1}),complete:false,coverage:"lostEvents"}})]:[outcomeTask("w1",{acceptedAt:null,reopened:true,elapsedSeconds:null})];
      return route.fulfill({contentType:"application/json",body:JSON.stringify({items:offset?[]:items,total:items.length,offset,limit:10,hasMore:false,truncated:false,filter})});
    }
    return route.fulfill({contentType:"application/json",body:JSON.stringify(options.summary??outcomes)});
  });
  return requests;
}

test("work outcomes show the period's denominators, say what is partial, and never turn unknown into zero",async({page},testInfo)=>{
  await mock(page);const requests=await mockOutcomes(page);await open(page);
  const section=page.getByRole("region",{name:"Work outcomes"});
  await expect(section.getByRole("heading",{name:/Period summary/})).toBeVisible();
  await expect(section.getByRole("button",{name:/Accepted 3 \/ 5/})).toBeVisible();
  await section.screenshot({path:"evidencias/outcomes-overview.png"});
  await section.getByRole("button",{name:"Quality"}).click();
  await page.setViewportSize({width:1440,height:1400});
  await section.screenshot({path:"evidencias/outcomes-quality.png"});
  const time=section.getByRole("article").filter({hasText:"Time to acceptance"});
  await expect(time).toContainText("3 h 20 min");
  await expect(time).toContainText("3 of 5 tasks with criteria");
  await expect(time).not.toContainText("9 out of 10");
  await expect(time.getByText("Agent time").locator("..")).toContainText("—");
  const interventions=section.getByRole("article").filter({hasText:"Human interventions"});
  await expect(interventions).toContainText("1.5");
  await expect(interventions).toContainText("Across 4 closed tasks with a complete history");
  await expect(interventions).toContainText("Recorded wait on command approvals: 1 min 35 s");
  await expect(interventions.locator("dl > div").filter({hasText:"Approvals"})).toContainText("3");
  await expect(interventions.locator("dl > div").filter({hasText:"Rejections"})).toContainText("1");
  await expect(interventions.locator("dl > div").filter({hasText:"Corrections"})).toContainText("2");
  const coverage=section.getByRole("region",{name:"Data coverage"});
  await coverage.locator("summary").click();
  await expect(coverage).toContainText("2 tasks have no acceptance criteria");
  await expect(coverage).toContainText("1 closed task started before interventions were recorded");
  await expect(coverage).toContainText("In 1 closed task the record of one of your decisions could not be saved");
  await expect(coverage).toContainText("In 1 accepted task a step did not keep its duration");
  await expect(coverage).toContainText("before recording began");
  expect(requests[0]).toContain("days=30");
  await section.getByLabel("Tasks started in").selectOption("all");
  await expect.poll(()=>requests.some(r=>r==="/api/dashboard/outcomes")).toBe(true);
  await section.getByLabel("Tasks of department").selectOption("d2");
  await expect.poll(()=>requests.some(r=>r.includes("department=d2"))).toBe(true);
  await section.scrollIntoViewIfNeeded();
  await page.screenshot({path:testInfo.outputPath("work-outcomes.png")});
});

test("outcome details show usage coverage and save an optional comparison label",async({page})=>{
  await mock(page);await mockOutcomes(page);await open(page);
  const section=page.getByRole("region",{name:"Work outcomes"});
  await section.getByRole("button",{name:"Execution"}).click();
  await expect(section.getByText("3 / 4",{exact:true})).toBeVisible();
  await expect(section.getByText("Input includes cache.")).toBeVisible();
  await expect(section.getByText("Rate signals",{exact:true})).toBeVisible();
  await section.getByText("Approval waits",{exact:true}).click();
  await expect(section.getByText("Plan proposal to approval")).toBeVisible();
  await section.getByRole("button",{name:"All tasks"}).click();
  const row=section.getByRole("listitem").filter({hasText:"Task w1"});
  await row.getByText("Label for comparison").click();
  await row.getByLabel("Comparable group (optional)").fill("Fix tests");
  const posted=page.waitForRequest(r=>new URL(r.url()).pathname==="/api/dashboard/outcomes/group"&&r.method()==="POST");
  await page.route("**/api/dashboard/outcomes/group",r=>r.fulfill({contentType:"application/json",body:'{"ok":true}'}));
  await row.getByRole("button",{name:"Save",exact:true}).click();
  expect((await posted).postDataJSON()).toMatchObject({label:"Fix tests"});
});

test("work outcomes list the tasks behind a figure on demand, page by page, and open one",async({page})=>{
  await mock(page);const requests=await mockOutcomes(page);await open(page);
  const section=page.getByRole("region",{name:"Work outcomes"});
  await expect(section.getByRole("heading",{name:"Tasks behind the figure"})).toHaveCount(0);
  expect(requests.filter(r=>r.includes("/tasks"))).toHaveLength(0);
  await section.getByRole("button",{name:"See accepted tasks"}).click();
  await expect(section.getByRole("heading",{name:"Tasks behind the figure"})).toBeFocused();
  const rows=section.getByRole("listitem").filter({hasText:/Task a/});
  await expect(rows).toHaveCount(2);
  await section.getByRole("button",{name:"With retries",exact:true}).hover();
  await section.getByRole("dialog").screenshot({path:"evidencias/outcomes-tasks.png",animations:"disabled"});
  await expect(rows.first()).toContainText("3 h 20 min");
  await expect(rows.first()).toContainText("1 approval, 1 correction");
  await expect(rows.first()).toContainText("1 of 2 steps with a duration");
  await expect(rows.last()).toContainText("None");
  await expect(section.getByText("Showing 2 of 2")).toBeVisible();
  await section.getByRole("group",{name:"Tasks behind the figure"}).getByRole("button",{name:"Incomplete history"}).click();
  await expect(section.getByText("a decision could not be recorded, at least 1")).toBeVisible();
  await section.getByRole("group",{name:"Tasks behind the figure"}).getByRole("button",{name:"Awaiting acceptance",exact:true}).click();
  await expect(section.getByText("Reopened: an earlier verdict is no longer valid")).toBeVisible();
  const department=await page.evaluate(async()=>((await (await fetch("/api/departments/active")).json()) as {departmentId:string}).departmentId);
  await page.route("**/api/dashboard/outcomes/tasks**",route=>route.fulfill({contentType:"application/json",body:JSON.stringify({items:[outcomeTask("real",{departmentId:department})],total:1,offset:0,limit:10,hasMore:false,truncated:false,filter:"accepted"})}));
  await section.getByRole("group",{name:"Tasks behind the figure"}).getByRole("button",{name:"Accepted",exact:true}).click();
  const detail=page.waitForRequest(req=>new URL(req.url()).pathname===`/api/departments/${department}/tasks/real`);
  await section.getByRole("button",{name:/Open task/}).click();
  await detail;
  await expect(page.getByRole("heading",{name:"Dashboard",level:2})).toBeHidden();
});

test("work outcomes keep the last data on a failed refresh, and an empty period says so",async({page})=>{
  await mock(page);
  let fail=false;let empty=false;
  await page.route("**/api/dashboard/outcomes?**",route=>fail?route.fulfill({status:500,body:"boom"}):route.fulfill({contentType:"application/json",body:JSON.stringify(empty?{...outcomes,tasks:{...outcomes.tasks,started:0,withCriteria:0,withoutCriteria:0,accepted:0,awaiting:0}}:outcomes)}));
  await open(page);
  const section=page.getByRole("region",{name:"Work outcomes"});
  await expect(section).toContainText("3 h 20 min");
  fail=true;
  await section.getByRole("button",{name:"Refresh outcomes"}).click();
  await expect(section.getByRole("alert")).toContainText("The outcomes could not be calculated. Showing the last available data.");
  await expect(section).toContainText("3 h 20 min");
  fail=false;empty=true;
  await section.getByRole("button",{name:"Refresh outcomes"}).click();
  await expect(section.getByRole("alert")).toHaveCount(0);
  await expect(section).toContainText("No task started in this period.");
  await expect(section.getByRole("button",{name:"See accepted tasks"})).toHaveCount(0);
});

test("with nothing accepted and no complete history, work outcomes show no invented numbers",async({page})=>{
  await mock(page);
  const bare={...outcomes,tasks:{...outcomes.tasks,accepted:0,withCriteria:0,withoutCriteria:3,awaiting:0,started:3},
    acceptance:{...outcomes.acceptance,elapsedSeconds:null,reviewLagSeconds:null,excluded:{withoutCriteria:3,awaiting:0,inconsistentDates:0},agentTimeMissing:0},
    interventions:{...outcomes.interventions,counted:0,perTask:null,total:0,byKind:kinds(),partialHistory:3,lostEvents:0,unverified:0}};
  await mockOutcomes(page,{summary:bare});await open(page);
  const section=page.getByRole("region",{name:"Work outcomes"});
  await expect(section).toContainText("No task was accepted in this period yet");
  await expect(section).toContainText("Intervention average unavailable");
  await expect(section.getByRole("button",{name:"See accepted tasks"})).toHaveCount(0);
});

test("work outcomes are usable by keyboard in a narrow dark Spanish dashboard",async({page},testInfo)=>{
  await page.setViewportSize({width:420,height:850});
  await page.addInitScript(()=>{localStorage.setItem("department-theme","dark");localStorage.setItem("department-language","es")});
  await mock(page);await mockOutcomes(page);
  await page.goto("/?token=playwright-fixture-token-not-a-secret");
  await page.getByRole("button",{name:"Abrir el dashboard"}).click();
  const section=page.getByRole("region",{name:"Resultados del trabajo"});
  await expect(section).toContainText("3 h 20 min");
  await expect(section).toContainText("Mediana");
  await page.setViewportSize({width:420,height:1250});
  await section.screenshot({path:"evidencias/outcomes-narrow.png"});
  await page.setViewportSize({width:420,height:900});
  expect(await section.evaluate(el=>el.scrollWidth<=el.clientWidth+1)).toBe(true);
  await section.getByRole("button",{name:"Ver tareas aceptadas"}).focus();
  await page.keyboard.press("Enter");
  await expect(section.getByRole("heading",{name:"Tareas detrás de la cifra"})).toBeFocused();
  await expect(section.getByRole("button",{name:"Aceptadas",exact:true})).toHaveAttribute("aria-pressed","true");
  expect(await section.evaluate(el=>el.scrollWidth<=el.clientWidth+1)).toBe(true);
  const dialog=section.getByRole("dialog");
  await expect(dialog.getByRole("listitem")).toHaveCount(2);
  expect(await dialog.evaluate(el=>el.scrollWidth<=el.clientWidth+1)).toBe(true);
  await dialog.screenshot({path:"evidencias/outcomes-detail-dark-420.png"});
  await dialog.screenshot({path:testInfo.outputPath("work-outcomes-es-dark-narrow.png")});
});

test("partial and missing coverage stay understandable in a dark 420 px dashboard",async({page})=>{
  const evidence=process.env.SHEANSUKE_EVIDENCE_DIR??"evidencias";
  await page.setViewportSize({width:420,height:850});
  await page.addInitScript(()=>{localStorage.setItem("department-theme","dark")});
  await mock(page);
  const bare={...outcomes,tasks:{...outcomes.tasks,accepted:0,withCriteria:0,withoutCriteria:3,awaiting:0,started:3},
    acceptance:{...outcomes.acceptance,elapsedSeconds:null,reviewLagSeconds:null,excluded:{withoutCriteria:3,awaiting:0,inconsistentDates:0},agentTimeMissing:0},
    interventions:{...outcomes.interventions,counted:0,perTask:null,total:0,byKind:kinds(),partialHistory:2,lostEvents:1,unverified:1}};
  let summary:unknown=outcomes;
  await page.route("**/api/dashboard/outcomes**",route=>{
    const url=new URL(route.request().url());
    if(url.pathname.endsWith("/tasks"))return route.fulfill({contentType:"application/json",body:JSON.stringify({items:[outcomeTask("lost",{acceptedAt:null,elapsedSeconds:null,interventions:{total:1,byKind:kinds({commandApproval:1}),complete:false,coverage:"lostEvents"}})],total:1,offset:0,limit:10,hasMore:false,truncated:false,filter:"partial"})});
    return route.fulfill({contentType:"application/json",body:JSON.stringify(summary)});
  });
  await open(page);
  const section=page.getByRole("region",{name:"Work outcomes"});
  const coverage=section.getByRole("region",{name:"Data coverage"});
  await coverage.locator("summary").click();
  await expect(coverage).toContainText("the record of one of your decisions could not be saved");
  await coverage.getByRole("button",{name:"Incomplete history"}).first().click();
  await expect(section.getByText("a decision could not be recorded, at least 1")).toBeVisible();
  expect(await section.evaluate(el=>el.scrollWidth<=el.clientWidth+1)).toBe(true);
  await section.getByRole("button",{name:"Close list"}).click();
  await section.screenshot({path:`${evidence}/work-outcomes-partial-dark-420.png`});
  summary=bare;
  await section.getByRole("button",{name:"Refresh outcomes"}).click();
  await expect(section).toContainText("Intervention average unavailable");
  await expect(section).toContainText("No task was accepted in this period yet");
  expect(await section.evaluate(el=>el.scrollWidth<=el.clientWidth+1)).toBe(true);
  await expect(coverage).toContainText("Whether a decision of yours is missing could not be checked for 1 closed task");
  await section.screenshot({path:`${evidence}/work-outcomes-no-data-dark-420.png`});
});

test("outcomes keep context when exploring retries and comparable providers",async({page})=>{
  await page.setViewportSize({width:900,height:1250});
  await mock(page);
  const providers=["codex","claude"].map(provider=>({provider,tasks:1,withCriteria:1,accepted:1,acceptanceSeconds:{n:1,median:180},retries:0,interventions:1,interventionTasks:1}));
  await mockOutcomes(page,{summary:{...outcomes,comparisons:{ungrouped:5,totalGroups:1,groups:[{label:"Fix tests",tasks:2,excluded:0,providers}]}}});
  await open(page);
  const panel=page.getByRole("region",{name:"Work outcomes"});
  const retry=panel.getByRole("button",{name:/With retries 1/});
  await retry.hover();
  await panel.screenshot({path:"evidencias/outcomes-hover.png",animations:"disabled"});
  const position=()=>panel.evaluate(el=>el.getBoundingClientRect().top);
  const before=await position();
  await retry.click();
  await expect(panel.locator("dt",{hasText:"Retries"}).locator("..")).toContainText("1");
  expect(await position()).toBeCloseTo(before,0);
  await page.keyboard.press("Escape");
  await expect(retry).toBeFocused();
  expect(await position()).toBeCloseTo(before,0);
  await panel.getByRole("button",{name:"Providers",exact:true}).click();
  await expect(panel.getByText("Fix tests",{exact:true})).toBeVisible();
  await panel.screenshot({path:"evidencias/outcomes-providers.png"});
  await panel.getByRole("button",{name:"Execution",exact:true}).click();
  await expect(panel.getByText("Rate signals",{exact:true})).toBeVisible();
  await panel.screenshot({path:"evidencias/outcomes-execution.png"});
});
