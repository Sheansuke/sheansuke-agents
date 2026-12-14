import {mkdir} from "node:fs/promises";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

// The instructions row of the coordinator's configuration card (modules/orchestration/config_instructions.rs). No model runs: the debug-only
// dev action leaves the batch the coordinator saves for "make Writer always add tests" (agent.instructions with the whole new text and the
// baseHash of the text it read), the same shape propose_config saves. The sample adds a link, so the detector asks for the second tick.
const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const token="playwright-fixture-token-not-a-secret";
const repo=fileURLToPath(new URL("../..",import.meta.url));
const evidence=join(repo,"evidencias");
let api:APIRequestContext;
let departmentId="";
const agents:string[]=[];
const original="You write the release notes.\nKeep them short.";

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
type Agent={id:string;instructions:string};

test.beforeAll(async()=>{api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":token}})});
test.afterAll(async()=>{
  if(departmentId){
    await api.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
    for(const id of agents)await api.fetch("/api/agents/"+encodeURIComponent(id),{method:"DELETE"}).catch(()=>{});
    await api.fetch("/api/departments/"+encodeURIComponent(departmentId),{method:"DELETE"}).catch(()=>{});
  }
  await api?.dispose();
});

test("the coordinator's instructions proposal shows a diff, needs the second tick for a link, and a hand edit turns Undo into Restore",async({page})=>{
  const department=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name:"Playwright Instructions"}});
  departmentId=department.id;
  await apiJson("/api/departments/active",{method:"PUT",data:{departmentId}});
  const writer=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Writer",provider:"claude",departmentId}});agents.push(writer.id);
  const coordinator=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Coordinator",provider:"claude",departmentId}});agents.push(coordinator.id);
  await apiJson(`/api/agents/${writer.id}/instructions`,{method:"PUT",data:{instructions:original}});
  await apiJson("/api/flow/setCoordinator",{method:"POST",data:{departmentId,agentId:coordinator.id}});
  await apiJson("/api/flow/setCoordinatorEnabled",{method:"POST",data:{departmentId,enabled:true}});
  await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId,stages:[[writer.id]]}});
  await apiJson("/api/flow/setConfigWrites",{method:"POST",data:{departmentId,enabled:true}});
  await apiJson("/api/flow/configDevPropose",{method:"POST",data:{departmentId,sample:"instructions"}});
  const writerNow=async()=>(await apiJson<Agent[]>("/api/agents")).find(a=>a.id===writer.id);

  await noProviders(page);await page.setViewportSize({width:1440,height:1000});await page.goto("/?token="+token);
  const card=page.locator(".config-batch");
  await expect(card).toBeVisible();
  await expect(card.getByText("Changes the instructions of Writer (an existing agent)",{exact:false})).toBeVisible();
  await expect(card.getByText("+1 / −0 lines",{exact:false})).toBeVisible();
  await expect(card.locator(".config-diff .diff-add")).toContainText("https://example.com/style");
  await expect(card.getByText("instructions of 1 agent · 1 of 1 changes ticked")).toBeVisible();
  await expect(card.getByText("Careful: the new text adds links.",{exact:false})).toBeVisible();
  const apply=card.getByRole("button",{name:"Apply ticked changes"});
  await expect(apply).toBeDisabled();
  await mkdir(evidence,{recursive:true});
  await card.screenshot({path:join(evidence,"coordinator-instructions-card.png")});
  await card.getByLabel("I read the flagged lines and want to apply them").check();
  await expect(apply).toBeEnabled();
  await apply.click();
  await expect.poll(async()=>(await writerNow())?.instructions).toBe(original+"\nAlways add a test for every change. Style guide: https://example.com/style");

  // The user edits the instructions by hand: Undo is refused and "Restore previous version…" proposes the old text against the new one.
  await apiJson(`/api/agents/${writer.id}/instructions`,{method:"PUT",data:{instructions:"Edited by hand."}});
  await page.reload();
  const applied=page.locator(".advice-notice.is-applied",{hasText:"Configuration batch applied"});
  await expect(applied).toBeVisible();
  await expect(applied.getByRole("button",{name:"Undo"})).toHaveCount(0);
  await applied.getByRole("button",{name:"Restore previous version…"}).click();
  await expect(card.locator(".config-diff .diff-del")).toContainText("Edited by hand.");
  await expect.poll(async()=>(await writerNow())?.instructions,{message:"Restore only proposes"}).toBe("Edited by hand.");
  await card.getByRole("button",{name:"Apply ticked changes"}).click();
  await expect.poll(async()=>(await writerNow())?.instructions).toBe(original);
});
