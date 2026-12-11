import {mkdir} from "node:fs/promises";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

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

test.beforeAll(async()=>{api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":token}})});
test.afterAll(async()=>{
  if(departmentId){
    await api.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
    for(const id of agents)await api.fetch("/api/agents/"+encodeURIComponent(id),{method:"DELETE"}).catch(()=>{});
    await api.fetch("/api/departments/"+encodeURIComponent(departmentId),{method:"DELETE"}).catch(()=>{});
  }
  await api?.dispose();
});

test("simulated parallel flow shows the coordinator's final synthesis",async({page})=>{
  const department=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name:"Playwright Consolidation"}});
  departmentId=department.id;
  await apiJson("/api/departments/active",{method:"PUT",data:{departmentId}});
  const workerA=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"DemoA",provider:"claude",departmentId}});agents.push(workerA.id);
  const workerB=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"DemoB",provider:"codex",departmentId}});agents.push(workerB.id);
  const coordinator=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"DemoCoordinator",provider:"claude",departmentId}});agents.push(coordinator.id);
  await apiJson("/api/flow/setCoordinator",{method:"POST",data:{departmentId,agentId:coordinator.id}});
  await apiJson("/api/flow/setCoordinatorEnabled",{method:"POST",data:{departmentId,enabled:true}});
  await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId,stages:[[workerA.id,workerB.id]]}});
  const conversation=await apiJson<{id:string}>("/api/chat/conversations",{method:"POST",data:{kind:"general",agent:null,title:"Parallel synthesis simulation"}});
  await apiJson("/api/flow/start",{method:"POST",data:{departmentId,conversationId:conversation.id,text:"Compare the two simulated deliveries",references:[],mode:"simulated",language:"en"}});

  type FlowReply={flow?:{status:string;consolidation?:{status:string;result?:string}}};
  await expect.poll(async()=>{
    const data=await apiJson<FlowReply>(`/api/departments/${departmentId}/flow`);
    return data.flow?.consolidation?.status;
  },{timeout:30_000}).toBe("done");
  const flow=await apiJson<FlowReply>(`/api/departments/${departmentId}/flow`);
  expect(flow.flow?.consolidation?.result).toContain("no real agent was called");

  await noProviders(page);await page.setViewportSize({width:1440,height:980});await page.goto("/?token="+token);
  await expect(page.getByText("Synthetic consolidation",{exact:false}).first()).toBeVisible();
  await mkdir(evidence,{recursive:true});
  await page.screenshot({path:join(evidence,"coordinator-consolidation-simulated.png"),fullPage:true});
});
