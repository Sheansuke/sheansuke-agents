import {mkdirSync} from "node:fs";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

// Quick info under the office (task in progress + queue). SIMULATED: planning uses "[sim:plan]", so no provider or model is called.
// The panel only reads the engine's task and queue records; these tests drive the engine through its real API and look at the real UI.
const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const uiToken="playwright-fixture-token-not-a-secret";
const evidence=process.env.SHEANSUKE_EVIDENCE_DIR??join(fileURLToPath(new URL("../..",import.meta.url)),"evidencias","task-queue-quick-info");
mkdirSync(evidence,{recursive:true});
let api:APIRequestContext;
const lab={id:"",worker:"Mia"};

async function apiJson<T>(path:string,init?:Parameters<APIRequestContext["fetch"]>[1]):Promise<T>{
  const response=await api.fetch(path,init);
  if(!response.ok())throw new Error(`E2E request failed (${response.status()}): ${path} ${await response.text()}`);
  return response.json() as Promise<T>;
}
const flowAction=<T=any>(action:string,data:object)=>apiJson<T>("/api/flow/"+action,{method:"POST",data});
const queue=()=>flowAction<any>("queueState",{departmentId:lab.id});
const draft=(title:string)=>flowAction<any>("backlogSave",{departmentId:lab.id,title,description:"[sim:plan] quick info",criteria:[],refs:[],clientRef:`seed-${title.replace(/\W+/g,"-")}`});
const enqueue=(id:string,key:string)=>flowAction<any>("queueEnqueue",{departmentId:lab.id,backlogId:id,mode:"simulated",language:"en",key});
async function isolateProviders(page:Page){
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if(url.origin!==origin)return route.abort();
    if(url.pathname==="/api/providers"||url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname==="/api/chat"||url.pathname==="/api/chat/steer")return route.fulfill({status:503,body:"Provider calls are disabled in Playwright."});
    return route.continue();
  });
}
async function open(page:Page,theme?:"dark"){
  page.on("pageerror",e=>console.log("PAGEERROR",e.message));
  await isolateProviders(page);
  await page.addInitScript(()=>localStorage.setItem("tasks-view","board"));
  if(theme)await page.addInitScript(()=>localStorage.setItem("department-theme","dark"));
  await page.goto("/?token="+uiToken);
}
const quick=(page:Page)=>page.getByRole("region",{name:"Quick info"});
async function resetLab(){
  const state=await queue();
  if(state.running?.flowId)await flowAction("stop",{flowId:state.running.flowId}).catch(()=>{});
  const flow=(await apiJson<any>(`/api/departments/${lab.id}/flow`)).coordinator;
  if(flow.plan?.status==="draft")await flowAction("planDiscard",{planId:flow.plan.id}).catch(()=>{});
  await expect.poll(async()=>(await queue()).running,{timeout:15_000}).toBeNull();
  for(const entry of (await queue()).pending)await flowAction("queueRemove",{departmentId:lab.id,entryId:entry.id}).catch(()=>{});
  await flowAction("queueResume",{departmentId:lab.id});
  for(const item of (await flowAction<any>("backlogList",{departmentId:lab.id})).items)await flowAction("backlogDelete",{departmentId:lab.id,id:item.id}).catch(()=>{});
}

test.describe.serial("Quick info under the office (simulated)",()=>{
  test.beforeAll(async()=>{
    api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":uiToken}});
    const created=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name:`Quick Lab ${test.info().workerIndex}`}});
    lab.id=created.id;
    await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:lab.id}});
    const coordinator=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:`${lab.worker} Lead`,provider:"codex",departmentId:lab.id}});
    const agent=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:lab.worker,provider:"claude",departmentId:lab.id}});
    await apiJson("/api/flow/setCoordinator",{method:"POST",data:{departmentId:lab.id,agentId:coordinator.id}});
    await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId:lab.id,stages:[[agent.id]]}});
    await apiJson("/api/flow/setCoordinatorEnabled",{method:"POST",data:{departmentId:lab.id,enabled:true}});
    await apiJson("/api/chat/conversations",{method:"POST",data:{kind:"general",agent:null,title:"Quick lab"}});
  });
  test.afterAll(async()=>{
    await resetLab().catch(()=>{});
    await api?.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
    await api?.dispose();
  });
  test.beforeEach(async()=>{await resetLab();await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:lab.id}})});

  test("no tasks and an empty queue show compact empty states with no invented numbers",async({page})=>{
    await open(page);
    const panel=quick(page);
    await expect(panel).toBeVisible();
    await expect(panel.getByText("No activity",{exact:true})).toBeVisible();
    await expect(panel.getByText("0 pending")).toBeVisible();
    await expect(panel.getByText("No tasks waiting.")).toBeVisible();
    await expect(panel.getByText("Active",{exact:true})).toBeVisible();
    await expect(panel.getByRole("button",{name:/^View task/})).toHaveCount(0);
    await expect(panel.locator("progress")).toHaveCount(0);
    await page.screenshot({path:join(evidence,"01-empty-light.png")});
  });

  test("a paused queue shows its count, its next task and the paused state; View queue opens the existing Queue",async({page})=>{
    await flowAction("queuePause",{departmentId:lab.id});
    const first=await draft("Pending one"),second=await draft("Pending two");
    await enqueue(first.id,"k1");await enqueue(second.id,"k2");
    await open(page,"dark");
    const panel=quick(page);
    await expect(panel.getByText("2 pending")).toBeVisible();
    await expect(panel.getByText("Paused",{exact:true})).toBeVisible();
    await expect(panel.getByText("Pending one")).toBeVisible();
    await page.screenshot({path:join(evidence,"02-paused-dark.png")});
    await panel.getByRole("button",{name:"View queue"}).click();
    const drawer=page.getByRole("complementary",{name:"Tasks"});
    await expect(drawer).toBeVisible();
    await expect(drawer.getByRole("button",{name:/^Queue/})).toHaveAttribute("aria-pressed","true");
    await expect(drawer.getByText("The queue is paused")).toBeVisible();
  });

  test("a running task shows its title, real stage progress and View task opens that task",async({page})=>{
    const item=await draft("Quick running task");
    await enqueue(item.id,"k3");
    await expect.poll(async()=>(await queue()).running?.stage,{timeout:30_000}).toBe("planDraft");
    const coordinator=(await apiJson<any>(`/api/departments/${lab.id}/flow`)).coordinator;
    await flowAction("planApprove",{planId:coordinator.plan.id});
    await open(page);
    const panel=quick(page);
    await expect(panel.getByText("Quick running task").first()).toBeVisible({timeout:30_000});
    const progress=panel.locator("progress");
    if(await progress.count()){
      const [value,max]=await progress.evaluate((el:HTMLProgressElement)=>[el.value,el.max]);
      expect(max).toBeGreaterThan(0);expect(value).toBeLessThanOrEqual(max);
    }
    await page.screenshot({path:join(evidence,"03-running-light.png")});
    await panel.getByRole("button",{name:/^View task/}).click();
    const drawer=page.getByRole("complementary",{name:"Tasks"});
    await expect(drawer).toBeVisible();
    await expect(drawer.getByRole("heading",{name:/Quick running task/}).first()).toBeVisible();
  });

  test("narrow windows and short windows keep the office first: the panel is not shown",async({page})=>{
    await page.setViewportSize({width:700,height:900});
    await open(page);
    await expect(page.getByRole("region",{name:"Department"}).or(page.locator("section.department")).first()).toBeVisible();
    await expect(quick(page)).toHaveCount(0);
    await page.setViewportSize({width:1440,height:620});
    await expect(quick(page)).toHaveCount(0);
    await page.setViewportSize({width:1440,height:1000});
    await expect(quick(page)).toBeVisible();
    await page.keyboard.press("Tab");
  });
});
