import {mkdirSync} from "node:fs";
import {request as httpRequest} from "node:http";
import {createServer} from "node:net";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {deflateSync} from "node:zlib";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Locator,type Page} from "@playwright/test";

// Backlog and task queue. SIMULATED end to end: planning uses "[sim:plan]" and agents "[sim:fallo:<agent>]" (no provider is called and no model sees
// anything). The UI drives the real engine; the MCP client is a plain JSON-RPC caller against the REAL inbound MCP server of the isolated test app.
// Restart recovery, races and every state transition are covered by the Rust tests in modules/tasks/queue.rs, backlog.rs and modules/inbound-mcp/backlog.rs.
const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const uiToken="playwright-fixture-token-not-a-secret";
const evidence=process.env.SHEANSUKE_EVIDENCE_DIR??join(fileURLToPath(new URL("../..",import.meta.url)),"evidencias","task-backlog-queue");
mkdirSync(evidence,{recursive:true});
let api:APIRequestContext;
const lab={id:"",chat:"",worker:"Mia",other:"",otherChat:""};
const secrets:string[]=[];

function crc32(bytes:Buffer){let c,crc=0xffffffff;for(const byte of bytes){c=(crc^byte)&0xff;for(let k=0;k<8;k++)c=c&1?0xedb88320^(c>>>1):c>>>1;crc=(crc>>>8)^c}return (crc^0xffffffff)>>>0}
function chunk(type:string,data:Buffer){const body=Buffer.concat([Buffer.from(type),data]);const out=Buffer.alloc(12+data.length);out.writeUInt32BE(data.length,0);body.copy(out,4);out.writeUInt32BE(crc32(body),8+data.length);return out}
function png(width:number,height:number,shade:number){
  const header=Buffer.alloc(13);header.writeUInt32BE(width,0);header.writeUInt32BE(height,4);header[8]=8;header[9]=2;
  const rows=Buffer.alloc((width*3+1)*height);
  for(let y=0;y<height;y++){const at=y*(width*3+1);for(let x=0;x<width;x++){rows[at+1+x*3]=shade;rows[at+2+x*3]=Math.round(255*x/width);rows[at+3+x*3]=Math.round(255*y/height)}}
  return Buffer.concat([Buffer.from([0x89,0x50,0x4e,0x47,0x0d,0x0a,0x1a,0x0a]),chunk("IHDR",header),chunk("IDAT",deflateSync(rows)),chunk("IEND",Buffer.alloc(0))]);
}
async function apiJson<T>(path:string,init?:Parameters<APIRequestContext["fetch"]>[1]):Promise<T>{
  const response=await api.fetch(path,init);
  if(!response.ok())throw new Error(`E2E request failed (${response.status()}): ${path} ${await response.text()}`);
  return response.json() as Promise<T>;
}
const flowAction=<T=any>(action:string,data:object)=>apiJson<T>("/api/flow/"+action,{method:"POST",data});
async function isolateProviders(page:Page){
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if(url.origin!==origin)return route.abort();
    if(url.pathname==="/api/providers")return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname==="/api/chat"||url.pathname==="/api/chat/steer")return route.fulfill({status:503,body:"Provider calls are disabled in Playwright."});
    return route.continue();
  });
}
async function department(name:string,worker:string){
  const created=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name}});
  await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:created.id}});
  const coordinator=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:`${worker} Lead`,provider:"codex",departmentId:created.id}});
  const agent=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:worker,provider:"claude",departmentId:created.id}});
  await apiJson("/api/flow/setCoordinator",{method:"POST",data:{departmentId:created.id,agentId:coordinator.id}});
  await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId:created.id,stages:[[agent.id]]}});
  await apiJson("/api/flow/setCoordinatorEnabled",{method:"POST",data:{departmentId:created.id,enabled:true}});
  const chat=await apiJson<{id:string}>("/api/chat/conversations",{method:"POST",data:{kind:"general",agent:null,title:"Queue lab"}});
  return {id:created.id,chat:chat.id};
}
async function freePort():Promise<number>{
  const server=createServer();
  await new Promise<void>((resolve,reject)=>{server.once("error",reject);server.listen(0,"127.0.0.1",resolve)});
  const address=server.address();
  if(!address||typeof address==="string")throw new Error("no port");
  await new Promise<void>(resolve=>server.close(()=>resolve()));
  return address.port;
}
const queue=(department=lab.id)=>flowAction<any>("queueState",{departmentId:department});
const draft=(title:string,description="",criteria:string[]=[],department=lab.id)=>flowAction<any>("backlogSave",{departmentId:department,title,description:`[sim:plan] ${description}`.trim(),criteria,refs:[],clientRef:`seed-${title.replace(/\W+/g,"-")}`});
const enqueue=(id:string,key:string,department=lab.id)=>flowAction<any>("queueEnqueue",{departmentId:department,backlogId:id,mode:"simulated",language:"en",key});
const plans=async(department=lab.id)=>(await apiJson<any>(`/api/departments/${department}/flow`)).coordinator;
async function approveCurrentPlan(){
  const coordinator=await plans();
  expect(coordinator.plan?.status,"a plan draft is waiting").toBe("draft");
  await flowAction("planApprove",{planId:coordinator.plan.id});
}
const drawerOf=(page:Page)=>page.getByRole("complementary",{name:"Tasks"});
async function openTasks(page:Page,theme?:"dark"){
  page.on("pageerror",e=>console.log("PAGEERROR",e.message));
  await isolateProviders(page);
  await page.addInitScript(()=>localStorage.setItem("tasks-view","board"));
  if(theme)await page.addInitScript(()=>localStorage.setItem("department-theme","dark"));
  await page.goto("/?token="+uiToken);
  await page.getByRole("button",{name:"Open the department's tasks"}).click();
  await expect(drawerOf(page)).toBeVisible();
}
const tab=(page:Page,name:"Backlog"|"Queue")=>drawerOf(page).getByRole("button",{name:new RegExp(`^${name}`)});
async function resetLab(){
  // A clean slate between tests: stop what runs, let the queue settle (it pauses itself when a task is stopped or discarded), empty it, resume.
  const state=await queue();
  if(state.running?.flowId)await flowAction("stop",{flowId:state.running.flowId}).catch(()=>{});
  const coordinator=await plans();
  if(coordinator.plan?.status==="draft")await flowAction("planDiscard",{planId:coordinator.plan.id}).catch(()=>{});
  await expect.poll(async()=>(await queue()).running,{timeout:15_000}).toBeNull();
  for(const entry of (await queue()).pending)await flowAction("queueRemove",{departmentId:lab.id,entryId:entry.id}).catch(()=>{});
  await flowAction("queueResume",{departmentId:lab.id});
  const list=await flowAction<any>("backlogList",{departmentId:lab.id});
  for(const item of list.items)await flowAction("backlogDelete",{departmentId:lab.id,id:item.id}).catch(()=>{});
  await expect.poll(async()=>(await queue()).paused,{timeout:10_000}).toBe(false);
}
async function expectStage(title:string,stage:string){
  await expect.poll(async()=>{const s=await queue();return s.running?.title===title?s.running.stage:`${s.running?.title??"none"}/${s.running?.stage??""}`},{timeout:30_000,message:`${title} should reach ${stage}`}).toBe(stage);
}
const shot=(page:Page,name:string)=>page.screenshot({path:join(evidence,name)});

test.describe.serial("Task backlog and queue (simulated)",()=>{
  test.beforeAll(async()=>{
    api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":uiToken}});
    const suffix=test.info().workerIndex;
    const main=await department(`Backlog Lab ${suffix}`,lab.worker);
    lab.id=main.id;lab.chat=main.chat;
    const other=await department(`Other Studio ${suffix}`,"Omar");
    lab.other=other.id;lab.otherChat=other.chat;
    await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:lab.id}});
  });
  test.afterAll(async()=>{
    await resetLab().catch(()=>{});
    await api?.fetch("/api/inbound/setEnabled",{method:"POST",data:{enabled:false}}).catch(()=>{});
    await api?.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
    await api?.dispose();
  });
  test.beforeEach(async()=>{await resetLab();await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:lab.id}})});

  test("draft lists, department browsing and search",async({page})=>{
    for(let i=1;i<=15;i++)await draft("Pending example "+i);
    await draft("Other pending task");
    await openTasks(page);
    const drawer=drawerOf(page);
    await tab(page,"Backlog").click();
    const drafts=drawer.getByRole("list").filter({has:page.locator("[data-draft]")});
    await expect(drafts.locator("[data-draft]")).toHaveCount(16);
    expect(await drafts.evaluate(el=>el.scrollHeight>el.clientHeight)).toBe(true);
    await drawer.getByRole("button",{name:/Finished \(/}).hover();
    await shot(page,"12-backlog-many.png");
    await drawer.getByRole("button",{name:"New draft"}).click();
    const form=drawer.getByRole("form",{name:"New draft"});
    await form.getByLabel("Title").fill("List example");
    for(const name of [/Description/,/Acceptance criteria/]){
      const field=form.getByRole("textbox",{name});
      await field.pressSequentially("* First");
      await field.press("Enter");
      await field.pressSequentially("Second");
      await expect(field).toHaveValue("• First\n• Second");
      await field.press("Enter");
      await field.press("Enter");
      await expect(field).toHaveValue("• First\n• Second\n");
    }
    await page.route("**/references?*",route=>{
      const folder=new URL(route.request().url()).searchParams.get("q");
      return route.fulfill({json:folder?[{ref:"docs/guide.md",kind:"file"}]:[{ref:"docs",kind:"dir"}]});
    });
    await form.getByRole("button",{name:"Browse files"}).click();
    await form.getByRole("button",{name:/docs$/}).click();
    await form.getByRole("button",{name:/guide.md/}).click();
    await shot(page,"11-reference-browser.png");
    await form.getByRole("button",{name:/Remove: docs/}).click();
    await form.getByRole("button",{name:"Save draft"}).click();
    await expect(drawer.getByRole("region",{name:"Description"}).locator("ul li")).toHaveText(["First","Second"]);
    await expect(drawer.getByRole("region",{name:"Acceptance criteria"}).locator("ol li")).toHaveText(["First","Second"]);
    await drawer.getByRole("searchbox",{name:"Search drafts"}).fill("Other");
    await expect(drawer.locator("[data-draft]")).toHaveCount(1);
    await expect(drawer.locator("[data-draft]")).toContainText("Other pending task");
  });

  test("a draft is created, edited, given a picture and deleted without starting anything; the empty state and the form errors are clear",async({page})=>{
    await openTasks(page);
    const drawer=drawerOf(page);
    await tab(page,"Backlog").click();
    await expect(drawer.getByText("No drafts yet")).toBeVisible();
    await expect(drawer.getByText("Saving a draft starts nothing")).toBeVisible();
    await shot(page,"01-backlog-empty-light.png");
    // The form refuses an empty title and shows the limits.
    await drawer.getByRole("button",{name:"New draft"}).first().click();
    const form=drawer.getByRole("form",{name:"New draft"});
    await expect(form.getByRole("textbox",{name:"Title"})).toBeFocused();
    await expect(form.getByRole("button",{name:"Save draft"})).toBeDisabled();
    await form.getByRole("textbox",{name:"Description"}).fill("Only a description");
    await form.getByRole("button",{name:"Save draft"}).click();
    await expect(form.getByRole("alert").filter({hasText:"Write a title."})).toBeVisible();
    await expect(form.getByRole("textbox",{name:"Title"})).toBeFocused();
    await form.getByRole("textbox",{name:"Title"}).fill("Add enemy spawning");
    await form.getByRole("textbox",{name:"Description"}).fill("Waves of enemies spawn from the edges of the arena.");
    await form.getByRole("textbox",{name:/Acceptance criteria/}).fill("Enemies spawn every 5 seconds\nThe wave counter is visible\nNo enemy spawns inside the player");
    await form.locator("input[type=file]").setInputFiles({name:"arena-mockup.png",mimeType:"image/png",buffer:png(160,100,40)});
    await expect(form.getByText("They are uploaded when you save.")).toBeVisible();
    await form.getByRole("button",{name:"Save draft"}).click();
    // Saved: the inspector shows it, with its criteria and its reference image, and the word Draft (not only a color).
    const inspector=drawer.getByRole("article");
    await expect(inspector.getByRole("heading",{name:"Add enemy spawning"})).toBeVisible();
    await expect(inspector.getByText("Draft",{exact:true})).toBeVisible();
    await expect(inspector.getByRole("listitem").filter({hasText:"The wave counter is visible"})).toBeVisible();
    await expect(inspector.getByRole("button",{name:"View image arena-mockup.png"})).toBeVisible();
    await expect(inspector.getByText("They are not the acceptance evidence of the result.")).toBeVisible();
    // Saving started nothing: no flow, no plan, nothing in the queue.
    const flow=await apiJson<any>(`/api/departments/${lab.id}/flow`);
    expect(flow.flow).toBeNull();expect(flow.coordinator.plan).toBeNull();
    const state=await queue();
    expect(state.running).toBeNull();expect(state.pending).toEqual([]);
    await shot(page,"02-backlog-inspector-light.png");
    // The picture opens large and closes with the keyboard; focus returns to its thumbnail.
    await inspector.getByRole("button",{name:"View image arena-mockup.png"}).click();
    await expect(page.getByRole("dialog",{name:"arena-mockup.png"})).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
    // Edit: a changed title is saved, an unchanged form cannot be saved.
    await inspector.getByRole("button",{name:"Edit"}).click();
    const edit=drawer.getByRole("form",{name:"Edit draft"});
    await expect(edit.getByRole("button",{name:"Save draft"})).toBeDisabled();
    await edit.getByRole("textbox",{name:"Title"}).fill("Add enemy spawning waves");
    await edit.getByRole("button",{name:"Save draft"}).click();
    await expect(drawer.getByRole("article").getByRole("heading",{name:"Add enemy spawning waves"})).toBeVisible();
    // Too many criteria are refused before anything is sent, with the reason in words.
    await drawer.getByRole("article").getByRole("button",{name:"Edit"}).click();
    await drawer.getByRole("form",{name:"Edit draft"}).getByRole("textbox",{name:/Acceptance criteria/}).fill(Array.from({length:9},(_,n)=>`criterion ${n}`).join("\n"));
    await drawer.getByRole("form",{name:"Edit draft"}).getByRole("button",{name:"Save draft"}).click();
    await expect(drawer.getByRole("alert").filter({hasText:"Too many criteria."})).toBeVisible();
    await drawer.getByRole("form",{name:"Edit draft"}).getByRole("button",{name:"Discard changes"}).click();
    // Delete asks first, and the draft is gone for good afterwards.
    await drawer.getByRole("article").getByRole("button",{name:"Delete"}).click();
    await expect(drawer.getByRole("alertdialog")).toContainText("This cannot be undone");
    await drawer.getByRole("button",{name:"Cancel"}).click();
    await expect(drawer.getByRole("article")).toBeVisible();
    await drawer.getByRole("article").getByRole("button",{name:"Delete"}).click();
    await drawer.getByRole("button",{name:"Delete",exact:true}).last().click();
    await expect(drawer.getByText("No drafts yet")).toBeVisible();
    expect((await flowAction<any>("backlogList",{departmentId:lab.id})).total).toBe(0);
  });

  test("more than four reference images say how many reach the agents as images and how many as files",async({page})=>{
    const made=await draft("Many pictures");
    for(let n=0;n<6;n++)await flowAction("backlogImageAdd",{departmentId:lab.id,id:made.id,name:`p${n}.png`,data:png(16+n,12,30+n*20).toString("base64")});
    await openTasks(page);
    const drawer=drawerOf(page);
    await tab(page,"Backlog").click();
    await drawer.getByRole("button",{name:/Many pictures/}).click();
    await expect(drawer.getByRole("article").getByRole("note").filter({hasText:"Only the first 4 reach the agents as images; the other 2 arrive as files"})).toBeVisible();
    await shot(page,"10-backlog-image-limit-light.png");
    // The engine delivers exactly that: six references, the first four attachable as images.
    await enqueue(made.id,"k-many");
    await expectStage("Many pictures","planDraft");
    expect((await plans()).plan.references).toHaveLength(6);
  });

  test("a bad image is refused with a clear message and leaves the draft as it was",async({page})=>{
    const made=await draft("Image rules");
    await openTasks(page);
    const drawer=drawerOf(page);
    await tab(page,"Backlog").click();
    await drawer.getByRole("button",{name:/Image rules/}).click();
    await drawer.getByRole("article").getByRole("button",{name:"Edit"}).click();
    const form=drawer.getByRole("form",{name:"Edit draft"});
    await form.locator("input[type=file]").setInputFiles({name:"notes.png",mimeType:"image/png",buffer:Buffer.from("this is not an image")});
    await form.getByRole("button",{name:"Save draft"}).click();
    await expect(form.getByRole("alert")).toContainText("Only PNG, JPEG, GIF or WebP images are accepted.");
    expect((await flowAction<any>("backlogGet",{departmentId:lab.id,id:made.id})).images).toEqual([]);
    // The same through the engine: an oversized upload is refused too.
    const slightlyOver=await api.post("/api/flow/backlogImageAdd",{data:{departmentId:lab.id,id:made.id,name:"over.png",data:Buffer.alloc(8*1024*1024+1,1).toString("base64")}});
    expect(slightlyOver.status()).toBe(400);
    expect(await slightlyOver.text()).toContain("artifact.tooLarge");
    // Pace the upload so Windows can deliver the early 413 before further writes reset the socket.
    const body=Buffer.from(JSON.stringify({departmentId:lab.id,id:made.id,name:"huge.png",data:Buffer.alloc(12*1024*1024,1).toString("base64")}));
    const status=await new Promise<number|undefined>((resolve,reject)=>{
      const req=httpRequest(origin+"/api/flow/backlogImageAdd",{method:"POST",headers:{
        "X-Sheansuke-UI":uiToken,"Content-Type":"application/json","Content-Length":Buffer.byteLength(body),
      }},res=>{res.resume();resolve(res.statusCode)});
      req.on("error",reject);
      let offset=0;
      const chunkSize=64*1024;
      const timer=setInterval(()=>{
        if(req.writableNeedDrain)return;
        req.write(body.subarray(offset,offset+chunkSize));
        offset+=chunkSize;
        if(offset>=body.length){clearInterval(timer);req.end()}
      },2);
      req.once("close",()=>clearInterval(timer));
      req.once("response",()=>clearInterval(timer));
    });
    expect(status,"the transport refuses a body far over the limit before the engine reads it").toBe(413);
    expect((await flowAction<any>("backlogGet",{departmentId:lab.id,id:made.id})).images).toEqual([]);
  });

  test("sending to the queue is explicit; the queue runs one task at a time in order and waits for the person's approval of each plan",async({page})=>{
    const tasksBefore=(await apiJson<any>(`/api/departments/${lab.id}/tasks`)).total;
    const [alpha,bravo,charlie]=[await draft("Alpha task","first",["Alpha is done"]),await draft("Bravo task","second"),await draft("Charlie task","third")];
    await flowAction("backlogImageAdd",{departmentId:lab.id,id:alpha.id,name:"alpha ref.png",data:png(40,30,90).toString("base64")});
    await openTasks(page);
    const drawer=drawerOf(page);
    await tab(page,"Backlog").click();
    await drawer.getByRole("button",{name:/Alpha task/}).click();
    // Nothing runs until the person sends it.
    expect((await queue()).running).toBeNull();
    await drawer.getByRole("article").getByRole("button",{name:"Send to queue"}).click();
    await expect(drawer.getByText(/Sent to the queue/)).toBeVisible();
    await enqueue(bravo.id,"k-bravo");await enqueue(charlie.id,"k-charlie");
    // The same draft twice makes no second entry.
    expect((await enqueue(alpha.id,"k-alpha-again")).duplicate).toBe(true);
    await expectStage("Alpha task","planDraft");
    expect((await queue()).pending.map((e:any)=>e.title)).toEqual(["Bravo task","Charlie task"]);
    // The coordinator drafted the plan with the person's criteria, and nothing started by itself: the plan waits.
    const drafted=await plans();
    expect(drafted.plan.status).toBe("draft");
    expect(JSON.stringify(drafted.plan)).toContain("Alpha is done");
    // The reference image travels with the request as one of its references (a frozen copy inside the department's own folder), so the coordinator
    // and the flow's agents receive it through the same path as a "#" file.
    expect(drafted.plan.references).toEqual([expect.stringMatching(/^resources\/queue-[0-9a-f-]{36}-r\d+\/01-alpha_ref\.png$/)]);
    expect((await apiJson<any>(`/api/departments/${lab.id}/flow`)).flow).toBeNull();
    await tab(page,"Queue").click();
    await expect(drawer.getByRole("heading",{name:"Running"})).toBeVisible();
    const running=drawer.locator("li[data-state=planDraft]");
    await expect(running).toContainText("Alpha task");
    await expect(running).toContainText("Plan waiting for your approval");
    await expect(drawer.getByRole("button",{name:"Review the plan"})).toBeVisible();
    await shot(page,"03-queue-running-light.png");
    // Reorder with the keyboard: Charlie moves above Bravo and the new place is announced.
    const up=drawer.getByRole("button",{name:"Move “Charlie task” up"});
    await up.focus();await page.keyboard.press("Enter");
    await expect(drawer.getByText("“Charlie task” moved to place 1.")).toBeVisible();
    await expect(drawer.getByRole("button",{name:"Move “Charlie task” down"})).toBeFocused();
    await expect(drawer.locator("ol li[data-state=waiting] [class*=entryTitle]")).toHaveText(["Charlie task","Bravo task"]);
    expect((await queue()).pending.map((e:any)=>e.title)).toEqual(["Charlie task","Bravo task"]);
    // Take Bravo out: its draft stays in the backlog.
    await drawer.getByRole("button",{name:"Remove “Bravo task” from the queue"}).click();
    await expect(drawer.getByText("“Bravo task” left the queue. Its draft is still in the backlog.")).toBeVisible();
    await tab(page,"Backlog").click();
    await drawer.getByRole("button",{name:/Bravo task/}).click();
    await expect(drawer.getByRole("article").getByText("Draft",{exact:true})).toBeVisible();
    // Pause: the running task finishes but the next one does not start.
    await tab(page,"Queue").click();
    await drawer.getByRole("button",{name:"Pause the queue"}).click();
    await expect(drawer.getByText("The queue is paused")).toBeVisible();
    await approveCurrentPlan();
    await expect.poll(async()=>(await queue()).recent.find((e:any)=>e.title==="Alpha task")?.state,{timeout:30_000}).toBe("done");
    expect((await queue()).running,"paused: Charlie did not start").toBeNull();
    expect((await queue()).pending.map((e:any)=>e.title)).toEqual(["Charlie task"]);
    await expect(drawer.getByText("The queue is paused")).toBeVisible();
    // Resume: Charlie is next, in order, and again waits for the person's approval.
    await drawer.getByRole("button",{name:"Resume the queue"}).click();
    await expectStage("Charlie task","planDraft");
    await approveCurrentPlan();
    await expect.poll(async()=>(await queue()).recent.filter((e:any)=>e.state==="done").length,{timeout:30_000}).toBe(2);
    await expect(drawer.getByText("Nothing in the queue")).toBeVisible();
    // Exactly two flows ran, one per queued task that was not taken out.
    expect((await apiJson<any>(`/api/departments/${lab.id}/tasks`)).total-tasksBefore).toBe(2);
  });

  test("a failed task pauses the queue and nothing advances until the person resumes",async({page})=>{
    const failing=await draft("Flaky task",`[sim:fallo:${lab.worker}] fails once`);
    const next=await draft("Steady task","after the failure");
    await enqueue(failing.id,"k-flaky");await enqueue(next.id,"k-steady");
    await expectStage("Flaky task","planDraft");
    await approveCurrentPlan();
    await expect.poll(async()=>(await queue()).pauseReason,{timeout:30_000}).toBe("flowFailed");
    const failed=await queue();
    expect(failed.paused).toBe(true);
    expect(failed.running.title).toBe("Flaky task");
    expect(failed.pending.map((e:any)=>e.title)).toEqual(["Steady task"]);
    await openTasks(page);
    const drawer=drawerOf(page);
    await tab(page,"Queue").click();
    await expect(drawer.getByText("A task failed. Decide what to do with it")).toBeVisible();
    await expect(drawer.locator("li[data-running=true]")).toContainText("Failed: needs your decision");
    await expect(drawer.getByRole("button",{name:"View task"})).toBeVisible();
    await shot(page,"04-queue-paused-after-failure-light.png");
    // The person retries the step (the existing flow command); it finishes, but the queue stays paused: the next task waits for Resume.
    await flowAction("retry",{flowId:failed.running.flowId});
    await expect.poll(async()=>(await queue()).recent.find((e:any)=>e.title==="Flaky task")?.state,{timeout:30_000}).toBe("done");
    expect((await queue()).running).toBeNull();
    expect((await queue()).pending.map((e:any)=>e.title)).toEqual(["Steady task"]);
    await drawer.getByRole("button",{name:"Resume the queue"}).click();
    await expectStage("Steady task","planDraft");
  });

  test("editing a queued draft keeps the version that was queued and says so; the person decides whether to update it",async({page})=>{
    const blocker=await draft("Blocker","holds the department");
    const made=await draft("Original title","original text");
    await enqueue(blocker.id,"k-blocker");await expectStage("Blocker","planDraft");
    await enqueue(made.id,"k-original");
    await openTasks(page);
    const drawer=drawerOf(page);
    await tab(page,"Backlog").click();
    await drawer.getByRole("button",{name:/Original title/}).click();
    await expect(drawer.getByRole("article").getByText("In the queue, place 1")).toBeVisible();
    await drawer.getByRole("article").getByRole("button",{name:"Edit"}).click();
    const form=drawer.getByRole("form",{name:"Edit draft"});
    await form.getByRole("textbox",{name:"Title"}).fill("Edited title");
    await form.getByRole("button",{name:"Save draft"}).click();
    await expect(drawer.getByText("You edited this draft after sending it. The queue will run the version it was sent with.")).toBeVisible();
    expect((await queue()).pending[0].title,"the queue still holds the version it froze").toBe("Original title");
    await tab(page,"Queue").click();
    await expect(drawer.getByText("The draft changed after it was sent.")).toBeVisible();
    await drawer.getByRole("button",{name:"Use the new version"}).click();
    await expect.poll(async()=>(await queue()).pending[0].title).toBe("Edited title");
    await expect(drawer.getByText("The draft changed after it was sent.")).toHaveCount(0);
  });

  test("themes and a 420 px window: the backlog, the inspector and the queue stay usable; the inspector becomes a full-width detail with Back",async({browser})=>{
    const blocker=await draft("Blocker task","a plan waits for approval");
    const made=await draft("Add enemy spawning","waves",["Enemies spawn every 5 seconds","The wave counter is visible"]);
    const later=await draft("Improve inventory","grid");
    await flowAction("backlogImageAdd",{departmentId:lab.id,id:made.id,name:"arena.png",data:png(200,120,70).toString("base64")});
    await enqueue(blocker.id,"k-b");await expectStage("Blocker task","planDraft");
    await enqueue(later.id,"k-l");
    for(const theme of ["light","dark"] as const){
      const context=await browser.newContext({baseURL:origin,viewport:{width:1440,height:1000},colorScheme:theme});
      const page=await context.newPage();
      await openTasks(page,theme==="dark"?"dark":undefined);
      const drawer=drawerOf(page);
      await tab(page,"Backlog").click();
      await drawer.getByRole("button",{name:/Add enemy spawning/}).click();
      await expect(drawer.getByRole("article").getByRole("heading",{name:"Add enemy spawning"})).toBeVisible();
      await expect(drawer.getByRole("button",{name:"View image arena.png"})).toBeVisible();
      // Wide: list and inspector side by side.
      const list=drawer.getByRole("list",{name:"Drafts"});
      const listBox=await list.boundingBox(),inspectorBox=await drawer.getByRole("article").boundingBox();
      expect(listBox&&inspectorBox&&inspectorBox.x>listBox.x+listBox.width-4,"inspector beside the list").toBeTruthy();
      await shot(page,`05-backlog-inspector-${theme}.png`);
      await tab(page,"Queue").click();
      await expect(drawer.locator("li[data-state=planDraft]")).toContainText("Blocker task");
      await shot(page,`06-queue-${theme}.png`);
      await context.close();
    }
    for(const theme of ["light","dark"] as const){
      const context=await browser.newContext({baseURL:origin,viewport:{width:420,height:900},colorScheme:theme});
      const page=await context.newPage();
      await openTasks(page,theme==="dark"?"dark":undefined);
      const drawer=drawerOf(page);
      await tab(page,"Backlog").click();
      // Narrow: the list alone, then the detail alone with Back.
      await expect(drawer.getByRole("article")).toHaveCount(0);
      await shot(page,`07-backlog-list-420-${theme}.png`);
      await drawer.getByRole("button",{name:/Add enemy spawning/}).click();
      await expect(drawer.getByRole("button",{name:"Back to the backlog"})).toBeVisible();
      await expect(drawer.getByRole("list",{name:"Drafts"})).toBeHidden();
      await expect(drawer.getByRole("article")).toBeVisible();
      const overflow=await drawer.evaluate(el=>el.scrollWidth>el.clientWidth+1);
      expect(overflow,"no horizontal scroll at 420 px").toBe(false);
      await shot(page,`08-backlog-inspector-420-${theme}.png`);
      await drawer.getByRole("button",{name:"Back to the backlog"}).click();
      await expect(drawer.getByRole("button",{name:/Add enemy spawning/})).toBeFocused();
      await tab(page,"Queue").click();
      await expect(drawer.locator("li[data-state=planDraft]")).toContainText("Blocker task");
      expect(await drawer.evaluate(el=>el.scrollWidth>el.clientWidth+1)).toBe(false);
      await shot(page,`09-queue-420-${theme}.png`);
      await context.close();
    }
  });

  test("an error loading the backlog is shown with a way to retry, and the tabs keep their counts",async({page})=>{
    await draft("Counted draft");
    await openTasks(page);
    const drawer=drawerOf(page);
    await expect(tab(page,"Backlog")).toContainText("1");
    let fail=true;
    await page.route("**/api/flow/backlogList",route=>fail?route.fulfill({status:500,body:"queue.disk"}):route.continue());
    await tab(page,"Backlog").click();
    await expect(drawer.getByRole("alert")).toContainText("The backlog could not be loaded.");
    fail=false;
    await drawer.getByRole("button",{name:"Retry"}).click();
    await expect(drawer.getByRole("button",{name:/Counted draft/})).toBeVisible();
  });

  test("MCP: tools exist only for the access the person gave; drafts and queueing are idempotent, scoped to the department and never skip an approval",async()=>{
    const lastFlow=async()=>(await apiJson<any>(`/api/departments/${lab.id}/flow`)).flow?.id??null;
    const flowBefore=await lastFlow();
    await apiJson("/api/inbound/setPort",{method:"POST",data:{port:await freePort()}});
    const make=async(name:string,department:string)=>{const t=await apiJson<{token:{id:string};secret:string;url:string}>("/api/inbound/createToken",{method:"POST",data:{name,scope:"department",departmentId:department}});secrets.push(t.secret);return {id:t.token.id,secret:t.secret,url:t.url}};
    const mine=await make("backlog-bot",lab.id);
    const stranger=await make("other-bot",lab.other);
    await apiJson("/api/inbound/setEnabled",{method:"POST",data:{enabled:true}});
    const rpc=async(client:{url:string;secret:string},method:string,params?:object)=>{
      const response=await fetch(client.url,{method:"POST",headers:{"content-type":"application/json",authorization:`Bearer ${client.secret}`},body:JSON.stringify({jsonrpc:"2.0",id:1,method,...(params?{params}:{})})});
      const raw=await response.text();let body:any;try{body=JSON.parse(raw)}catch{throw new Error(`MCP ${method} answered ${response.status}: ${raw.slice(0,200)}`)}
      return {status:response.status,body};
    };
    const call=async(client:{url:string;secret:string},name:string,args:object={})=>{
      const {body}=await rpc(client,"tools/call",{name,arguments:args});
      const text=body.result.content[0].text as string;
      let answer:any=text;try{answer=JSON.parse(text)}catch{/* an error sentence */}
      return {error:!!body.result.isError,answer,text};
    };
    const names=async(client:{url:string;secret:string})=>((await rpc(client,"tools/list")).body.result.tools as {name:string}[]).map(t=>t.name);
    const backlogTools=["list_backlog","get_queue_status","create_backlog_task","update_backlog_task","enqueue_task","cancel_queued_task"];
    // No access by default: no backlog tool is even listed, and calling one is refused.
    expect((await names(mine)).filter(n=>backlogTools.includes(n))).toEqual([]);
    expect((await call(mine,"list_backlog")).text).toContain("inbound.backlogNotAllowed");
    // The person grants levels in Settings > MCP (the same engine action the Settings screen uses).
    const grant=(token:string,level:string)=>apiJson("/api/inbound/setTokenBacklog",{method:"POST",data:{tokenId:token,level,mode:"simulated",language:"en"}});
    await grant(mine.id,"read");
    expect((await names(mine)).filter(n=>backlogTools.includes(n))).toEqual(["list_backlog","get_queue_status"]);
    expect((await call(mine,"create_backlog_task",{clientRef:"x",title:"nope"})).text).toContain("inbound.backlogNotAllowed");
    await grant(mine.id,"queue");
    await grant(stranger.id,"queue");
    expect((await names(mine)).filter(n=>backlogTools.includes(n))).toEqual(backlogTools);
    // Creating is idempotent, also when the same request arrives several times at once.
    const args={clientRef:"job-1",title:"Spawn waves",description:"[sim:plan] from MCP",criteria:["Waves spawn"],attachments:[{name:"mock.png",data:png(24,16,9).toString("base64")}]};
    const parallel=await Promise.all(Array.from({length:6},()=>call(mine,"create_backlog_task",args)));
    expect(parallel.every(r=>!r.error),JSON.stringify(parallel.map(r=>r.text))).toBe(true);
    const ids=new Set(parallel.map(r=>r.answer.draft.id));
    expect(ids.size,"six identical requests, one draft").toBe(1);
    expect(parallel.filter(r=>!r.answer.duplicate).length).toBe(1);
    const draftId=[...ids][0] as string;
    expect(parallel[0].answer.draft.attachments).toHaveLength(1);
    // Creating started nothing.
    expect((await queue()).running).toBeNull();
    expect((await flowAction<any>("backlogList",{departmentId:lab.id})).total).toBe(1);
    // Attachments are validated: not an image, too big for an inline call, too many.
    expect((await call(mine,"create_backlog_task",{clientRef:"bad-1",title:"x",attachments:[{name:"a.png",data:Buffer.from("plain text").toString("base64")}]})).text).toContain("artifact.unsupportedFormat");
    expect((await call(mine,"create_backlog_task",{clientRef:"bad-2",title:"x",attachments:[{name:"a.png",data:Buffer.alloc(40*1024,1).toString("base64")}]})).text).toContain("artifact.tooLarge");
    const overBody=await fetch(mine.url,{method:"POST",headers:{"content-type":"application/json",authorization:`Bearer ${mine.secret}`},body:JSON.stringify({jsonrpc:"2.0",id:1,method:"tools/call",params:{name:"create_backlog_task",arguments:{clientRef:"bad-body",title:"x",attachments:[{name:"a.png",data:Buffer.alloc(70*1024,1).toString("base64")}]}}})});
    expect(overBody.status,"the MCP server's own 64 KiB request cap").toBe(413);
    expect((await call(mine,"create_backlog_task",{clientRef:"bad-3",title:"x",attachments:[1,2,3,4].map(n=>({name:`${n}.png`,data:png(8,8,n).toString("base64")}))})).text).toContain("backlog.imageLimit");
    expect((await call(mine,"create_backlog_task",{clientRef:"bad-4",title:"x",references:["C:/Windows/win.ini"]})).error,"a path outside the department is refused").toBe(true);
    // The app shows who wrote it.
    expect((await flowAction<any>("backlogGet",{departmentId:lab.id,id:draftId})).origin).toBe("mcp");
    // Updates need the revision that was read.
    const read=(await call(mine,"list_backlog",{id:draftId})).answer.items[0];
    expect((await call(mine,"update_backlog_task",{id:draftId,revision:read.revision,title:"Spawn waves v2"})).error).toBe(false);
    expect((await call(mine,"update_backlog_task",{id:draftId,revision:read.revision,title:"Stale"})).text).toContain("backlog.stale");
    // Another department's token neither sees, edits, queues nor cancels it.
    expect((await call(stranger,"list_backlog")).answer.items).toEqual([]);
    expect((await call(stranger,"list_backlog",{id:draftId})).text).toContain("backlog.notFound");
    expect((await call(stranger,"update_backlog_task",{id:draftId,revision:1,title:"Hijack"})).text).toContain("backlog.notFound");
    expect((await call(stranger,"enqueue_task",{id:draftId,requestId:"steal"})).text).toContain("backlog.notFound");
    expect((await call(mine,"list_backlog",{department:lab.other})).text).toContain("inbound.departmentNotAllowed");
    // Queueing is idempotent too: ten simultaneous requests with the same id, plus another client asking for the same draft, make ONE entry.
    const queued=await Promise.all(Array.from({length:10},()=>call(mine,"enqueue_task",{id:draftId,requestId:"queue-1"})));
    expect(queued.every(r=>!r.error),JSON.stringify(queued.map(r=>r.text))).toBe(true);
    expect(new Set(queued.map(r=>r.answer.entryId)).size).toBe(1);
    expect(queued.filter(r=>!r.answer.duplicate).length).toBe(1);
    const entryId=queued[0].answer.entryId as string;
    const again=await call(mine,"enqueue_task",{id:draftId,requestId:"another-id"});
    expect(again.answer).toMatchObject({entryId,duplicate:true});
    // Read one snapshot: the entry can move from pending to running between requests.
    const queueSnapshot=await queue();
    expect(queueSnapshot.pending.length+(queueSnapshot.running?1:0)).toBe(1);
    // The queue runs it through the coordinator, simulated; the plan still waits for the PERSON.
    await expectStage("Spawn waves v2","planDraft");
    const status=await call(mine,"get_queue_status");
    expect(status.answer.queue.running).toMatchObject({title:"Spawn waves v2",stage:"planDraft"});
    expect((await plans()).plan.references,"the MCP attachment is delivered too").toEqual([expect.stringMatching(/^resources\/queue-[0-9a-f-]{36}-r\d+\/01-mock\.png$/)]);
    expect(JSON.stringify(status.answer)).not.toContain("from MCP");
    expect((await call(stranger,"get_queue_status")).answer.queue.running).toBeNull();
    expect((await plans()).plan.status).toBe("draft");
    expect(await lastFlow(),"no flow started: the plan waits for the person").toBe(flowBefore);
    // A running entry cannot be cancelled from outside.
    expect((await call(mine,"cancel_queued_task",{entryId})).text).toContain("queue.notPending");
    // A waiting one can, any number of times.
    const second=(await call(mine,"create_backlog_task",{clientRef:"job-2",title:"Second waits"})).answer.draft.id;
    const waiting=(await call(mine,"enqueue_task",{id:second,requestId:"queue-2"})).answer.entryId;
    expect((await call(stranger,"cancel_queued_task",{entryId:waiting})).text).toContain("queue.notFound");
    expect((await call(mine,"cancel_queued_task",{entryId:waiting})).answer.state).toBe("removed");
    expect((await call(mine,"cancel_queued_task",{entryId:waiting})).answer.state).toBe("removed");
    expect((await call(mine,"list_backlog",{id:second})).answer.items[0].status).toBe("draft");
    // The coordinator off: nothing can be queued and the message says why.
    await flowAction("setCoordinatorEnabled",{departmentId:lab.id,enabled:false});
    const third=(await call(mine,"create_backlog_task",{clientRef:"job-3",title:"Third"})).answer.draft.id;
    expect((await call(mine,"enqueue_task",{id:third,requestId:"queue-3"})).text).toContain("queue.coordinatorOff");
    await flowAction("setCoordinatorEnabled",{departmentId:lab.id,enabled:true});
    for(const t of [mine.id,stranger.id])await apiJson("/api/inbound/revokeToken",{method:"POST",data:{tokenId:t}});
    await apiJson("/api/inbound/setEnabled",{method:"POST",data:{enabled:false}});
  });

  test("auto-run applies to what the person queues, never to what an outside tool queued",async()=>{
    // The department has auto-run on (the person's own choice for their messages).
    await flowAction("setAutoRun",{departmentId:lab.id,enabled:true});
    try{
      const own=await draft("Queued by the person","app origin");
      await enqueue(own.id,"k-own");
      await expect.poll(async()=>(await apiJson<any>(`/api/departments/${lab.id}/flow`)).flow?.status,{timeout:30_000,message:"the person's own entry starts its flow by itself under auto-run"}).toBeTruthy();
      await expect.poll(async()=>(await queue()).recent.find((e:any)=>e.title==="Queued by the person")?.state,{timeout:30_000}).toBe("done");
      // An entry an outside tool queued (origin mcp) leaves its plan as a draft even so.
      const outside=await draft("Queued by a tool","mcp origin");
      const created=await apiJson<{token:{id:string};secret:string;url:string}>("/api/inbound/createToken",{method:"POST",data:{name:"autorun-bot",scope:"department",departmentId:lab.id}});
      secrets.push(created.secret);
      await apiJson("/api/inbound/setTokenBacklog",{method:"POST",data:{tokenId:created.token.id,level:"queue",mode:"simulated",language:"en"}});
      await apiJson("/api/inbound/setEnabled",{method:"POST",data:{enabled:true}});
      const response=await fetch(created.url,{method:"POST",headers:{"content-type":"application/json",authorization:`Bearer ${created.secret}`},body:JSON.stringify({jsonrpc:"2.0",id:1,method:"tools/call",params:{name:"enqueue_task",arguments:{id:outside.id,requestId:"auto-1"}}})});
      expect(JSON.parse((await response.json()).result.content[0].text).entryId).toBeTruthy();
      await expectStage("Queued by a tool","planDraft");
      await new Promise(resolve=>setTimeout(resolve,3000));
      expect((await plans()).plan.status,"the plan stays a draft until the person approves it").toBe("draft");
      expect((await queue()).running.stage).toBe("planDraft");
      await apiJson("/api/inbound/revokeToken",{method:"POST",data:{tokenId:created.token.id}});
    }finally{await flowAction("setAutoRun",{departmentId:lab.id,enabled:false})}
  });
});
