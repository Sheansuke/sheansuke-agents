import {createServer} from "node:net";
import {mkdtemp,mkdir,rm,writeFile} from "node:fs/promises";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

// A complete, provider-free MCP migration rehearsal. All agent answers use the
// app's simulation mode; this test never uses a real provider subscription.
const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const uiToken="playwright-fixture-token-not-a-secret";
const repo=fileURLToPath(new URL("../..",import.meta.url));
const evidence=process.env.SHEANSUKE_EVIDENCE_DIR??join(repo,"evidencias");
let api:APIRequestContext;
let departmentId="";
let folderId="";
let fixtureFolder="";
let tokenId="";
let inboundEnabled=false;

async function apiJson<T>(path:string,init?:Parameters<APIRequestContext["fetch"]>[1]):Promise<T>{
  const response=await api.fetch(path,init);
  if(!response.ok())throw new Error(`E2E setup failed (${response.status()}): ${path} ${await response.text()}`);
  return response.json() as Promise<T>;
}
async function freePort():Promise<number>{
  const server=createServer();
  await new Promise<void>((resolve,reject)=>{server.once("error",reject);server.listen(0,"127.0.0.1",resolve)});
  const address=server.address();
  if(!address||typeof address==="string")throw new Error("Could not reserve an MCP test port.");
  await new Promise<void>((resolve,reject)=>server.close(error=>error?reject(error):resolve()));
  return address.port;
}
async function rpc<T>(url:string,secret:string,id:number,method:string,params:object={}):Promise<T>{
  const response=await fetch(url,{method:"POST",headers:{authorization:`Bearer ${secret}`,"content-type":"application/json"},body:JSON.stringify({jsonrpc:"2.0",id,method,params})});
  if(!response.ok)throw new Error(`MCP ${method} failed (${response.status()}): ${await response.text()}`);
  const body=await response.json() as {result?:T;error?:{message:string}};
  if(body.error)throw new Error(`MCP ${method} failed: ${body.error.message}`);
  if(!body.result)throw new Error(`MCP ${method} returned no result.`);
  return body.result;
}
async function callTool<T>(url:string,secret:string,id:number,name:string,args:object={}):Promise<T>{
  const result=await rpc<{content:{text:string}[];isError:boolean}>(url,secret,id,"tools/call",{name,arguments:args});
  if(result.isError)throw new Error(`MCP tool ${name} failed: ${result.content[0]?.text??"unknown error"}`);
  return JSON.parse(result.content[0].text) as T;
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

test("MCP configures a reusable team and hands it a simulated task",async({page})=>{
  test.setTimeout(90_000);
  api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":uiToken},timeout:5_000});
  // Provider integrations are enabled only as fixture metadata; every request
  // still goes through simulated mode and the browser blocks live chat calls.
  await api.fetch("/api/providers",{method:"PUT",data:{id:"codex",enabled:true}});
  await api.fetch("/api/providers",{method:"PUT",data:{id:"claude",enabled:true}});

  const port=await freePort();
  await apiJson("/api/inbound/setPort",{method:"POST",data:{port}});
  const access=await apiJson<{token:{id:string};secret:string;url:string}>("/api/inbound/createToken",{method:"POST",data:{scope:"all",name:"Playwright migration rehearsal",config:"write",cooldownSecs:0,burstAgents:20}});
  tokenId=access.token.id;
  await apiJson("/api/inbound/setEnabled",{method:"POST",data:{enabled:true}});inboundEnabled=true;
  await rpc(access.url,access.secret,1,"initialize",{protocolVersion:"2025-06-18",capabilities:{},clientInfo:{name:"playwright-migration-fixture",version:"1.0"}});
  const context=await callTool<{concepts?:unknown;tools?:unknown}>(access.url,access.secret,2,"get_app_context",{});
  expect(JSON.stringify(context).toLowerCase()).toContain("department");

  const created=await callTool<{departmentId:string}>(access.url,access.secret,3,"create_department",{name:"Content Studio · E2E"});
  departmentId=created.departmentId;
  const coordinator=await callTool<{agentId:string}>(access.url,access.secret,4,"create_agent",{department:"Content Studio · E2E",name:"Content Coordinator",provider:"codex"});
  const researcher=await callTool<{agentId:string}>(access.url,access.secret,5,"create_agent",{department:"Content Studio · E2E",name:"Idea Researcher",provider:"claude"});
  const writer=await callTool<{agentId:string}>(access.url,access.secret,6,"create_agent",{department:"Content Studio · E2E",name:"Script Writer",provider:"codex"});
  const reviewer=await callTool<{agentId:string}>(access.url,access.secret,7,"create_agent",{department:"Content Studio · E2E",name:"Quality Reviewer",provider:"claude"});
  const agents=[
    {id:researcher.agentId,name:"Idea Researcher",instruction:"Find a clear, audience-relevant angle and cite the brief.",skill:["idea-research","Compare candidate angles and return one recommendation with a short rationale."]},
    {id:writer.agentId,name:"Script Writer",instruction:"Write a concise video script with a strong opening and clear scene transitions.",skill:["short-video-script","Turn an approved angle into a short spoken script and scene outline."]},
    {id:reviewer.agentId,name:"Quality Reviewer",instruction:"Check that the script follows the brief and flag unsupported claims.",skill:["claim-review","Check each factual claim against the supplied brief and flag uncertainty."]},
  ];
  const proposals:{proposalId:string;summary:string}[]=[];
  let requestId=8;
  for(const agent of agents){
    const instructions=await callTool<{proposalId:string}>(access.url,access.secret,requestId++,"propose_set_instructions",{agentId:agent.id,instructions:agent.instruction});
    const skill=await callTool<{proposalId:string}>(access.url,access.secret,requestId++,"propose_add_skill",{agentId:agent.id,name:agent.skill[0],description:agent.instruction,body:agent.skill[1]});
    proposals.push(instructions,skill);
  }
  const flow=await callTool<{proposalId:string}>(access.url,access.secret,requestId++,"propose_set_flow",{department:"Content Studio · E2E",stages:[[researcher.agentId,writer.agentId],[reviewer.agentId]]});
  const coordinatorProposal=await callTool<{proposalId:string}>(access.url,access.secret,requestId++,"propose_set_coordinator",{agentId:coordinator.agentId,planning:true});
  proposals.push(flow,coordinatorProposal);

  // Attach only an isolated temporary folder so the new project context selector
  // is visible in evidence. It contains no user content and is removed in cleanup.
  await mkdir(evidence,{recursive:true});
  fixtureFolder=await mkdtemp(join(evidence,"fixture-mcp-migration-"));
  await writeFile(join(fixtureFolder,"brief.md"),"A short, friendly introduction to pixel-art games.\n","utf8");
  await apiJson(`/api/departments/${departmentId}/folders`,{method:"POST",data:{path:fixtureFolder,confirmBroad:false}}).then((r:{folder:{id:string}})=>{folderId=r.folder.id});
  await apiJson("/api/departments/active",{method:"PUT",data:{departmentId}});

  await isolateProviders(page);
  await page.setViewportSize({width:1600,height:1000});
  await page.addInitScript(()=>localStorage.setItem("tasks-view","list"));
  await page.goto("/?token="+uiToken);
  const scope=page.getByLabel("Active project");
  await expect(scope).toBeVisible();
  await expect(scope).toHaveValue("");
  await expect(page.getByText("Agents see every assigned source.")).toBeVisible();
  await page.screenshot({path:join(evidence,"mcp-migration-01-configured-team.png"),fullPage:true});

  // Review and apply the pending MCP proposals through the normal user-facing gate.
  await page.getByRole("button",{name:"Open the department's tasks"}).click();
  const tasks=page.getByRole("complementary",{name:"Tasks"});
  await expect(tasks.getByRole("heading",{name:"Proposed changes"})).toHaveCount(0);
  await tasks.getByRole("button",{name:/^Proposed changes/}).click();
  const proposed=tasks.getByRole("heading",{name:"Proposed changes"});
  await expect(proposed).toBeVisible({timeout:15_000});
  await expect(tasks).toContainText("This text came from another tool, not from you.");
  await tasks.screenshot({path:join(evidence,"mcp-migration-02-proposals-awaiting-review.png"),style:".ib-card .ib-why { font-size: 0 !important; } .ib-card .ib-why::after { content: 'If applied, this text guides agents in the department.'; font-size: 12px !important; }"});
  for(const proposal of proposals){
    const card=tasks.locator(".ib-card").filter({hasText:proposal.summary});
    await expect(card).toBeVisible();
    await card.getByRole("button",{name:"Apply",exact:true}).click();
    await expect.poll(async()=>callTool<{status:string}>(access.url,access.secret,requestId++,"get_proposal_status",{id:proposal.proposalId}).then(status=>status.status),{timeout:10_000}).toBe("applied");
  }
  await expect(tasks.getByText(/Change applied\./).last()).toBeVisible();
  await page.getByRole("button",{name:"Close tasks"}).click();
  await expect(page.locator(".agent-label").filter({hasText:"Idea Researcher"})).toBeVisible();
  await expect(page.locator(".agent-label").filter({hasText:"Script Writer"})).toBeVisible();
  await page.screenshot({path:join(evidence,"mcp-migration-03-team-ready.png"),fullPage:true});

  const submitted=await callTool<{inboxId:string}>(access.url,access.secret,requestId++,"submit_task",{
    department:"Content Studio · E2E",title:"Create a short video about pixel-art games",
    text:"[sim:plan] Create a short, friendly video introducing pixel-art games. Research one angle, write a script, and review it against the brief.",
  });
  expect(submitted.inboxId).toBeTruthy();
  await page.getByRole("button",{name:"Open the department's tasks"}).click();
  await tasks.getByRole("button",{name:"Tasks",exact:true}).click();
  await expect(tasks.getByRole("heading",{name:"Inbox"})).toBeVisible({timeout:15_000});
  await expect(tasks).toContainText("Create a short video about pixel-art games");
  await expect(tasks.getByLabel("Mode")).toHaveValue("simulated");
  await tasks.screenshot({path:join(evidence,"mcp-migration-04-task-inbox.png")});
  await tasks.getByRole("button",{name:"Accept",exact:true}).click();

  const plan=page.locator(".plan-card.is-draft");
  await expect(plan).toBeVisible({timeout:15_000});
  await expect(plan).toContainText("Idea Researcher");
  await expect(plan).toContainText("Script Writer");
  await expect(plan).toContainText("Quality Reviewer");
  await expect(plan).toContainText("Approve and start");
  await page.screenshot({path:join(evidence,"mcp-migration-05-coordinator-plan.png"),fullPage:true});
  await plan.getByRole("button",{name:"Approve and start"}).click();
  await expect.poll(async()=>apiJson<{flow:{status:string}|null}>(`/api/departments/${departmentId}/flow`).then(s=>s.flow?.status),{timeout:20_000}).toBe("running");
  await page.screenshot({path:join(evidence,"mcp-migration-06-team-working.png"),fullPage:true});
  await expect(page.getByRole("button",{name:/Flow 3\/3.*finished/})).toBeVisible({timeout:30_000});
  await tasks.getByRole("button",{name:"Done",exact:true}).click();
  const finishedTask=tasks.locator(".tk-row.is-done").filter({hasText:"Create a short video about pixel-art games"});
  await expect(finishedTask).toContainText("Done");
  await tasks.screenshot({path:join(evidence,"mcp-migration-07-task-complete.png")});
});

test.afterEach(async()=>{
  if(api){
    if(inboundEnabled)await api.fetch("/api/inbound/setEnabled",{method:"POST",data:{enabled:false}}).catch(()=>{});
    if(tokenId)await api.fetch("/api/inbound/revokeToken",{method:"POST",data:{tokenId}}).catch(()=>{});
    if(folderId&&departmentId)await api.fetch(`/api/departments/${departmentId}/folders/${encodeURIComponent(folderId)}`,{method:"DELETE"}).catch(()=>{});
    if(departmentId){
      await api.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
      await api.fetch(`/api/departments/${departmentId}`,{method:"DELETE"}).catch(()=>{});
    }
    if(fixtureFolder)await rm(fixtureFolder,{recursive:true,force:true}).catch(()=>{});
    await api.dispose();
  }
});
