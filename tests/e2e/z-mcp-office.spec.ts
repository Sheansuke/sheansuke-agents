import {mkdirSync,rmSync,writeFileSync} from "node:fs";
import {createServer} from "node:net";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {expect,request as playwrightRequest,test,type APIRequestContext} from "@playwright/test";

// Office operations over the REAL inbound MCP server of the isolated test app (no model, no client and no quota is used):
// get_office_status, model/effort checks, the proposal card for a model change, get_agent with skills and get_office_events.
// The provider used for model checks is `cursor`, which has no model catalog, so the app never starts a real client here.
// Screenshots are written only when SHEANSUKE_EVIDENCE_DIR is set (they are not part of the repository by default).
const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const uiToken="playwright-fixture-token-not-a-secret";
const outDir=process.env.SHEANSUKE_EVIDENCE_DIR?join(process.env.SHEANSUKE_EVIDENCE_DIR,"mcp-office"):"";
let api:APIRequestContext;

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
async function rpc(url:string,secret:string,method:string,params?:object){
  const response=await fetch(url,{method:"POST",headers:{"content-type":"application/json",authorization:`Bearer ${secret}`},body:JSON.stringify({jsonrpc:"2.0",id:1,method,...(params?{params}:{})})});
  return {status:response.status,body:await response.json().catch(()=>null) as any};
}
async function tool(url:string,secret:string,name:string,args:object={}){
  const {body}=await rpc(url,secret,"tools/call",{name,arguments:args});
  const text=body.result.content[0].text as string;
  let answer:any=text;try{answer=JSON.parse(text)}catch{/* a plain sentence */}
  return {isError:!!body.result.isError,answer};
}

const dept={id:"",name:"Office Lab",coordinator:"Office Lead",worker:"Olga"};
let writer={url:"",secret:"",id:""},reader={url:"",secret:"",id:""},tasksOnly={url:"",secret:"",id:""};
let workerId="",warningFolderId="",warningFolderPath="";

test.describe.serial("MCP office operations (real server, no model)",()=>{
  test.beforeAll(async()=>{
    api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":uiToken}});
    const created=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name:dept.name}});
    dept.id=created.id;
    await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:dept.id}});
    const lead=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:dept.coordinator,provider:"codex",departmentId:dept.id}});
    const worker=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:dept.worker,provider:"claude",departmentId:dept.id}});
    workerId=worker.id;
    await apiJson("/api/flow/setCoordinator",{method:"POST",data:{departmentId:dept.id,agentId:lead.id}});
    await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId:dept.id,stages:[[worker.id]]}});
    await apiJson("/api/flow/setCoordinatorEnabled",{method:"POST",data:{departmentId:dept.id,enabled:true}});
    await apiJson("/api/chat/conversations",{method:"POST",data:{kind:"general",agent:null,title:"Office"}});
    // The model checks use `cursor` (no client catalog): the user's selection is the only list.
    const enabled=await api.fetch("/api/providers",{method:"PUT",data:{id:"cursor",enabled:true,selectedModels:["office-model-1"]}});
    if(!enabled.ok())throw new Error(`Could not enable the test provider (${enabled.status()})`);
    await apiJson("/api/inbound/setPort",{method:"POST",data:{port:await freePort()}});
    const make=async(name:string,config?:string)=>{
      const made=await apiJson<{token:{id:string};secret:string;url:string}>("/api/inbound/createToken",{method:"POST",data:{name,scope:"department",departmentId:dept.id,...(config?{config}:{})}});
      return {url:made.url,secret:made.secret,id:made.token.id};
    };
    writer=await make("office-writer","write");reader=await make("office-reader","read");tasksOnly=await make("office-plain");
    await apiJson("/api/inbound/setEnabled",{method:"POST",data:{enabled:true}});
    if(outDir)mkdirSync(outDir,{recursive:true});
  });
  test.afterAll(async()=>{
    for(const t of [writer.id,reader.id,tasksOnly.id])if(t)await api?.fetch("/api/inbound/revokeToken",{method:"POST",data:{tokenId:t}}).catch(()=>{});
    await api?.fetch("/api/inbound/setEnabled",{method:"POST",data:{enabled:false}}).catch(()=>{});
    await api?.fetch("/api/providers",{method:"PUT",data:{id:"cursor",enabled:false,selectedModels:null}}).catch(()=>{});
    if(warningFolderId)await api?.fetch(`/api/departments/${dept.id}/folders/${encodeURIComponent(warningFolderId)}`,{method:"DELETE"}).catch(()=>{});
    if(warningFolderPath)rmSync(warningFolderPath,{recursive:true,force:true});
    await api?.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
    await api?.dispose();
  });

  let cursor="";
  let agentId="";

  test("1. the new tools exist for each token level and an older client still sees every older tool",async()=>{
    const plain=(await rpc(tasksOnly.url,tasksOnly.secret,"tools/list")).body.result.tools.map((t:{name:string})=>t.name) as string[];
    expect(plain).toEqual(["list_departments","submit_task","list_tasks","get_task_status","get_plan","get_coordinator_reply","send_followup","get_office_status","get_office_events","get_app_context"]);
    const write=(await rpc(writer.url,writer.secret,"tools/list")).body.result.tools.map((t:{name:string})=>t.name) as string[];
    expect(write).toEqual(expect.arrayContaining(["list_models","propose_set_agent_model","create_agent","list_providers"]));
    expect(plain).not.toContain("list_models");
    const denied=await tool(tasksOnly.url,tasksOnly.secret,"list_models",{provider:"cursor"});
    expect(denied.isError).toBe(true);
    expect(JSON.stringify(denied.answer)).toContain("inbound.configNotAllowed");
  });

  test("2. get_office_status: coordinator, agents with configuration vs. activity, scope by token",async()=>{
    const first=await tool(reader.url,reader.secret,"get_office_events");
    expect(first.isError).toBe(false);
    cursor=first.answer.cursor;
    const status=await tool(reader.url,reader.secret,"get_office_status");
    expect(status.isError,JSON.stringify(status.answer)).toBe(false);
    const office=status.answer.departments[0];
    expect(office).toMatchObject({id:dept.id,coordinator:{name:dept.coordinator},planning:{on:true}});
    const worker=office.agents.items.find((a:any)=>a.name===dept.worker);
    expect(worker).toMatchObject({enabled:true,inFlow:true,activity:"idle"});
    expect(office.agents.running,"enabled and in the flow does not mean working").toBe(0);
    const plain=await tool(tasksOnly.url,tasksOnly.secret,"get_office_status");
    expect(plain.answer.departments[0].agents,"agents need configuration access").toBeUndefined();
    expect(plain.answer.departments[0].coordinator).toEqual({id:expect.any(String),name:dept.coordinator});
    const bad=await tool(reader.url,reader.secret,"get_office_status",{taskFilter:"nope"});
    expect(bad.isError).toBe(true);
  });

  test("3. model and thinking level: valid, incompatible and omitted; the user's selection binds; nothing is replaced",async()=>{
    const providers=await tool(writer.url,writer.secret,"list_providers");
    const cursorProvider=providers.answer.providers.find((p:any)=>p.id==="cursor");
    expect(cursorProvider.setup.models).toMatchObject({restricted:true,selectedByUser:["office-model-1"]});
    expect(cursorProvider.setup.effortLevels).toEqual([]);
    const models=await tool(writer.url,writer.secret,"list_models",{provider:"cursor"});
    expect(models.answer.catalog).toMatchObject({state:"unavailable",source:"userSelection"});
    expect(models.answer.models[0]).toMatchObject({id:"office-model-1",effort:{mode:"unknown"}});
    const ok=await tool(writer.url,writer.secret,"create_agent",{name:"Modelo Uno",provider:"cursor",model:"office-model-1"});
    expect(ok.isError,JSON.stringify(ok.answer)).toBe(false);
    expect(ok.answer).toMatchObject({model:"office-model-1",effort:null,setupVerification:"userSelection"});
    agentId=ok.answer.agentId;
    const notSelected=await tool(writer.url,writer.secret,"create_agent",{name:"Modelo Dos",provider:"cursor",model:"other-model"});
    expect(notSelected.isError).toBe(true);
    expect(String(notSelected.answer)).toContain("inbound.modelNotSelected");
    expect(String(notSelected.answer)).toContain("office-model-1");
    const level=await tool(writer.url,writer.secret,"create_agent",{name:"Modelo Tres",provider:"cursor",model:"office-model-1",effort:"high"});
    expect(level.isError).toBe(true);
    expect(String(level.answer)).toContain("inbound.effortNotSupported");
    const old=await tool(writer.url,writer.secret,"create_agent",{name:"Viejo",provider:"cursor"});
    expect(old.isError,"an older client sends neither field").toBe(false);
    expect(old.answer).toMatchObject({model:null,effort:null});
    const list=await tool(reader.url,reader.secret,"list_agents");
    const names=list.answer.agents.map((a:any)=>a.name);
    expect(names).toEqual(expect.arrayContaining(["Modelo Uno","Viejo"]));
    expect(names).not.toContain("Modelo Dos");
    expect(names).not.toContain("Modelo Tres");
    expect(list.answer.agents.find((a:any)=>a.name==="Modelo Uno")).toMatchObject({provider:"cursor",model:"office-model-1",effort:null});
  });

  test("4. a model change is a proposal: nothing changes until the user applies it in the app, and the card reads well in dark, light and 420 px",async({browser})=>{
    const proposal=await tool(writer.url,writer.secret,"propose_set_agent_model",{agentId,model:null});
    expect(proposal.isError,JSON.stringify(proposal.answer)).toBe(false);
    expect(proposal.answer.status).toBe("pending");
    expect(proposal.answer.summary).toContain("default model");
    expect((await tool(reader.url,reader.secret,"get_agent",{id:agentId})).answer.model).toBe("office-model-1");
    const same=await tool(writer.url,writer.secret,"propose_set_agent_model",{agentId,model:"office-model-1"});
    expect(same.isError).toBe(true);
    expect(String(same.answer)).toContain("inbound.noChange");
    for(const [name,dark,width] of [["dark",true,1440],["light-420",false,420],["dark-420",true,420]] as const){
      const context=await browser.newContext({viewport:{width,height:width===420?900:1000},baseURL:origin+"/"});
      const page=await context.newPage();
      await page.route("**/*",route=>new URL(route.request().url()).origin===origin?route.continue():route.abort());
      await page.addInitScript(([isDark])=>{localStorage.setItem("tasks-view","list");if(isDark)localStorage.setItem("department-theme","dark")},[dark] as const);
      await page.goto("/?token="+uiToken);
      await page.getByRole("button",{name:"Open the department's tasks"}).click();
      const drawer=page.getByRole("complementary",{name:"Tasks"});
      await drawer.getByRole("button",{name:/^Proposed changes/}).click();
      const card=drawer.locator(".ib-card",{hasText:"Agent model"}).first();
      await expect(card).toBeVisible({timeout:15_000});
      await expect(card).toContainText("Modelo Uno");
      await expect(card).toContainText("(client default)");
      await expect(card).toContainText("starts a new session");
      const apply=card.getByRole("button",{name:"Apply"});
      await apply.focus();
      await expect(apply).toBeFocused();
      await page.keyboard.press("Tab");
      await expect(card.getByRole("button",{name:"Reject"})).toBeFocused();
      const overflow=await page.evaluate(()=>({page:document.documentElement.scrollWidth-window.innerWidth,card:(()=>{const c=document.querySelector<HTMLElement>(".ib-card");return c?c.scrollWidth-c.clientWidth:0})()}));
      expect(overflow.page,"no horizontal overflow of the page").toBeLessThanOrEqual(1);
      expect(overflow.card,"the text wraps inside the card").toBeLessThanOrEqual(1);
      if(outDir){await card.scrollIntoViewIfNeeded();await page.screenshot({path:join(outDir,`model-proposal-${name}.png`)})}
      await context.close();
    }
    // The user applies it in the app.
    const context=await browser.newContext({viewport:{width:1440,height:1000},baseURL:origin+"/"});
    const page=await context.newPage();
    await page.route("**/*",route=>new URL(route.request().url()).origin===origin?route.continue():route.abort());
    await page.addInitScript(()=>localStorage.setItem("tasks-view","list"));
    await page.goto("/?token="+uiToken);
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    const drawer=page.getByRole("complementary",{name:"Tasks"});
    await drawer.getByRole("button",{name:/^Proposed changes/}).click();
    const card=drawer.locator(".ib-card",{hasText:"Agent model"}).first();
    await card.getByRole("button",{name:"Apply"}).click();
    await expect.poll(async()=>(await tool(reader.url,reader.secret,"get_agent",{id:agentId})).answer.model,{timeout:15_000}).toBeNull();
    await context.close();
  });

  test("5. get_agent gives the context and get_office_events says what changed, with stable ids and per-token privacy",async()=>{
    const agent=await tool(reader.url,reader.secret,"get_agent",{id:agentId,skills:"summary"});
    expect(agent.answer).toMatchObject({id:agentId,provider:"cursor",role:"worker",flow:{inFlow:false}});
    expect(agent.answer.skills.state).toBe("read");
    expect(agent.answer.skills.precedence).toContain("own skill wins");
    expect(JSON.stringify(agent.answer)).not.toMatch(/[A-Za-z]:\\\\|SKILL\.md/);
    const events=await tool(reader.url,reader.secret,"get_office_events",{cursor,limit:100});
    expect(events.isError,JSON.stringify(events.answer)).toBe(false);
    const types=events.answer.events.map((e:any)=>e.type) as string[];
    expect(types).toEqual(expect.arrayContaining(["config.created","config.changed"]));
    const changed=events.answer.events.filter((e:any)=>e.type==="config.changed"&&e.resource.id===agentId);
    expect(changed.length).toBeGreaterThan(0);
    expect(changed.some((e:any)=>e.detail.fields.includes("model"))).toBe(true);
    for(const e of events.answer.events)expect(e).toMatchObject({id:expect.stringMatching(/^evt_/),at:expect.any(String),departmentId:dept.id,resource:{type:expect.any(String),id:expect.any(String)}});
    expect(types.filter(t=>t.startsWith("proposal."))).toEqual([]);
    // The proposal events belong to the writer only.
    const own=await tool(writer.url,writer.secret,"get_office_events",{limit:100});
    expect(own.answer.events.map((e:any)=>e.type)).toEqual(expect.arrayContaining(["proposal.proposed","proposal.applied"]));
    const again=await tool(reader.url,reader.secret,"get_office_events",{cursor,limit:100});
    expect(again.answer.events.map((e:any)=>e.id)).toEqual(events.answer.events.map((e:any)=>e.id));
    const caught=await tool(reader.url,reader.secret,"get_office_events",{cursor:events.answer.cursor});
    expect(caught.answer.events).toEqual([]);
    const stolen=await tool(writer.url,writer.secret,"get_office_events",{cursor});
    expect(stolen.isError).toBe(true);
    expect(String(stolen.answer)).toContain("inbound.cursorInvalid");
    const plain=await tool(tasksOnly.url,tasksOnly.secret,"get_office_events",{limit:100});
    expect(plain.answer.events.map((e:any)=>e.type).filter((t:string)=>t.startsWith("config.")),"no configuration access, no configuration events").toEqual([]);
    expect(JSON.stringify(events.answer)).not.toContain("office-model-1");
  });

  test("6. the coordinator approval shows what the agent will inherit, as it is now, and refuses what changed after the card was shown",async({browser})=>{
    const apply=async(proposalId:string)=>{const r=await api.fetch("/api/inbound/applyProposal",{method:"POST",data:{proposalId}});expect(r.ok(),await r.text()).toBe(true)};
    const filed=async(name:string,args:object)=>{const r=await tool(writer.url,writer.secret,name,args);expect(r.isError,JSON.stringify(r.answer)).toBe(false);return r.answer.proposalId as string};
    await apply(await filed("propose_set_instructions",{agentId:dept.worker,instructions:"Escribe con cuidado y cita tus fuentes.\n<script>alert(1)</script> **no es markdown**"}));
    await apply(await filed("propose_add_skill",{agentId:dept.worker,name:"own-review",description:"Review before delivering",body:"Read the diff twice."}));
    await apply(await filed("propose_add_skill",{name:"shared-style",description:"House style for every agent",body:"Short sentences. No jargon."}));
    const createDepartmentSkill=async(name:string)=>apiJson(`/api/departments/${dept.id}/skills`,{method:"POST",data:{name,description:`Fixture ${name}`,body:`Content for ${name}.`}});
    await createDepartmentSkill("off-skill");
    await createDepartmentSkill("own-review"); // The worker's own copy takes precedence.
    await apiJson(`/api/agents/${workerId}/skill-switches`,{method:"PUT",data:{origin:"department",name:"off-skill",enabled:false}});
    // Invalid UTF-8 produces a real read notice without depending on OS-specific file permissions.
    warningFolderPath=join(tmpdir(),`sheansuke-mcp-office-skill-warning-${Date.now()}`);
    const brokenSkill=join(warningFolderPath,".agents","skills","broken-skill");
    mkdirSync(brokenSkill,{recursive:true});
    writeFileSync(join(brokenSkill,"SKILL.md"),Buffer.from([0xff,0xfe,0xfd]));
    warningFolderId=(await apiJson<{folder:{id:string}}>(`/api/departments/${dept.id}/folders`,{method:"POST",data:{path:warningFolderPath,confirmBroad:false}})).folder.id;
    // With automatic accepting a shared skill or the coordinator's changes would have waited; here the user applied them by hand.
    const proposal=await filed("propose_set_coordinator",{agentId:dept.worker,planning:true});
    expect(proposal).toBeTruthy();
    for(const [name,dark,width] of [["dark",true,1440],["light-420",false,420],["dark-420",true,420]] as const){
      const context=await browser.newContext({viewport:{width,height:width===420?900:1100},baseURL:origin+"/"});
      const page=await context.newPage();
      await page.route("**/*",route=>new URL(route.request().url()).origin===origin?route.continue():route.abort());
      await page.addInitScript(([isDark])=>{localStorage.setItem("tasks-view","list");if(isDark)localStorage.setItem("department-theme","dark")},[dark] as const);
      await page.goto("/?token="+uiToken);
      await page.getByRole("button",{name:"Open the department's tasks"}).click();
      const drawer=page.getByRole("complementary",{name:"Tasks"});
      await drawer.getByRole("button",{name:/^Proposed changes/}).click();
      const card=drawer.locator(".ib-card",{hasText:"Coordinator"}).first();
      await expect(card).toBeVisible({timeout:15_000});
      const inherit=card.getByRole("region",{name:"What it will inherit as coordinator"});
      await expect(inherit).toBeVisible();
      await expect(inherit).toContainText("own-review");
      await expect(inherit).toContainText("shared-style");
      await expect(inherit).toContainText("department");
      const notApplied=inherit.getByText("Skills that do not apply (name only)");
      await expect(notApplied).toBeVisible();
      const notAppliedList=notApplied.locator("xpath=..");
      await expect(notAppliedList).toContainText("off-skill");
      await expect(notAppliedList).toContainText("switched off");
      await expect(notAppliedList).toContainText("own-review");
      await expect(notAppliedList).toContainText("replaced");
      const notices=inherit.getByRole("alert");
      await expect(notices).toBeVisible();
      await expect(notices).toContainText("SKILL.md is not UTF-8 text");
      await expect(card.getByRole("button",{name:"Apply"})).toBeDisabled();
      await notices.getByRole("button",{name:"I reviewed the notices"}).click();
      await expect(notices).toBeHidden();
      await expect(card.getByRole("button",{name:"Apply"})).toBeEnabled();
      await inherit.getByText(/^Instructions \(/).click();
      await expect(inherit).toContainText("<script>alert(1)</script> **no es markdown**");
      expect(await inherit.locator("script").count(),"skill and instruction text is plain data").toBe(0);
      const overflow=await page.evaluate(()=>({page:document.documentElement.scrollWidth-window.innerWidth,card:(()=>{const c=document.querySelector<HTMLElement>(".ib-card");return c?c.scrollWidth-c.clientWidth:0})()}));
      expect(overflow.page).toBeLessThanOrEqual(1);
      expect(overflow.card).toBeLessThanOrEqual(1);
      const apply=card.getByRole("button",{name:"Apply"});
      await apply.focus();
      await expect(apply).toBeFocused();
      if(outDir){await card.scrollIntoViewIfNeeded();await page.screenshot({path:join(outDir,`coordinator-inherit-${name}.png`)})}
      await context.close();
    }
    // The card is on screen, then the agent changes: Apply must refuse, the card must update and a second Apply (after seeing it) succeeds.
    const context=await browser.newContext({viewport:{width:1440,height:1100},baseURL:origin+"/"});
    const page=await context.newPage();
    await page.route("**/*",route=>new URL(route.request().url()).origin===origin?route.continue():route.abort());
    await page.addInitScript(()=>localStorage.setItem("tasks-view","list"));
    await page.goto("/?token="+uiToken);
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    const drawer=page.getByRole("complementary",{name:"Tasks"});
    await drawer.getByRole("button",{name:/^Proposed changes/}).click();
    const card=()=>drawer.locator(".ib-card",{hasText:"Coordinator"}).first();
    await expect(card()).toContainText("own-review",{timeout:15_000});
    const initialNotice=card().getByRole("alert").filter({hasText:"SKILL.md is not UTF-8 text"});
    await expect(initialNotice).toBeVisible();
    await initialNotice.getByRole("button",{name:"I reviewed the notices"}).click();
    await expect(initialNotice).toBeHidden();
    // Stop the page from refreshing by itself while the change is made behind its back.
    await page.route("**/api/inbound/proposals",route=>route.fulfill({status:500,body:"paused"}));
    await apply(await filed("propose_add_skill",{agentId:dept.worker,name:"late-skill",description:"Added after the card was shown",body:"Late."}));
    await card().getByRole("button",{name:"Apply"}).click();
    await expect(drawer).toContainText("changed after the card was shown");
    expect((await tool(reader.url,reader.secret,"get_coordinator")).answer.coordinator.name,"nothing was applied").toBe(dept.coordinator);
    await page.unroute("**/api/inbound/proposals");
    await page.getByRole("button",{name:"Refresh"}).first().click().catch(()=>{});
    // The card now says what changed since it was shown and Apply stays off until the person acknowledges it (nothing is acknowledged silently).
    const alert=card().getByRole("alert").filter({hasText:"Changed since you saw it"});
    await expect(alert).toBeVisible({timeout:15_000});
    await expect(alert).toContainText("Skill added: late-skill");
    await expect(card().getByRole("button",{name:"Apply"})).toBeDisabled();
    await expect(card()).toContainText("late-skill");
    if(outDir){await card().scrollIntoViewIfNeeded();await page.screenshot({path:join(outDir,"coordinator-inherit-changed.png")});await page.evaluate(()=>document.documentElement.setAttribute("data-theme","dark"));await page.setViewportSize({width:420,height:900});await alert.scrollIntoViewIfNeeded();await page.screenshot({path:join(outDir,"coordinator-inherit-changed-dark-420.png")});await page.evaluate(()=>document.documentElement.setAttribute("data-theme","light"));await page.setViewportSize({width:1440,height:1100})}
    await alert.getByRole("button",{name:"I reviewed the changes"}).click();
    await expect(alert).toBeHidden();
    await expect(card().getByRole("button",{name:"Apply"})).toBeEnabled();
    await card().getByRole("button",{name:"Apply"}).click();
    await expect.poll(async()=>(await tool(reader.url,reader.secret,"get_coordinator")).answer.coordinator.name,{timeout:15_000}).toBe(dept.worker);
    await context.close();
  });
});
