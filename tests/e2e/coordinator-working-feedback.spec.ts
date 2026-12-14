import {mkdir} from "node:fs/promises";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

// Feedback while the coordinator works (coordinator.rs `step_of` -> state "step"/"elapsed"): the status dock names the step and the
// running time, and the general chat shows a "working" item until the turn ends. No model runs: the department's flow state is
// rewritten in the browser so the coordinator looks busy on a given step, then idle again.
const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const token="playwright-fixture-token-not-a-secret";
const repo=fileURLToPath(new URL("../..",import.meta.url));
const evidence=join(repo,"evidencias");
let api:APIRequestContext;
let departmentId="";
const agents:string[]=[];

async function apiJson<T>(path:string,init?:Parameters<APIRequestContext["fetch"]>[1]):Promise<T>{
  const response=await api.fetch(path,init);
  if(!response.ok())throw new Error(`Fixture setup failed (${response.status()}): ${path} ${await response.text()}`);
  return response.json() as Promise<T>;
}
type Busy={step:{kind:string;detail:string|null}|null;elapsed:number}|null;
/** The coordinator looks busy with `busy.current` (null: idle, as the engine says). */
async function fakeBusy(page:Page,busy:{current:Busy}){
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if(url.origin!==origin)return route.abort();
    if(url.pathname==="/api/providers"||url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))
      return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname==="/api/chat"||url.pathname==="/api/chat/steer")
      return route.fulfill({status:503,body:"Real provider calls are disabled in Playwright."});
    if(departmentId&&url.pathname===`/api/departments/${encodeURIComponent(departmentId)}/flow`&&busy.current){
      const response=await route.fetch();const state=await response.json();
      state.coordinator={...state.coordinator,busy:true,step:busy.current.step,elapsed:busy.current.elapsed};
      return route.fulfill({response,json:state});
    }
    return route.continue();
  });
}

test.beforeAll(async()=>{api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":token}})});
test.afterAll(async()=>{
  if(departmentId){
    await api.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
    for(const id of agents)await api.fetch("/api/agents/"+encodeURIComponent(id),{method:"DELETE"}).catch(()=>{});
    await api.fetch("/api/departments/"+encodeURIComponent(departmentId),{method:"DELETE"}).catch(()=>{});
  }
  await api?.dispose();
});

test("while the coordinator works the dock names its step and time and the chat shows it working, until the turn ends",async({page})=>{
  const department=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name:"Playwright Feedback"}});
  departmentId=department.id;
  await apiJson("/api/departments/active",{method:"PUT",data:{departmentId}});
  const writer=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Writer",provider:"claude",departmentId}});agents.push(writer.id);
  const coordinator=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Boss",provider:"claude",departmentId}});agents.push(coordinator.id);
  await apiJson("/api/flow/setCoordinator",{method:"POST",data:{departmentId,agentId:coordinator.id}});
  await apiJson("/api/flow/setCoordinatorEnabled",{method:"POST",data:{departmentId,enabled:true}});
  await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId,stages:[[writer.id]]}});

  const busy:{current:Busy}={current:{step:null,elapsed:3}};
  await fakeBusy(page,busy);await page.setViewportSize({width:1440,height:1000});await page.goto("/?token="+token);

  const dock=page.locator(".status-dock-toggle");
  const typing=page.locator(".chat-messages .coordinator-typing");
  await expect(dock).toContainText("Coordinator · thinking…");
  await expect(dock.locator(".status-dock-elapsed")).toHaveText("0:03");
  await expect(typing).toContainText("@Boss");
  await expect(typing).toContainText("thinking…");
  await expect(page.getByRole("status").filter({hasText:"Coordinator · thinking…"})).toHaveCount(1);

  busy.current={step:{kind:"skill",detail:"house-style"},elapsed:42};
  await expect(dock).toContainText("Coordinator · reading the Skill “house-style”…");
  await expect(dock.locator(".status-dock-elapsed")).toHaveText("0:42");
  await expect(typing).toContainText("reading the Skill “house-style”…");

  busy.current={step:{kind:"config",detail:null},elapsed:75};
  await expect(typing).toContainText("preparing the configuration proposal…");
  await expect(dock.locator(".status-dock-elapsed")).toHaveText("1:15");
  await mkdir(evidence,{recursive:true});
  await page.locator(".chat-panel").screenshot({path:join(evidence,"coordinator-working-feedback.png")});

  busy.current=null;
  await expect(typing).toHaveCount(0);
  await expect(page.locator(".status-dock-elapsed")).toHaveCount(0);
});
