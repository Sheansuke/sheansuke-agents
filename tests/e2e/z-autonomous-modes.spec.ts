import {createServer} from "node:net";
import {mkdir} from "node:fs/promises";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

// Autonomous modes (both off by default), in simulated mode: no provider is called.
//  1. A department's "No approval" switch: its coordinator's draft starts by itself (and the warning comes first).
//  2. A token's "Auto-accept" switch: what the outside tool submits is accepted on arrival.
const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const uiToken="playwright-fixture-token-not-a-secret";
const evidence=join(fileURLToPath(new URL("../..",import.meta.url)),"evidencias","pr-29-autonomous-modes");
let api:APIRequestContext;

async function capture(page:Page,name:string){await mkdir(evidence,{recursive:true});await page.screenshot({path:join(evidence,name),fullPage:true})}

async function apiJson<T>(path:string,init?:Parameters<APIRequestContext["fetch"]>[1]):Promise<T>{
  const response=await api.fetch(path,init);
  if(!response.ok())throw new Error(`E2E setup failed (${response.status()}): ${path} ${await response.text()}`);
  return response.json() as Promise<T>;
}
async function freePort():Promise<number>{
  const server=createServer();
  await new Promise<void>((resolve,reject)=>{server.once("error",reject);server.listen(0,"127.0.0.1",resolve)});
  const address=server.address();
  if(!address||typeof address==="string")throw new Error("no port");
  await new Promise<void>(resolve=>server.close(()=>resolve()));
  return address.port;
}
async function call(url:string,secret:string,name:string,args:object){
  const response=await fetch(url,{method:"POST",headers:{authorization:`Bearer ${secret}`,"content-type":"application/json"},body:JSON.stringify({jsonrpc:"2.0",id:1,method:"tools/call",params:{name,arguments:args}})});
  const body=await response.json() as {result:{content:{text:string}[];isError:boolean}};
  return {error:body.result.isError,text:body.result.content[0].text};
}
async function department(name:string){
  const created=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name}});
  await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:created.id}});
  const coordinator=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:`${name} Lead`,provider:"codex",departmentId:created.id}});
  const agent=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:`${name} Worker`,provider:"claude",departmentId:created.id}});
  await apiJson("/api/flow/setCoordinator",{method:"POST",data:{departmentId:created.id,agentId:coordinator.id}});
  await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId:created.id,stages:[[agent.id]]}});
  await apiJson("/api/flow/setCoordinatorEnabled",{method:"POST",data:{departmentId:created.id,enabled:true}});
  const chat=await apiJson<{id:string}>("/api/chat/conversations",{method:"POST",data:{kind:"general",agent:null,title:"Plans"}});
  return {id:created.id,chat:chat.id};
}
type FlowView={flow?:{status:string}|null;coordinator?:{autoRun?:boolean;planAuto?:boolean;autoNote?:string|null;plan?:{status:string}|null}};
const flowOf=(id:string)=>apiJson<FlowView>(`/api/departments/${id}/flow`);
async function noProviders(page:Page){
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if(url.origin!==origin)return route.abort();
    if(url.pathname==="/api/providers"||url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname==="/api/chat"||url.pathname==="/api/chat/steer")return route.fulfill({status:503,body:"Provider calls are disabled in Playwright."});
    return route.continue();
  });
}

test.describe.serial("Autonomous modes",()=>{
  test.beforeAll(async()=>{api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":uiToken}})});
  test.afterAll(async()=>{await api?.fetch("/api/inbound/setEnabled",{method:"POST",data:{enabled:false}}).catch(()=>{});await api?.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});await api?.dispose()});

  test("the department switch asks first, then the coordinator's draft starts by itself and the plan says so",async({page})=>{
    const d=await department("AutoRun");
    await page.addInitScript(()=>localStorage.setItem("tasks-view","list"));
    await noProviders(page);
    await page.goto("/?token="+uiToken);
    const automation=page.getByRole("region",{name:"General chat"}).getByRole("button",{name:/Automation \(/});
    await automation.click();
    const toggle=page.getByRole("switch",{name:/Auto-start plans/}).first();
    await expect(toggle).toBeVisible({timeout:15_000});
    expect((await flowOf(d.id)).coordinator?.autoRun).toBeFalsy();
    // Off by default: a draft waits for the click.
    await apiJson("/api/flow/planMessage",{method:"POST",data:{departmentId:d.id,conversationId:d.chat,text:"[sim:plan] first",references:[],mode:"simulated",language:"en"}});
    await expect.poll(async()=>(await flowOf(d.id)).coordinator?.plan?.status,{timeout:15_000}).toBe("draft");
    await apiJson("/api/flow/planDiscard",{method:"POST",data:{planId:(await apiJson<{coordinator:{plan:{id:string}}}>(`/api/departments/${d.id}/flow`)).coordinator.plan.id}});
    // Turning it on asks first: cancel changes nothing.
    await toggle.click();
    const warn=page.getByRole("alertdialog",{name:/Run plans without your approval/});
    await expect(warn).toBeVisible();
    await expect(warn).toContainText("Deletes and files outside the department's folders still always ask you");
    await capture(page,"01-coordinator-auto-run-warning.png");
    await warn.getByRole("button",{name:"Cancel"}).click();
    expect((await flowOf(d.id)).coordinator?.autoRun).toBeFalsy();
    await toggle.click();
    await page.getByRole("alertdialog",{name:/Run plans without your approval/}).getByRole("button",{name:"Yes, run without approval"}).click();
    await expect.poll(async()=>(await flowOf(d.id)).coordinator?.autoRun,{timeout:10_000}).toBe(true);
    await expect(page.getByRole("switch",{name:/Auto-start plans/}).first()).toHaveAttribute("aria-checked","true");
    await expect(page.locator(".inbound-indicator.is-auto")).toBeVisible();
    await capture(page,"02-coordinator-auto-run-enabled.png");
    await page.getByRole("dialog",{name:"Automation"}).getByRole("button",{name:/Close/}).click();
    // The next draft starts by itself.
    await apiJson("/api/flow/planMessage",{method:"POST",data:{departmentId:d.id,conversationId:d.chat,text:"[sim:plan] second",references:[],mode:"simulated",language:"en"}});
    await expect.poll(async()=>(await flowOf(d.id)).coordinator?.planAuto,{timeout:20_000}).toBe(true);
    expect(["approved","running","done"]).toContain((await flowOf(d.id)).coordinator?.plan?.status);
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    const tasks=page.getByRole("complementary",{name:"Tasks"});
    await expect(tasks).toContainText("second");
    await tasks.screenshot({path:join(evidence,"03-coordinator-plan-in-tasks.png")});
    await tasks.getByRole("button",{name:"Close tasks"}).click();
    await automation.click();
    await page.getByRole("switch",{name:/Auto-start plans/}).first().click();
    await expect.poll(async()=>(await flowOf(d.id)).coordinator?.autoRun,{timeout:10_000}).toBeFalsy();
  });

  test("the token switch asks first; then what the tool submits is accepted on arrival and marked automatic",async({page})=>{
    const d=await department("AutoToken");
    await apiJson("/api/inbound/setPort",{method:"POST",data:{port:await freePort()}});
    const made=await apiJson<{token:{id:string};secret:string;url:string}>("/api/inbound/createToken",{method:"POST",data:{scope:"department",departmentId:d.id,name:"auto-bot"}});
    await apiJson("/api/inbound/setEnabled",{method:"POST",data:{enabled:true}});
    // Off by default: the submission waits in the Inbox.
    const before=await call(made.url,made.secret,"submit_task",{text:"manual one"});
    expect(before.error,before.text).toBe(false);
    expect(JSON.parse(before.text).status).toBe("pending");
    await noProviders(page);
    await page.addInitScript(()=>localStorage.setItem("tasks-view","list"));
    await page.goto("/?token="+uiToken);
    await page.getByRole("button",{name:/Open the MCP settings/}).click();
    const toggle=page.getByRole("listitem").filter({hasText:"auto-bot"}).getByRole("switch",{name:/Auto-accept what this tool sends/});
    await expect(toggle).toBeVisible({timeout:15_000});
    // For the end-to-end story, MCP acceptance and coordinator auto-run are both enabled.
    await apiJson("/api/flow/setAutoRun",{method:"POST",data:{departmentId:d.id,enabled:true}});
    await toggle.click();
    const warn=page.getByRole("alertdialog",{name:/Accept everything "auto-bot" sends/});
    await expect(warn).toContainText("every delete still asks");
    await expect(warn.getByRole("radio",{name:"Simulated (does not use your quota)"})).toBeChecked();
    await capture(page,"04-mcp-auto-accept-warning-simulated.png");
    await warn.getByRole("button",{name:"Yes, accept automatically"}).click();
    await expect(page.locator(".mcp-badge.is-auto")).toBeVisible();
    await expect(page.locator(".inbound-indicator.is-auto")).toBeVisible();
    await capture(page,"05-mcp-auto-accept-enabled.png");
    // A task that arrives now is accepted at once (simulated, as chosen); the earlier one stays pending.
    const after=await call(made.url,made.secret,"submit_task",{text:"[sim:plan] automatic one"});
    expect(after.error,after.text).toBe(false);
    expect(JSON.parse(after.text).status).toBe("accepted");
    const inbox=await apiJson<{items:{id:string;status:string;text:string}[];autoIds:string[]}>("/api/inbound/inbox",{method:"POST",data:{departmentId:d.id}});
    const byText=(t:string)=>inbox.items.find(i=>i.text===t)!;
    expect(byText("manual one").status).toBe("pending");
    expect(byText("[sim:plan] automatic one").status).toBe("accepted");
    expect(inbox.autoIds).toContain(byText("[sim:plan] automatic one").id);
    expect(inbox.autoIds).not.toContain(byText("manual one").id);
    await expect.poll(async()=>(await flowOf(d.id)).coordinator?.planAuto,{timeout:20_000}).toBe(true);
    await expect.poll(async()=>(await flowOf(d.id)).flow?.status,{timeout:20_000}).toBe("done");
    await page.getByRole("button",{name:"Close settings"}).click();
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    const tasks=page.getByRole("complementary",{name:"Tasks"});
    await tasks.getByText(/Decided \(\d+\)/).click();
    await expect(tasks.locator(".ib-auto-chip")).toBeVisible();
    const completed=tasks.locator(".tk-row").filter({hasText:"automatic one"});
    await expect(completed).toContainText("Done");
    await capture(page,"06-mcp-request-auto-accepted-and-run.png");
    await tasks.getByRole("button",{name:"Close tasks"}).click();
    // Turning it off: the next one waits again.
    await page.getByRole("button",{name:"Settings",exact:true}).click();
    await page.getByRole("switch",{name:/Auto-accept what this tool sends/}).click();
    await expect(page.locator(".mcp-badge.is-auto")).toHaveCount(0);
    await expect.poll(async()=>(await apiJson<{tokens:{id:string;autoAccept:boolean}[]}>("/api/inbound")).tokens.find(t=>t.id===made.token.id)?.autoAccept).toBe(false);
    await apiJson("/api/inbound/revokeToken",{method:"POST",data:{tokenId:made.token.id}});
  });
});
