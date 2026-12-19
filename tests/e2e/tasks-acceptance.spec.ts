import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

// Acceptance criteria + evidence + human review in Tasks. Everything here is SIMULATED: planning uses "[sim:plan]", the agent's statements use
// "[sim:criteria]" (no provider is called, no file is written, no command runs). The evidence-rich screenshots intercept the read-only
// acceptance response with fixture data, because simulated agents record no files or commands; the engine rules for linking, stale evidence and
// invalid evidence are covered by Rust tests (modules/tasks/acceptance.rs), not by this spec.
const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const uiToken="playwright-fixture-token-not-a-secret";
const evidence=process.env.SHEANSUKE_EVIDENCE_DIR??join(fileURLToPath(new URL("../..",import.meta.url)),"evidencias","acceptance-review");
let api:APIRequestContext;
const made={id:"",chat:""};

async function apiJson<T>(path:string,init?:Parameters<APIRequestContext["fetch"]>[1]):Promise<T>{
  const response=await api.fetch(path,init);
  if(!response.ok())throw new Error(`E2E setup failed (${response.status()}): ${path} ${await response.text()}`);
  return response.json() as Promise<T>;
}
async function isolateProviders(page:Page){
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if(url.origin!==origin)return route.abort();
    if(url.pathname==="/api/providers")return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname==="/api/chat"||url.pathname==="/api/chat/steer")return route.fulfill({status:503,body:"Provider calls are disabled in Playwright."});
    return route.continue();
  });
}
async function department(name:string,worker:string){
  const created=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name}});
  await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:created.id}});
  const coordinator=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:`${worker} Lead`,provider:"codex",departmentId:created.id}});
  const agent=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:worker,provider:"claude",departmentId:created.id}});
  await apiJson("/api/flow/setCoordinator",{method:"POST",data:{departmentId:created.id,agentId:coordinator.id}});
  await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId:created.id,stages:[[agent.id]]}});
  await apiJson("/api/flow/setCoordinatorEnabled",{method:"POST",data:{departmentId:created.id,enabled:true}});
  const chat=await apiJson<{id:string}>("/api/chat/conversations",{method:"POST",data:{kind:"general",agent:null,title:"Plans"}});
  return {id:created.id,chat:chat.id};
}
const drawerOf=(page:Page)=>page.getByRole("complementary",{name:"Tasks"});
async function openTasks(page:Page,theme?:"dark"){
  await isolateProviders(page);
  await page.addInitScript(()=>localStorage.setItem("tasks-view","board"));
  if(theme)await page.addInitScript(()=>localStorage.setItem("department-theme","dark"));
  await page.goto("/?token="+uiToken);
  await page.getByRole("button",{name:"Open the department's tasks"}).click();
}
const TITLE="Acceptance lab report";

test.describe.serial("Tasks: acceptance criteria, evidence and human review",()=>{
  test.beforeAll(async()=>{
    api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":uiToken}});
    const dept=await department("Acceptance Lab","Acai");
    Object.assign(made,dept);
    await apiJson("/api/flow/planMessage",{method:"POST",data:{departmentId:dept.id,conversationId:dept.chat,text:`[sim:plan] [sim:criteria] ${TITLE}`,references:[],mode:"simulated",language:"en"}});
    await expect.poll(async()=>(await apiJson<{coordinator?:{plan?:{status:string}|null}}>(`/api/departments/${dept.id}/flow`)).coordinator?.plan?.status,{timeout:15_000}).toBe("draft");
  });
  test.afterAll(async()=>{await api?.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});await api?.dispose()});

  test("the user edits the proposed criteria in the draft, approves them with the plan and reviews them afterwards",async({page})=>{
    await openTasks(page);
    const drawer=drawerOf(page);
    await drawer.locator(".tkb-card",{hasText:TITLE}).getByRole("button",{name:"Review and approve"}).click();
    const plan=drawer.locator(".tk-detail .plan-card.is-tasks.is-draft");
    await expect(plan).toBeVisible();
    // The coordinator proposed three criteria; they are shown with the plan.
    await expect(plan.getByText("Acceptance criteria")).toBeVisible();
    await expect(plan.locator("details", {hasText:"Acceptance criteria"}).locator("li")).toHaveCount(3);
    await page.screenshot({path:join(evidence,"01-plan-criteria-light.png")});
    // Edit: reword the first, remove the third, add a new one.
    await plan.getByRole("button",{name:"Edit tasks",exact:true}).click();
    const editor=plan.getByRole("group",{name:"Acceptance criteria"});
    await expect(editor.getByLabel(/^Criterion \d$/)).toHaveCount(3);
    await editor.getByRole("textbox",{name:"Criterion 1",exact:true}).fill("The delivery answers the user's question with sources");
    await editor.getByRole("button",{name:"Remove criterion 3"}).click();
    await editor.getByRole("button",{name:"Add criterion"}).click();
    await editor.getByRole("textbox",{name:"Criterion 3",exact:true}).fill("A README explains how to check it");
    await page.screenshot({path:join(evidence,"02-plan-criteria-editor-light.png")});
    await plan.getByRole("button",{name:"Save changes"}).click();
    await expect(plan.locator("details",{hasText:"Acceptance criteria"})).toContainText("A README explains how to check it");
    await expect(plan.locator("details",{hasText:"Acceptance criteria"})).not.toContainText("How to verify it is documented");
    // The engine kept the ids of the two criteria it already had.
    const saved=await apiJson<{coordinator:{plan:{criteria:{id:string;text:string;version:number}[]}}}>(`/api/departments/${made.id}/flow`);
    expect(saved.coordinator.plan.criteria.map(c=>c.text)).toEqual(["The delivery answers the user's question with sources","There is a result file that can be opened","A README explains how to check it"]);
    expect(saved.coordinator.plan.criteria[0].version,"rewording raises the version").toBe(2);
    // Approve: the simulated agent runs and states its position on the first two criteria.
    await plan.getByRole("button",{name:"Approve and start",exact:true}).click();
    await expect.poll(async()=>(await apiJson<{flow:{status:string}|null}>(`/api/departments/${made.id}/flow`)).flow?.status,{timeout:20_000}).toBe("done");
    await drawer.getByRole("button",{name:"Back to the board"}).click();
    await drawer.locator(".tkb-card",{hasText:TITLE}).locator(".tkb-card-main").click();
    const tabs=drawer.getByRole("tablist",{name:"Task detail"});
    await expect(tabs.getByRole("tab",{name:/Acceptance/})).toContainText("3");
    await tabs.getByRole("tab",{name:/Acceptance/}).click();
    const panel=drawer.getByRole("tabpanel",{name:/Acceptance/});
    // Execution is done, acceptance is NOT: nothing was reviewed, so every criterion is pending, whatever the agent stated.
    await expect(panel.getByText("0 met · 0 not met · 3 pending")).toBeVisible();
    const list=panel.getByRole("list",{name:"Acceptance criteria"});
    await expect(list.getByRole("button")).toHaveCount(3);
    await expect(list.getByRole("button").nth(0)).toContainText("Pending");
    await expect(list.getByRole("button").nth(0)).toContainText("Agent says it is met");
    await expect(list.getByRole("button").nth(1)).toContainText("Agent says it is not met");
    await expect(list.getByRole("button").nth(2)).toContainText("No evidence recorded");
    await expect(list.getByRole("button").nth(0)).toContainText("No evidence recorded");
    await page.screenshot({path:join(evidence,"03-acceptance-list-light.png")});
    // Inspect the first criterion: the statement is shown as a statement, and the missing evidence says "Pending".
    await list.getByRole("button").nth(0).click();
    const inspector=panel.getByRole("complementary",{name:"Criterion details"});
    await expect(inspector).toContainText("Criterion 1");
    await expect(inspector.getByText("Simulated statement")).toBeVisible();
    await expect(inspector.getByText("Pending: no recorded evidence is linked to this criterion.")).toBeVisible();
    // Review: mark met with a note; it is saved by the engine and survives a reload.
    await inspector.getByLabel("Review note (optional)").fill("Checked the delivery by hand");
    await inspector.getByRole("button",{name:"Mark as met"}).click();
    await expect(inspector.getByText("Review saved.")).toBeVisible();
    await expect(panel.getByText("1 met · 0 not met · 2 pending")).toBeVisible();
    await expect(list.getByRole("button").nth(0)).toContainText("Met");
    await list.getByRole("button").nth(1).click();
    await inspector.getByRole("button",{name:"Mark as not met"}).click();
    await expect(panel.getByText("1 met · 1 not met · 1 pending")).toBeVisible();
    // A task's execution status did not change by reviewing.
    expect((await apiJson<{flow:{status:string}}>(`/api/departments/${made.id}/flow`)).flow.status).toBe("done");
    await page.screenshot({path:join(evidence,"04-acceptance-reviewed-light.png")});
    // Filters and the empty filter state.
    await panel.getByRole("button",{name:/^Met \(1\)/}).click();
    await expect(list.getByRole("button")).toHaveCount(1);
    await panel.getByRole("button",{name:/^No evidence/}).click();
    await expect(list.getByRole("button")).toHaveCount(3);
    await panel.getByRole("button",{name:/^All/}).click();
    // Request a correction for the criterion that is not met: the chat's message box gets a ready message; nothing is sent.
    await inspector.getByLabel("Review note (optional)").fill("The sources are missing");
    await inspector.getByRole("button",{name:"Request correction"}).click();
    await expect(drawer).toBeHidden();
    const box=page.locator(".composer-input textarea");
    await expect(box).toBeFocused();
    await expect(box).toHaveValue(/Acceptance criterion 2: “There is a result file that can be opened”[\s\S]*Reason: The sources are missing/);
    // Reload (a restart of the page): reviews persist, in the engine.
    await page.reload();
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    await drawer.locator(".tkb-card",{hasText:TITLE}).locator(".tkb-card-main").click();
    await drawer.getByRole("tab",{name:/Acceptance/}).click();
    await expect(drawer.getByText("1 met · 1 not met · 1 pending")).toBeVisible();
  });

  test("keyboard: tabs reach Acceptance, criteria are buttons and the review is a labelled group",async({page})=>{
    await openTasks(page);
    const drawer=drawerOf(page);
    await drawer.locator(".tkb-card",{hasText:TITLE}).locator(".tkb-card-main").click();
    const tabs=drawer.getByRole("tablist",{name:"Task detail"});
    await tabs.getByRole("tab",{name:/Summary/}).focus();
    for(let i=0;i<3;i++)await page.keyboard.press("ArrowRight");
    await expect(tabs.getByRole("tab",{name:/Acceptance/})).toBeFocused();
    await expect(tabs.getByRole("tab",{name:/Acceptance/})).toHaveAttribute("aria-selected","true");
    const panel=drawer.getByRole("tabpanel",{name:/Acceptance/});
    await panel.getByRole("list",{name:"Acceptance criteria"}).getByRole("button").first().focus();
    await page.keyboard.press("Enter");
    await expect(panel.getByRole("group",{name:"Your review"})).toBeVisible();
    await expect(panel.getByRole("heading",{name:/Criterion 1/})).toBeFocused();
  });

  test("evidence view (dark theme, fixture data): statements, recorded facts and outdated items are kept apart; a narrow window shows the detail on its own",async({page})=>{
    await openTasks(page,"dark");
    const task=await apiJson<{items:{id:string}[]}>(`/api/departments/${made.id}/tasks?filter=all&offset=0&limit=5`);
    const taskId=task.items[0].id;
    const real=await apiJson<{criteria:{id:string;number:number;text:string;version:number}[]}>(`/api/departments/${made.id}/tasks/${taskId}/acceptance`);
    const fact=(id:string,type:"file"|"command",subject:string,facts:object,stale=false,staleReason:string|null=null)=>({id,kind:"automatic",type,subject,facts,stale,staleReason});
    const fixture={supported:true,started:true,summary:{total:3,met:1,notMet:0,pending:2,withoutEvidence:1},criteria:[
      {...real.criteria[0],status:"met",review:{verdict:"met",note:"Opened it and read the sources",reviewedAt:"2026-12-19 10:30:00",stale:false,staleReason:null},agentClaim:"met",evidenceCount:2,claims:[
        {id:"c1",kind:"agentClaim",step:1,agent:"Acai",claim:"met",note:"Report saved with the sources section",createdAt:"2026-12-19 10:12:00",stale:false,staleReason:null,evidence:[
          fact("f1","file","outputs/report.md",{change:"created",step:1}),fact("f2","command","npm test",{status:"completed",exitCode:0,agent:"Acai"})]}]},
      {...real.criteria[1],status:"pending",review:null,agentClaim:"met",evidenceCount:0,claims:[
        {id:"c2",kind:"agentClaim",step:1,agent:"Acai",claim:"met",note:"I opened it",createdAt:"2026-12-19 10:13:00",stale:true,staleReason:"retried",evidence:[
          fact("f3","file","outputs/old-draft.md",{change:"edited",step:1},true,"retried")]}]},
      {...real.criteria[2],status:"pending",review:null,agentClaim:null,evidenceCount:0,claims:[]},
    ]};
    await page.route(`**/api/departments/${made.id}/tasks/${taskId}/acceptance`,route=>route.fulfill({json:fixture}));
    const drawer=drawerOf(page);
    await drawer.locator(".tkb-card",{hasText:TITLE}).locator(".tkb-card-main").click();
    await drawer.getByRole("tab",{name:/Acceptance/}).click();
    const panel=drawer.getByRole("tabpanel",{name:/Acceptance/});
    await panel.getByRole("list",{name:"Acceptance criteria"}).getByRole("button").nth(0).click();
    const inspector=panel.getByRole("complementary",{name:"Criterion details"});
    await expect(inspector.getByText("Facts recorded by the app")).toBeVisible();
    await expect(inspector.getByText("npm test")).toBeVisible();
    await expect(inspector.getByText("exit code 0")).toBeVisible();
    await expect(inspector.getByText(/does not prove the criterion is met/)).toBeVisible();
    await expect(inspector.getByText("Report saved with the sources section")).toBeVisible();
    await page.waitForTimeout(300);
    await page.screenshot({path:join(evidence,"05-acceptance-evidence-dark.png")});
    await panel.getByRole("list",{name:"Acceptance criteria"}).getByRole("button").nth(1).click();
    await expect(inspector.getByText("the step was retried afterwards").first()).toBeVisible();
    await expect(inspector.getByText("Pending: no recorded evidence is linked to this criterion.")).toBeVisible();
    await page.screenshot({path:join(evidence,"06-acceptance-stale-dark.png")});
    // Narrow window: the list and the detail take turns, with a clear Back.
    await page.setViewportSize({width:420,height:860});
    await page.waitForTimeout(300);
    await expect(inspector.getByRole("button",{name:/Back to criteria/})).toBeVisible();
    await page.screenshot({path:join(evidence,"07-acceptance-detail-narrow-dark.png")});
    await inspector.getByRole("button",{name:/Back to criteria/}).click();
    await expect(panel.getByRole("list",{name:"Acceptance criteria"})).toBeVisible();
    await expect(inspector).toBeHidden();
    expect(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth+1),"no horizontal overflow").toBe(true);
    await page.screenshot({path:join(evidence,"08-acceptance-list-narrow-dark.png")});
  });

  test("states: loading error offers Retry, and a task without criteria says so",async({page})=>{
    await openTasks(page);
    const drawer=drawerOf(page);
    const task=await apiJson<{items:{id:string}[]}>(`/api/departments/${made.id}/tasks?filter=all&offset=0&limit=5`);
    const taskId=task.items[0].id;
    let fail=true;
    await page.route(`**/api/departments/${made.id}/tasks/${taskId}/acceptance`,route=>fail?route.fulfill({status:500,body:"flow.disk"}):route.fulfill({json:{supported:true,started:true,criteria:[],summary:{total:0,met:0,notMet:0,pending:0,withoutEvidence:0}}}));
    await drawer.locator(".tkb-card",{hasText:TITLE}).locator(".tkb-card-main").click();
    await drawer.getByRole("tab",{name:/Acceptance/}).click();
    await expect(drawer.getByRole("alert").filter({hasText:"Could not load the acceptance criteria."})).toBeVisible();
    await page.screenshot({path:join(evidence,"09-acceptance-error-light.png")});
    fail=false;
    await drawer.getByRole("button",{name:"Retry"}).click();
    await expect(drawer.getByText("This plan has no acceptance criteria.")).toBeVisible();
  });
});
