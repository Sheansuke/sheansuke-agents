import {mkdir} from "node:fs/promises";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const token="playwright-fixture-token-not-a-secret";
const repo=fileURLToPath(new URL("../..",import.meta.url));
const evidence=process.env.SHEANSUKE_EVIDENCE_DIR??join(repo,"evidencias");
let api:APIRequestContext;
const departments:string[]=[];
const agents:string[]=[];
let officeId="";
let secondOfficeId="";
let designerId="";

async function apiJson<T>(path:string,init?:Parameters<APIRequestContext["fetch"]>[1]):Promise<T>{
  const response=await api.fetch(path,init);
  if(!response.ok())throw new Error(`Fixture setup failed (${response.status()}): ${path} ${await response.text()}`);
  return response.json() as Promise<T>;
}

async function isolateProviders(page:Page){
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if(url.origin!==origin)return route.abort();
    if(url.pathname==="/api/providers"||url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))
      return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname==="/api/chat"||url.pathname==="/api/chat/steer")
      return route.fulfill({status:503,body:"Real provider calls are disabled in evidence tests."});
    return route.continue();
  });
}

test.describe.serial("virtual office interaction evidence",()=>{
  test.beforeAll(async()=>{
    api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":token}});
    const office=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name:"Office Studio"}});
    const second=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name:"Office Research"}});
    officeId=office.id;secondOfficeId=second.id;departments.push(office.id,second.id);
    const planner=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Office Planner",provider:"codex",departmentId:office.id}});
    const designer=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Office Designer",provider:"claude",departmentId:office.id}});
    const reviewer=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Office Reviewer",provider:"antigravity",departmentId:office.id}});
    const researcher=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Office Researcher",provider:"claude",departmentId:second.id}});
    agents.push(planner.id,designer.id,reviewer.id,researcher.id);designerId=designer.id;
    await apiJson("/api/flow/setCoordinator",{method:"POST",data:{departmentId:office.id,agentId:planner.id}});
    await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId:office.id,stages:[[designer.id,reviewer.id]]}});
    await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:office.id}});
    await apiJson(`/api/agents/${designer.id}/instructions`,{method:"PUT",data:{instructions:"Role: Design clear, small interfaces.\nRule: Explain the user benefit."}});
    await apiJson(`/api/agents/${designer.id}/skills`,{method:"POST",data:{name:"visual-review",description:"Review a UI for clarity and usability.",body:"1. Check the primary action.\n2. Report confusing labels."}});
  });

  test.afterAll(async()=>{
    if(api){
      await api.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
      for(const id of agents)await api.fetch(`/api/agents/${encodeURIComponent(id)}`,{method:"DELETE"}).catch(()=>{});
      for(const id of departments)await api.fetch(`/api/departments/${encodeURIComponent(id)}`,{method:"DELETE"}).catch(()=>{});
      await api.dispose();
    }
  });

  test("shows the office, its menus, and common ways to organize and use agents",async({page})=>{
    test.setTimeout(60_000);
    await mkdir(evidence,{recursive:true});
    await isolateProviders(page);
    await page.setViewportSize({width:1440,height:1000});
    await page.goto("/?token="+token);

    await expect(page.locator(".department-scene")).toBeVisible();
    await expect(page.locator(".agent-label").filter({hasText:"Office Designer"})).toBeVisible();
    await page.screenshot({path:join(evidence,"office-usage-01-team-at-work.png"),fullPage:true});

    await page.getByRole("button",{name:/Switch department/}).click();
    const departmentsMenu=page.getByRole("menu",{name:"Departments"});
    await expect(departmentsMenu.getByRole("menuitemradio",{name:/Office Research/})).toBeVisible();
    await page.screenshot({path:join(evidence,"office-usage-02-department-menu.png"),fullPage:true});
    await departmentsMenu.getByRole("menuitemradio",{name:/Office Research/}).click();
    await expect(page.locator(".agent-label").filter({hasText:"Office Researcher"})).toBeVisible();
    await page.screenshot({path:join(evidence,"office-usage-03-switch-department.png"),fullPage:true});
    await page.getByRole("button",{name:/Switch department/}).click();
    await page.getByRole("menuitemradio",{name:/Office Studio/}).click();

    await page.getByRole("button",{name:/Configure department: Office Studio/}).click();
    const config=page.getByRole("dialog",{name:/Department settings: Office Studio/});
    await expect(config.getByText("Flow order",{exact:true})).toBeVisible();
    // The fixture's default folder is a random temp path; exclude it from promo captures.
    const hideLocalPaths=".scene-config .space-folders,.scene-config .scene-config-skills,.scene-config .scene-config-activity{display:none!important}";
    await page.screenshot({path:join(evidence,"office-usage-04-department-settings.png"),fullPage:true,style:hideLocalPaths});
    await config.getByRole("button",{name:/Chain/}).click();
    await expect(config.locator(".flow-stage")).toHaveCount(2);
    await page.screenshot({path:join(evidence,"office-usage-05-flow-chain.png"),fullPage:true,style:hideLocalPaths});
    await config.getByRole("button",{name:/All at once/}).click();
    await expect(config.locator(".flow-stage")).toHaveCount(1);
    await page.screenshot({path:join(evidence,"office-usage-06-flow-parallel.png"),fullPage:true,style:hideLocalPaths});
    await config.getByRole("button",{name:"Close",exact:true}).click();

    await page.locator(`[data-agent="${designerId}"] .agent-label`).click();
    const agentMenu=page.locator(`[data-department-panel-for="${designerId}"]`);
    await expect(agentMenu.getByRole("button",{name:/Send direct message/})).toBeVisible();
    await expect(agentMenu.getByText("Organize",{exact:true})).toBeVisible();
    await page.screenshot({path:join(evidence,"office-usage-07-agent-menu.png"),fullPage:true});
    await agentMenu.getByRole("button",{name:/instructions/i}).click();
    const instructions=page.getByRole("dialog",{name:/Instructions for Office Designer/});
    await expect(instructions).toBeVisible();
    await page.screenshot({path:join(evidence,"office-usage-08-agent-instructions.png"),fullPage:true});
    await instructions.getByRole("button",{name:/close/i}).click();

    await page.locator(`[data-agent="${designerId}"] .agent-label`).click();
    await page.locator(`[data-department-panel-for="${designerId}"]`).getByRole("button",{name:/skills/i}).click();
    const skills=page.getByRole("dialog",{name:/Skills of Office Designer/});
    await expect(skills.getByText("visual-review",{exact:true})).toBeVisible();
    await page.screenshot({path:join(evidence,"office-usage-09-agent-skills.png"),fullPage:true});
    await skills.getByRole("button",{name:/close/i}).click();

    await page.locator(".department-team-control > button").click();
    const team=page.getByRole("dialog",{name:"Agents of Office Studio"});
    await expect(team.getByRole("heading",{name:"In this department"})).toBeVisible();
    await page.screenshot({path:join(evidence,"office-usage-10-team-management-menu.png"),fullPage:true});
    await team.getByRole("button",{name:"Close"}).click();

    await page.locator(".add-agent-slot .coordinator-slot-button").click();
    const addAgent=page.getByRole("dialog",{name:"Add an agent"});
    await addAgent.getByRole("button",{name:"Existing"}).click();
    await expect(addAgent.getByText("Office Researcher",{exact:true})).toBeVisible();
    await page.screenshot({path:join(evidence,"office-usage-11-add-existing-agent.png"),fullPage:true});
    await addAgent.getByRole("button",{name:"Cancel"}).click();

    await page.keyboard.press("Alt+1");
    const coordinator=page.getByRole("region",{name:"Agent department"}).getByRole("switch",{name:/Coordinator/});
    await coordinator.click();
    await expect(coordinator).toHaveAttribute("aria-checked","true");
    await page.keyboard.press("Alt+0");
    await expect(page.locator(".chat-panel .flow-mode-chat").getByRole("switch",{name:/Coordinator/})).toHaveAttribute("aria-checked","true");
    await page.screenshot({path:join(evidence,"office-usage-12-coordinator-in-office.png"),fullPage:true});
    const mode=page.locator(".flow-mode-chat select");
    await expect(mode).toHaveValue("allAtOnce");
    await mode.selectOption("chain");
    await expect(mode).toHaveValue("chain");
    await mode.selectOption("allAtOnce");
    await expect(mode).toHaveValue("allAtOnce");
    await page.setViewportSize({width:420,height:900});
    await page.keyboard.press("Alt+2");
    const send=page.locator(".composer-send");
    await send.scrollIntoViewIfNeeded();
    await expect(send).toBeInViewport();
    await page.screenshot({path:join(evidence,"workspace-chat-420.png")});
  });
});
