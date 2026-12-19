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
