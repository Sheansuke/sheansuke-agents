import {mkdir} from "node:fs/promises";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

// The Skill rows of the coordinator's configuration card (modules/orchestration/config_skills.rs). No model runs: the debug-only dev action
// leaves a sample batch (a new Skill with a link, and an edit of an existing Skill), the same shape the coordinator's propose_config saves.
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
type Skills={skills:{name:string;origin:{kind?:string}|string;body?:string}[]};

test.beforeAll(async()=>{api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":token}})});
test.afterAll(async()=>{
  if(departmentId){
    await api.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
    for(const id of agents)await api.fetch("/api/agents/"+encodeURIComponent(id),{method:"DELETE"}).catch(()=>{});
    await api.fetch("/api/departments/"+encodeURIComponent(departmentId),{method:"DELETE"}).catch(()=>{});
  }
  await api?.dispose();
});

test("the coordinator's Skill proposal shows a diff, flags a link, needs a second tick and can be undone",async({page})=>{
  const department=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name:"Saffron Story Studio"}});
  departmentId=department.id;
  await apiJson("/api/departments/active",{method:"PUT",data:{departmentId}});
  const writer=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Scriptwriter",provider:"claude",departmentId}});agents.push(writer.id);
  const coordinator=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Creative Lead",provider:"claude",departmentId}});agents.push(coordinator.id);
  await apiJson("/api/flow/setCoordinator",{method:"POST",data:{departmentId,agentId:coordinator.id}});
  await apiJson("/api/flow/setCoordinatorEnabled",{method:"POST",data:{departmentId,enabled:true}});
  await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId,stages:[[writer.id]]}});
  await apiJson("/api/flow/setConfigWrites",{method:"POST",data:{departmentId,enabled:true}});
  await apiJson(`/api/agents/${writer.id}/skills`,{method:"POST",data:{name:"studio-voice",description:"Guidelines for concise campaign copy.",body:"Use short sentences.\nChoose familiar words."}});
  await apiJson("/api/flow/configDevPropose",{method:"POST",data:{departmentId,sample:"skills"}});

  await noProviders(page);await page.setViewportSize({width:1440,height:1000});await page.goto("/?token="+token);
  const card=page.locator(".config-batch");
  await expect(card).toBeVisible();
  await expect(card.getByText("New Skill: short-form-storytelling for Scriptwriter",{exact:true})).toBeVisible();
  await expect(card.getByText("Update Skill: studio-voice",{exact:true})).toBeVisible();
  await expect(card.locator(".diff-add",{hasText:"Lead with one clear benefit."})).toBeVisible();
  await expect(card.getByText("the new text adds links",{exact:false})).toBeVisible();
  const apply=card.getByRole("button",{name:"Apply ticked changes"});
  await expect(apply).toBeDisabled();
  await mkdir(evidence,{recursive:true});
  await card.screenshot({path:join(evidence,"coordinator-skills-card.png")});
  await card.getByLabel("I read the flagged lines and want to apply them").check();
  await expect(apply).toBeEnabled();
  await apply.click();

  await expect.poll(async()=>(await apiJson<Skills>(`/api/agents/${writer.id}/skills`)).skills.map(s=>s.name).sort().join(",")).toBe("short-form-storytelling,studio-voice");
  const style=(await apiJson<Skills>(`/api/agents/${writer.id}/skills`)).skills.find(s=>s.name==="studio-voice");
  expect(style?.body).toContain("Lead with one clear benefit.");

  const applied=page.locator(".advice-notice.is-applied",{hasText:"Configuration batch applied"});
  await expect(applied).toBeVisible();
  await applied.getByRole("button",{name:"Undo"}).click();
  await expect.poll(async()=>(await apiJson<Skills>(`/api/agents/${writer.id}/skills`)).skills.map(s=>s.name).join(",")).toBe("studio-voice");
  const restored=(await apiJson<Skills>(`/api/agents/${writer.id}/skills`)).skills.find(s=>s.name==="studio-voice");
  expect(restored?.body).not.toContain("Lead with one clear benefit.");
  await expect(applied).toBeHidden();

  // Accept: the applied card closes for good and the change stays (no Undo left).
  await apiJson("/api/flow/configDevPropose",{method:"POST",data:{departmentId,sample:"skills"}});
  await expect(card).toBeVisible();
  await expect(card.getByText("2 Skills · 2 of 2 changes ticked")).toBeVisible();
  await card.getByLabel("I read the flagged lines and want to apply them").check();
  await card.getByRole("button",{name:"Apply ticked changes"}).click();
  await expect(applied).toBeVisible();
  await applied.getByRole("button",{name:"Accept"}).click();
  await expect(applied).toBeHidden();
  await expect.poll(async()=>(await apiJson<Skills>(`/api/agents/${writer.id}/skills`)).skills.map(s=>s.name).sort().join(",")).toBe("short-form-storytelling,studio-voice");
});
