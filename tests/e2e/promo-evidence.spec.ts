import {createServer} from "node:net";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const uiToken="playwright-fixture-token-not-a-secret";
let department="";
const repo=fileURLToPath(new URL("../..",import.meta.url));
const evidence=join(repo,"evidencias");
let api:APIRequestContext;
const agentIds:string[]=[];
let coordinatorId="";
let workerId="";
let designerId="";
let testerId="";
let conversationId="";
let inboundPort=0;
let inboundTokenId="";
let inboundEnabled=false;

async function apiJson<T>(path:string,init?:Parameters<APIRequestContext["fetch"]>[1]):Promise<T>{
  const response=await api.fetch(path,init);
  if(!response.ok())throw new Error(`E2E setup failed (${response.status()}): ${path} ${await response.text()}`);
  return response.json() as Promise<T>;
}

async function isolateProviders(page:Page){
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if(url.origin!==origin)return route.abort();
    if(url.pathname==="/api/providers")return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname==="/api/chat"||url.pathname==="/api/chat/steer"){
      const body=route.request().postDataJSON() as {mode?:string}|null;
      return body?.mode==="simulated"?route.continue():route.fulfill({status:503,body:"Live provider calls are disabled in Playwright."});
    }
    return route.continue();
  });
}

async function reservePort():Promise<number>{
  const server=createServer();
  await new Promise<void>((resolve,reject)=>{server.once("error",reject);server.listen(0,"127.0.0.1",resolve)});
  const address=server.address();
  if(!address||typeof address==="string")throw new Error("Could not reserve an MCP test port.");
  await new Promise<void>((resolve,reject)=>server.close(error=>error?reject(error):resolve()));
  return address.port;
}

async function mcpRpc<T>(url:string,secret:string,id:number,method:string,params:object={}):Promise<T>{
  const response=await fetch(url,{method:"POST",headers:{authorization:`Bearer ${secret}`,"content-type":"application/json"},body:JSON.stringify({jsonrpc:"2.0",id,method,params})});
  if(!response.ok)throw new Error(`MCP request failed (${response.status}): ${await response.text()}`);
  const body=await response.json() as {result?:T;error?:{message:string}};
  if(body.error)throw new Error(`MCP ${method} failed: ${body.error.message}`);
  if(!body.result)throw new Error(`MCP ${method} returned no result.`);
  return body.result;
}

test.describe.serial("promotional feature evidence",()=>{
  test.beforeAll(async()=>{
    api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":uiToken}});
    const created=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name:"Daymark Creative Studio"}});
    department=created.id;
    await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:department}});
    const coordinator=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Creative Lead",provider:"codex",departmentId:department}});
    const worker=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Scriptwriter",provider:"claude",departmentId:department}});
    const designer=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Visual Designer",provider:"antigravity",departmentId:department}});
    const tester=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Story Editor",provider:"codex",departmentId:department}});
    agentIds.push(coordinator.id,worker.id,designer.id,tester.id);
    coordinatorId=coordinator.id;workerId=worker.id;designerId=designer.id;testerId=tester.id;
    await apiJson("/api/flow/setCoordinator",{method:"POST",data:{departmentId:department,agentId:coordinatorId}});
    await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId:department,stages:[[designerId,workerId],[testerId]]}});
    const conversation=await apiJson<{id:string}>("/api/chat/conversations",{method:"POST",data:{kind:"general",agent:null,title:"Daymark launch planning"}});
    conversationId=conversation.id;
    await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:department}});
  });

  test.afterAll(async()=>{
    if(inboundEnabled)await api.fetch("/api/inbound/setEnabled",{method:"POST",data:{enabled:false}}).catch(()=>{});
    if(inboundTokenId)await api.fetch("/api/inbound/revokeToken",{method:"POST",data:{tokenId:inboundTokenId}}).catch(()=>{});
    if(department){
      await api.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
      for(const id of agentIds)await api.fetch("/api/agents/"+encodeURIComponent(id),{method:"DELETE"}).catch(()=>{});
      await api.fetch("/api/departments/"+encodeURIComponent(department),{method:"DELETE"}).catch(()=>{});
    }
    await api?.dispose();
  });

  test("coordinator turns a request into a reviewable plan",async({page})=>{
    await isolateProviders(page);
    await page.addInitScript(()=>localStorage.setItem("tasks-view","list"));
    await page.goto("/?token="+uiToken);
    await page.screenshot({path:join(evidence,"promo-sequence-01-virtual-office.png"),fullPage:true});
    await page.locator(".agent-label").filter({hasText:"Scriptwriter"}).click();
    await page.locator(`[data-department-panel-for="${workerId}"]`).getByRole("button",{name:/Send direct message/}).click();
    await expect(page.getByRole("heading",{name:"Private chat: Scriptwriter"})).toBeVisible();
    await page.locator(".chat-info-button").click();
    await expect(page.locator("#chat-info")).toContainText("Only this agent can see and respond in this chat");
    await page.locator(".composer-input textarea").fill("Review the Daymark launch script and suggest one improvement to its opening.");
    await page.getByRole("button",{name:"Send",exact:true}).click();
    await expect(page.locator(".chat-message.from-agent")).toContainText("test response; no agent was called");
    await page.screenshot({path:join(evidence,"promo-sequence-02-private-chat.png"),fullPage:true});
    await page.locator(".chat-info-button").click();
    await page.getByRole("button",{name:/Conversations/}).click();
    await page.getByRole("searchbox",{name:"Search conversations"}).fill("Daymark launch planning");
    await page.locator(".conversation-item").filter({hasText:"Daymark launch planning"}).click();
    const toggle=page.locator(".coordinator-toggle-chat");
    await expect(toggle).toHaveAttribute("aria-checked","false");
    await toggle.click();
    await expect(toggle).toHaveAttribute("aria-checked","true");
    await page.locator(".composer-input textarea").fill("Plan a 30-second launch video for Daymark, a fictional focus app. Research its main benefit, draft a script, then review it for clarity.");
    await page.screenshot({path:join(evidence,"promo-sequence-03-brief-in-general-chat.png"),fullPage:true});
    await page.locator(".composer-input textarea").fill("[sim:plan] Plan a 30-second launch video for Daymark, a fictional focus app. Research its main benefit, draft a script, then review it for clarity.");
    await page.locator(".composer-send").click();
    const plan=page.locator(".plan-card.is-draft");
    await expect(plan).toBeVisible({timeout:15_000});
    await expect(plan).toContainText("Scriptwriter");
    await expect(plan).toContainText("Visual Designer");
    await expect(plan).toContainText("Story Editor");
    await expect(plan).toContainText("Approve and start");
    await page.screenshot({path:join(evidence,"coordinator-plan.png"),fullPage:true});
    await page.screenshot({path:join(evidence,"promo-sequence-04-plan-with-parallel-stage.png"),fullPage:true});
  });

  test("Tasks shows the coordinator draft before any agents run",async({page})=>{
    await isolateProviders(page);
    await page.addInitScript(()=>localStorage.setItem("tasks-view","list"));
    await page.goto("/?token="+uiToken);
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    const drawer=page.getByRole("complementary",{name:"Tasks"});
    await expect(drawer).toBeVisible();
    await expect(drawer.locator(".tk-row").first()).toContainText("Daymark");
    await expect(drawer.locator(".tk-row").first()).toContainText("Pending");
    await expect(drawer.locator(".tk-row").first()).toContainText("Waiting for your approval of the plan");
    await drawer.screenshot({path:join(evidence,"tasks-pending-plan.png")});
    await drawer.screenshot({path:join(evidence,"promo-sequence-05-awaiting-approval.png")});
    await drawer.locator(".tk-row").first().getByRole("button",{name:"Open the plan"}).click();
    const plan=page.locator(".plan-card.is-draft");
    await expect(plan).toBeVisible();
    await plan.getByRole("button",{name:"Approve and start"}).click();
    await expect.poll(async()=>apiJson<{flow:{status:string;steps:{status:string}[]}|null}>(`/api/departments/${department}/flow`).then(s=>s.flow?.status)).toBe("running");
    await expect(page.locator(".flow-scene-banner")).toContainText("Visual Designer");
    await expect(page.locator(".flow-scene-banner")).toContainText("Scriptwriter");
    await page.screenshot({path:join(evidence,"promo-sequence-06-team-working.png"),fullPage:true});
    await expect.poll(async()=>apiJson<{flow:{status:string}|null}>(`/api/departments/${department}/flow`).then(s=>s.flow?.status),{timeout:15_000}).toBe("done");
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    const completed=page.getByRole("complementary",{name:"Tasks"});
    await expect(completed.locator(".tk-row").first()).toContainText("Done");
    await completed.screenshot({path:join(evidence,"promo-sequence-07-task-complete.png")});
  });

  test("an external MCP caller leaves a request pending in the Tasks Inbox",async({page})=>{
    inboundPort=await reservePort();
    await apiJson("/api/inbound/setPort",{method:"POST",data:{port:inboundPort}});
    const created=await apiJson<{token:{id:string};secret:string;url:string}>("/api/inbound/createToken",{method:"POST",data:{scope:"department",departmentId:department,name:"Creator Studio assistant"}});
    inboundTokenId=created.token.id;
    await apiJson("/api/inbound/setEnabled",{method:"POST",data:{enabled:true}});
    inboundEnabled=true;

    const initialized=await mcpRpc<{serverInfo:{name:string}}>(created.url,created.secret,1,"initialize",{protocolVersion:"2025-06-18",capabilities:{},clientInfo:{name:"creator-studio-assistant",version:"1.0.0"}});
    expect(initialized.serverInfo.name).toBe("sheansuke-coordinator");
    const listed=await mcpRpc<{tools:{name:string}[]}>(created.url,created.secret,2,"tools/list");
    expect(listed.tools.some(item=>item.name==="submit_task")).toBe(true);
    const submission=await mcpRpc<{content:{text:string}[];isError:boolean}>(created.url,created.secret,3,"tools/call",{name:"submit_task",arguments:{title:"Plan the Daymark launch video",text:"Create a concise 30-second launch video for Daymark, a fictional focus app."}});
    expect(submission.isError).toBe(false);
    expect(submission.content[0]?.text).toContain('"status": "pending"');

    await isolateProviders(page);
    await page.addInitScript(()=>localStorage.setItem("tasks-view","list"));
    await page.goto("/?token="+uiToken);
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    const drawer=page.getByRole("complementary",{name:"Tasks"});
    await expect(drawer.getByRole("heading",{name:"Inbox"})).toBeVisible();
    await expect(drawer).toContainText("Creator Studio assistant");
    await expect(drawer).toContainText("Plan the Daymark launch video");
    await expect(drawer).toContainText("This text came from another tool, not from you.");
    await expect(drawer.getByLabel("Mode")).toHaveValue("simulated");
    await drawer.screenshot({path:join(evidence,"mcp-tasks-inbox.png")});
  });
});
