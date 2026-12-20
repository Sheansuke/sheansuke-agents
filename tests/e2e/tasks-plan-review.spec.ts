import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

// A coordinator's draft plan can be reviewed and decided from the Tasks (board card -> detail), with the SAME plan card as the chat.
// Planning runs in simulated mode ("[sim:plan]"): no provider is called.
const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const uiToken="playwright-fixture-token-not-a-secret";
const evidence=join(fileURLToPath(new URL("../..",import.meta.url)),"evidencias");
let api:APIRequestContext;
const longTitle="Beta plan to review the complete project and confirm all acceptance criteria in a separate worktree before delivery";
const made={alpha:"",beta:"",alphaChat:"",betaChat:""};

async function apiJson<T>(path:string,init?:Parameters<APIRequestContext["fetch"]>[1]):Promise<T>{
  const response=await api.fetch(path,init);
  if(!response.ok())throw new Error(`E2E setup failed (${response.status()}): ${path} ${await response.text()}`);
  return response.json() as Promise<T>;
}
/** No provider is reachable; the flow state of every department gets a risk added, because a simulated plan has none. */
async function isolateProviders(page:Page){
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if(url.origin!==origin)return route.abort();
    if(url.pathname==="/api/providers")return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname==="/api/chat"||url.pathname==="/api/chat/steer")return route.fulfill({status:503,body:"Provider calls are disabled in Playwright."});
    if(/^\/api\/departments\/[^/]+\/flow$/.test(url.pathname)){
      const response=await route.fetch();const body=await response.json() as {coordinator?:{plan?:{risks?:string[]}|null}};
      if(body.coordinator?.plan)body.coordinator.plan.risks=["The simulated agents may overwrite each other's files"];
      return route.fulfill({response,json:body});
    }
    if(/^\/api\/departments\/[^/]+\/tasks\/[^/]+$/.test(url.pathname)){
      const response=await route.fetch();const body=await response.json() as {task:{title:string};plan?:{risks?:string[]}|null};
      // Simulated plans cap their generated goal at 80 characters. Exercise a full detail response.
      if(body.task.title.startsWith("Beta plan to review"))body.task.title=longTitle;
      if(body.plan)body.plan.risks=["The simulated agents may overwrite each other's files"];
      return route.fulfill({response,json:body});
    }
    return route.continue();
  });
}
/** A department with a coordinator, one working agent and a general chat (made while it is the active department). */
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
/** The coordinator drafts a plan (simulated) and the test waits until it is a draft. */
async function draft(departmentId:string,conversationId:string,request:string){
  await apiJson("/api/flow/planMessage",{method:"POST",data:{departmentId,conversationId,text:`[sim:plan] ${request}`,references:[],mode:"simulated",language:"en"}});
  await expect.poll(async()=>(await apiJson<{coordinator?:{plan?:{status:string;goal:string}|null}}>(`/api/departments/${departmentId}/flow`)).coordinator?.plan?.status,{timeout:15_000}).toBe("draft");
}
const column=(page:Page,id:string)=>page.locator(`.tkb-column.is-${id}`);
const card=(page:Page,id:string,title:string)=>column(page,id).locator(".tkb-card",{hasText:title});
const drawerOf=(page:Page)=>page.getByRole("complementary",{name:"Tasks"});
async function openBoard(page:Page,extra?:()=>Promise<void>){
  await isolateProviders(page);
  await page.addInitScript(()=>localStorage.setItem("tasks-view","board"));
  if(extra)await extra();
  await page.goto("/?token="+uiToken);
  await page.getByRole("button",{name:"Open the department's tasks"}).click();
}

test.describe.serial("Tasks: review a drafted plan",()=>{
  test.beforeAll(async()=>{
    api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":uiToken}});
    const alpha=await department("Plan Alpha","PlanAna");
    await draft(alpha.id,alpha.chat,"Alpha plan to review");
    const beta=await department("Plan Beta","PlanBeto");
    await draft(beta.id,beta.chat,"Beta plan to review");
    Object.assign(made,{alpha:alpha.id,beta:beta.id,alphaChat:alpha.chat,betaChat:beta.chat});
    await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:alpha.id}});
  });
  test.afterAll(async()=>{await api?.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});await api?.dispose()});

  test("a card in To approve only offers 'Review and approve'; the detail has the plan, its risks and the four actions, and they work",async({page})=>{
    let loads=0;page.on("load",()=>{loads+=1});
    await openBoard(page);
    const drawer=drawerOf(page);
    const mine=card(page,"approve","Alpha plan to review");
    await expect(mine).toBeVisible();
    // One action on the card, and it is not the approval itself.
    await expect(mine.getByRole("button",{name:"Review and approve"})).toBeVisible();
    await expect(mine.getByRole("button",{name:"Approve and start"})).toHaveCount(0);
    await expect(mine.locator("button")).toHaveCount(2);
    await mine.getByRole("button",{name:"Review and approve"}).click();

    const detail=drawer.locator(".tk-detail");
    const plan=detail.locator(".plan-card.is-tasks.is-draft");
    await expect(plan).toBeVisible();
    await expect(plan).toContainText("Alpha plan to review");
    await expect(plan).toContainText("PlanAna");
    const risks=detail.locator("details").filter({has:page.locator("summary",{hasText:/^Potential risks/})});
    await expect(risks).toHaveCount(1);
    await expect(risks.getByText(/These may not have occurred/)).toBeVisible();
    await expect(risks.getByRole("listitem")).toBeVisible();
    for(const name of ["Approve and start","Edit tasks","Ask for changes","Discard"])await expect(plan.getByRole("button",{name,exact:true})).toBeVisible();
    // The chat's own card stays the one the chat reveals (the Tasks one is marked).
    await expect(page.locator(".plan-card.is-draft:not(.is-tasks)")).toHaveCount(1);
    await page.screenshot({path:join(evidence,"tasks-plan-review-light.png")});

    await expect(plan.locator(".plan-head")).toHaveCSS("position","static");
    const viewport=page.viewportSize()!;
    await page.setViewportSize({width:1100,height:620});
    await risks.locator("summary").press("Enter");
    await expect(risks.getByRole("list")).toBeHidden();
    await risks.locator("summary").press("Enter");
    const scroller=drawer.locator(".tk-body");
    await scroller.evaluate(el=>el.scrollTop=el.scrollHeight);
    await expect.poll(()=>scroller.evaluate(el=>el.scrollTop)).toBeGreaterThan(0);
    await expect.poll(()=>plan.locator(".plan-head").evaluate(el=>{
      const box=el.getBoundingClientRect();
      const header=el.closest(".tk-detail")!.querySelector('[role="tablist"]')!.parentElement!;
      const bounds=header.getBoundingClientRect();
      const y=Math.min(bounds.bottom-4,Math.max(bounds.top+4,box.top+8));
      return header.contains(document.elementFromPoint(box.left+12,y));
    })).toBe(true);
    await page.screenshot({path:join(evidence,"tasks-summary-scrolled.png")});
    await page.setViewportSize(viewport);
    // Edit the tasks from here: the same editor and the same engine call as the chat.
    await plan.getByRole("button",{name:"Edit tasks",exact:true}).click();
    await plan.getByLabel("Task of PlanAna").fill("Edited from the Tasks detail");
    await plan.getByRole("button",{name:"Save changes"}).click();
    await expect(plan).toContainText("Edited from the Tasks detail");
    await expect(page.locator(".plan-card.is-draft:not(.is-tasks)")).toContainText("Edited from the Tasks detail");

    // Ask for changes: the drawer covers the chat, so it closes and the message box gets the cursor.
    await plan.getByRole("button",{name:"Ask for changes",exact:true}).click();
    await expect(drawer).toBeHidden();
    await expect(page.locator(".composer-input textarea")).toBeFocused();
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    await expect(plan).toBeVisible();

    // Approve and start: the task leaves "To approve" and runs, with no reload.
    await plan.getByRole("button",{name:"Approve and start",exact:true}).click();
    await expect(plan).toHaveCount(0);
    await expect(detail.locator(".tk-step").first()).toContainText("PlanAna",{timeout:10_000});
    await expect.poll(async()=>(await apiJson<{flow:{status:string}|null}>(`/api/departments/${made.alpha}/flow`)).flow?.status).toMatch(/running|done/);
    const toggle=risks.locator("summary");
    await expect(toggle).toContainText("Potential risks");
    await toggle.scrollIntoViewIfNeeded();
    await expect(risks.getByRole("listitem")).toBeVisible();
    await risks.screenshot({path:join(evidence,"tasks-plan-risks.png")});
    await toggle.press("Enter");
    await expect(risks.getByRole("list")).toBeHidden();
    await drawer.getByRole("button",{name:"Back to the board"}).click();
    await expect(card(page,"approve","Alpha plan to review")).toHaveCount(0);
    await expect(page.locator(".tkb-column.is-running, .tkb-column.is-done").locator(".tkb-card",{hasText:"Alpha plan to review"})).toBeVisible({timeout:15_000});
    expect(loads,"the page never reloaded").toBe(1);
  });

  test("another department's plan switches to it first, then shows the same actions (dark mode, narrow window); Discard closes it",async({page})=>{
    await openBoard(page,()=>page.addInitScript(()=>localStorage.setItem("department-theme","dark")));
    const drawer=drawerOf(page);
    const other=card(page,"approve","Beta plan to review");
    await expect(other).toBeVisible();
    await expect(other.getByRole("button",{name:"Review and approve"})).toHaveAttribute("title",/Switches to that department/);
    await other.getByRole("button",{name:"Review and approve"}).click();
    await expect.poll(async()=>(await apiJson<{departmentId:string}>("/api/departments/active")).departmentId).toBe(made.beta);
    const plan=drawer.locator(".tk-detail .plan-card.is-tasks.is-draft");
    await expect(plan).toBeVisible({timeout:10_000});
    await expect(plan).toContainText("PlanBeto");
    await expect(drawer.locator(".tk-heading small")).toContainText("Plan Beta");
    await page.waitForTimeout(300);
    await page.screenshot({path:join(evidence,"tasks-plan-review-dark.png")});

    await page.setViewportSize({width:520,height:900});
    const heading=drawer.getByRole("heading",{name:longTitle,exact:true});
    await expect(heading).toBeVisible();
    expect(await heading.evaluate(el=>el.scrollWidth<=el.clientWidth+1&&el.scrollHeight<=el.clientHeight+1)).toBe(true);
    for(const name of ["Approve and start","Edit tasks","Ask for changes","Discard"])await expect(plan.getByRole("button",{name,exact:true})).toBeVisible();
    const overflow=await drawer.evaluate(el=>el.scrollWidth-el.clientWidth);
    expect(overflow,"no horizontal scroll in the drawer").toBeLessThanOrEqual(1);
    await expect.poll(async()=>{const bounds=await plan.boundingBox();return bounds?bounds.x+bounds.width:Infinity},{message:"the entire plan card stays visible after resizing"}).toBeLessThanOrEqual(520);
    await drawer.locator(".tk-body").evaluate(el=>el.scrollTop=0);
    await page.screenshot({path:join(evidence,"tasks-plan-review-narrow-dark.png")});

    await plan.getByRole("button",{name:"Discard",exact:true}).click();
    await plan.getByRole("button",{name:"Yes, discard"}).click();
    await expect(plan).toHaveCount(0);
    await drawer.getByRole("button",{name:"Back to the board"}).click();
    await page.getByRole("tab",{name:/Closed/}).click();
    await expect(card(page,"closed","Beta plan to review")).toHaveCount(1);
  });
});
