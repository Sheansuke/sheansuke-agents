import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const token="playwright-fixture-token-not-a-secret";
const evidence=join(fileURLToPath(new URL("../..",import.meta.url)),"evidencias");
const department="default";
const timestamp=(offsetMs=0)=>new Date(Date.now()+offsetMs).toISOString().replace("T"," ").slice(0,19);
let api:APIRequestContext;
let agentId="";
let conversationId="";

const run={
  provider:"claude",requestedModel:"claude-sonnet",requestedEffort:"high",reportedModel:"claude-sonnet-4-5-20250929",
  elapsedMs:4280,ok:true,
  usage:{input:8340,output:512,cacheRead:1200,cacheWrite:null,derived:false,inputCounts:"excludesCache"},
  instructionsChars:1840,skillsBudget:16000,
  skills:[{name:"secure-review",origin:"agent",delivery:"full"},{name:"code-search",origin:"department",delivery:"onDemand"}],
};

async function apiJson<T>(path:string,init?:Parameters<APIRequestContext["fetch"]>[1]):Promise<T>{
  const response=await api.fetch(path,init);
  if(!response.ok())throw new Error("Test setup request failed ("+response.status()+"): "+path+" "+await response.text());
  return response.json() as Promise<T>;
}

async function isolateProviders(page:Page){
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if(url.origin!==origin)return route.abort();
    if(url.pathname==="/api/providers")return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname.startsWith("/api/models/"))return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname.startsWith("/api/usage/"))return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname==="/api/chat"||url.pathname==="/api/chat/steer")return route.fulfill({status:503,body:"Provider calls are disabled in Playwright."});
    return route.continue();
  });
}

test.beforeAll(async()=>{
  api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":token}});
  const agent=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Run Details Evidence",provider:"claude",departmentId:department}});
  agentId=agent.id;
  const conversation=await apiJson<{id:string}>("/api/chat/conversations",{method:"POST",data:{kind:"general",agent:null,title:"Run details evidence"}});
  conversationId=conversation.id;
});

test.afterAll(async()=>{
  if(conversationId)await api.fetch("/api/chat/conversations/"+encodeURIComponent(conversationId),{method:"DELETE"}).catch(()=>{});
  if(agentId)await api.fetch("/api/agents/"+encodeURIComponent(agentId),{method:"DELETE"}).catch(()=>{});
  await api?.dispose();
});

test("chat shows the measured, reported and missing values from a run record",async({page})=>{
  await isolateProviders(page);
  await page.route(/\/api\/chat\/messages\?/,async route=>{
    const url=new URL(route.request().url());
    if(url.searchParams.get("conversation")!==conversationId)return route.continue();
    return route.fulfill({contentType:"application/json",body:JSON.stringify({messages:[{
      agent:agentId,agentName:"Run Details Evidence",thread:conversationId,mode:"live",role:"assistant",
      text:"Reviewed the authentication flow and found no unsafe redirect.",model:"claude-sonnet",effort:"high",
      createdAt:timestamp(),turnId:"fixture-turn",seq:1,run,
    }],hasMore:false})});
  });
  await page.addInitScript(()=>localStorage.removeItem("department-nerd-metrics"));
  await page.goto("/?token="+token);
  await page.getByRole("button",{name:"More chat options"}).click();
  await page.getByRole("menuitemradio",{name:/Live.*uses allowance/}).click();

  const card=page.locator(".chat-message .run-details");
  await expect(card).toBeVisible();
  await expect(card.locator("summary")).toContainText("Run details");
  await card.locator("summary").click();
  await expect(card.locator("dl")).toContainText("claude-sonnet-4-5-20250929");
  await expect(card.locator("dl")).toContainText("Reported");
  await expect(card.locator("dl")).toContainText("Measured");
  await expect(card.locator("dl")).toContainText("8,340");
  await expect(card.locator("dl")).toContainText("secure-review");
  await expect(card.locator(".rd-missing")).toHaveAttribute("aria-label","Not reported");
  await page.screenshot({path:join(evidence,"run-details-chat.png"),fullPage:true});
});

test("Tasks shows the same run details on its agent step",async({page})=>{
  const item={
    id:"run-details-evidence-task",source:"flow",departmentId:department,title:"Review authentication flow",mode:"live",direct:false,
    status:"done",pause:null,reason:"done",actions:[],attention:false,detail:null,
    planId:null,planStatus:null,flowId:"run-details-evidence-flow",flowStatus:"done",stepsTotal:1,stepsDone:1,
    subtasksTotal:0,subtasksDone:0,subtasksFailed:0,stages:1,currentStage:null,working:[],paused:[],waiting:[],alsoRunningIn:[],
    createdAt:timestamp(-60_000),updatedAt:timestamp(),finishedAt:timestamp(),
  };
  const detail={
    task:item,request:"Review the authentication flow.",references:[],conversationId,startMessageId:null,plan:null,
    steps:[{subtasks:[],position:0,stage:1,agentId,agentName:"Run Details Evidence",provider:"claude",status:"done",summary:"Reviewed the authentication flow.",error:null,
      attempts:1,startedAt:timestamp(-59_000),finishedAt:timestamp(),model:"claude-sonnet",effort:"high",task:{task:"Review the authentication flow",expectedOutput:"Security findings"},steering:"",result:"No unsafe redirect found.",run}],
    files:[],language:"en",
  };
  await isolateProviders(page);
  await page.route(/\/api\/departments\/default\/tasks/,async route=>{
    const path=new URL(route.request().url()).pathname;
    if(path.endsWith("/tasks"))return route.fulfill({contentType:"application/json",body:JSON.stringify({items:[item],total:1,offset:0,limit:20,hasMore:false})});
    if(path.endsWith("/tasks/"+item.id))return route.fulfill({contentType:"application/json",body:JSON.stringify(detail)});
    return route.continue();
  });
  await page.addInitScript(()=>localStorage.setItem("tasks-view","list"));
  await page.addInitScript(()=>localStorage.removeItem("department-nerd-metrics"));
  await page.goto("/?token="+token);
  await page.getByRole("button",{name:"More chat options"}).click();
  await page.getByRole("menuitemradio",{name:/Live.*uses allowance/}).click();

  await page.getByRole("button",{name:"Open the department's tasks"}).click();
  const drawer=page.getByRole("complementary",{name:"Tasks"});
  await drawer.getByRole("button",{name:/Review authentication flow/}).click();
  // Step run details live in the Execution tab (tabbed task detail).
  await drawer.getByRole("tab",{name:/Execution/}).click();
  const card=drawer.locator(".tk-detail .run-details");
  await expect(card).toBeVisible();
  await card.locator("summary").click();
  await expect(card.locator("dl")).toContainText("claude-sonnet-4-5-20250929");
  await expect(card.locator("dl")).toContainText("Reported");
  await expect(card.locator("dl")).toContainText("Measured");
  await expect(card.locator(".rd-missing")).toHaveAttribute("aria-label","Not reported");
  await page.screenshot({path:join(evidence,"run-details-task.png"),fullPage:true});
});

test("chat history ignores run details submitted by the UI",async()=>{
  const saved=await api.fetch("/api/chat/history",{method:"POST",data:{
    agent:agentId,agentName:"Run Details Evidence",thread:conversationId,mode:"live",role:"assistant",text:"Forged record probe",
    run:{...run,usage:{...run.usage,input:999999}},
  }});
  expect(saved.ok()).toBe(true);
  const page=await api.fetch("/api/chat/messages?conversation="+encodeURIComponent(conversationId));
  expect(page.ok()).toBe(true);
  const body=await page.json() as {messages:{text:string;run?:unknown}[]};
  const forged=body.messages.find(message=>message.text==="Forged record probe");
  expect(forged).toBeDefined();
  expect(forged?.run).toBeUndefined();
});
