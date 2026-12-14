import {mkdir} from "node:fs/promises";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

// The settings row of the coordinator's configuration card (modules/orchestration/config_settings.rs). No model runs: the debug-only dev
// action leaves the batch the coordinator saves for "put Writer on medium" (agent.settings with effort only), the same shape propose_config saves.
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
async function noProviders(page:Page){
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if(url.origin!==origin)return route.abort();
    if(url.pathname==="/api/providers"||url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))
      return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname==="/api/chat"||url.pathname==="/api/chat/steer")
      return route.fulfill({status:503,body:"Real provider calls are disabled in Playwright."});
    return route.continue();
  });
}
type Agent={id:string;provider:string;defaultModel:string|null;defaultEffort:string|null};

test.beforeAll(async()=>{api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":token}})});
test.afterAll(async()=>{
  if(departmentId){
    await api.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
    for(const id of agents)await api.fetch("/api/agents/"+encodeURIComponent(id),{method:"DELETE"}).catch(()=>{});
    await api.fetch("/api/departments/"+encodeURIComponent(departmentId),{method:"DELETE"}).catch(()=>{});
  }
  await api?.dispose();
});

test("the coordinator's settings proposal shows from and to, keeps the model for a thinking level and can be undone",async({page})=>{
  const department=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name:"Playwright Settings"}});
  departmentId=department.id;
  await apiJson("/api/departments/active",{method:"PUT",data:{departmentId}});
  const writer=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Writer",provider:"claude",departmentId}});agents.push(writer.id);
  const coordinator=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Coordinator",provider:"claude",departmentId}});agents.push(coordinator.id);
  await apiJson(`/api/agents/${writer.id}`,{method:"PUT",data:{name:"Writer",enabled:true,defaultModel:"claude-test-model",defaultEffort:"high"}});
  await apiJson("/api/flow/setCoordinator",{method:"POST",data:{departmentId,agentId:coordinator.id}});
  await apiJson("/api/flow/setCoordinatorEnabled",{method:"POST",data:{departmentId,enabled:true}});
  await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId,stages:[[writer.id]]}});
  await apiJson("/api/flow/setConfigWrites",{method:"POST",data:{departmentId,enabled:true}});
  await apiJson("/api/flow/configDevPropose",{method:"POST",data:{departmentId,sample:"settings"}});
  const writerNow=async()=>(await apiJson<Agent[]>("/api/agents")).find(a=>a.id===writer.id);

  await noProviders(page);await page.setViewportSize({width:1440,height:1000});await page.goto("/?token="+token);
  const card=page.locator(".config-batch");
  await expect(card).toBeVisible();
  await expect(card.getByText("Changes the settings of Writer (an existing agent)")).toBeVisible();
  const table=card.locator(".config-setup-diff");
  await expect(table.locator("tr.is-changed")).toHaveCount(1);
  await expect(table.locator("tr.is-changed")).toContainText("high");
  await expect(table.locator("tr.is-changed")).toContainText("medium");
  await expect(card.getByText("Its next chat reply starts a new session",{exact:false})).toBeVisible();
  await expect(card.getByText("settings of 1 agent · 1 of 1 changes ticked")).toBeVisible();
  const apply=card.getByRole("button",{name:"Apply ticked changes"});
  // The fixture profile starts with every provider off: the row shows the problem and Apply stays off until Claude is enabled.
  await expect(card.getByText("This provider is not available on your PC.")).toBeVisible();
  await expect(apply).toBeDisabled();
  const enabled=await api.fetch("/api/providers",{method:"PUT",data:{id:"claude",enabled:true,selectedModels:null}});
  expect(enabled.ok(),"enable Claude in the fixture profile").toBe(true);
  await page.reload();
  await expect(apply).toBeEnabled();
  await expect(card.getByRole("combobox",{name:"Thinking level"})).toHaveValue("medium");
  await mkdir(evidence,{recursive:true});
  await card.screenshot({path:join(evidence,"coordinator-settings-card.png")});
  await apply.click();
  await expect.poll(async()=>{const a=await writerNow();return `${a?.provider}/${a?.defaultModel}/${a?.defaultEffort}`}).toBe("claude/claude-test-model/medium");

  const applied=page.locator(".advice-notice.is-applied",{hasText:"Configuration batch applied"});
  await expect(applied).toBeVisible();
  await applied.getByRole("button",{name:"Undo"}).click();
  await expect.poll(async()=>(await writerNow())?.defaultEffort).toBe("high");
  await expect(applied).toBeHidden();
});
