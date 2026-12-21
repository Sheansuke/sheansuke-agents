import {mkdirSync} from "node:fs";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {deflateSync} from "node:zlib";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Locator,type Page} from "@playwright/test";

// Visual evidence per acceptance criterion. SIMULATED: planning uses "[sim:plan]" and the agent's statements "[sim:criteria]" (no provider is called,
// no browser or Playwright run is started by the app, no model sees an image). The images are tiny PNGs generated here and attached through the real
// UI and the real engine; the engine rules (limits, scope, links, fingerprints, restart) are covered by Rust tests in modules/tasks/artifacts.rs.
const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const uiToken="playwright-fixture-token-not-a-secret";
const evidence=process.env.SHEANSUKE_EVIDENCE_DIR??join(fileURLToPath(new URL("../..",import.meta.url)),"evidencias","acceptance-visual-evidence");
mkdirSync(evidence,{recursive:true});
let api:APIRequestContext;
const made={id:"",chat:""};

function crc32(bytes:Buffer){let c,crc=0xffffffff;for(const byte of bytes){c=(crc^byte)&0xff;for(let k=0;k<8;k++)c=c&1?0xedb88320^(c>>>1):c>>>1;crc=(crc>>>8)^c}return (crc^0xffffffff)>>>0}
function chunk(type:string,data:Buffer){const body=Buffer.concat([Buffer.from(type),data]);const out=Buffer.alloc(12+data.length);out.writeUInt32BE(data.length,0);body.copy(out,4);out.writeUInt32BE(crc32(body),8+data.length);return out}
/** A valid RGB PNG of `width`×`height` with a left-to-right gradient, so two shades are two different files. */
function png(width:number,height:number,shade:number){
  const header=Buffer.alloc(13);header.writeUInt32BE(width,0);header.writeUInt32BE(height,4);header[8]=8;header[9]=2;
  const rows=Buffer.alloc((width*3+1)*height);
  for(let y=0;y<height;y++){const at=y*(width*3+1);for(let x=0;x<width;x++){rows[at+1+x*3]=shade;rows[at+2+x*3]=Math.round(255*x/width);rows[at+3+x*3]=Math.round(255*y/height)}}
  return Buffer.concat([Buffer.from([0x89,0x50,0x4e,0x47,0x0d,0x0a,0x1a,0x0a]),chunk("IHDR",header),chunk("IDAT",deflateSync(rows)),chunk("IEND",Buffer.alloc(0))]);
}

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
  const chat=await apiJson<{id:string}>("/api/chat/conversations",{method:"POST",data:{kind:"general",agent:null,title:"Plans"}});
  return {id:created.id,chat:chat.id};
}
const drawerOf=(page:Page)=>page.getByRole("complementary",{name:"Tasks"});
async function openTasks(page:Page,theme?:"dark",list=false){
  await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:made.id}});
  page.on("pageerror",e=>console.log("PAGEERROR",e.message));
  await isolateProviders(page);
  await page.addInitScript(view=>localStorage.setItem("tasks-view",view),list?"list":"board");
  if(theme)await page.addInitScript(()=>localStorage.setItem("department-theme","dark"));
  await page.goto("/?token="+uiToken);
  await page.getByRole("button",{name:"Open the department's tasks"}).click();
}
async function openAcceptance(page:Page,list=false){
  const drawer=drawerOf(page);
  // The board caps each column across all departments. The list is scoped to this department.
  if(list)await drawer.getByRole("button",{name:new RegExp(TITLE)}).click();
  else await drawer.locator(".tkb-card",{hasText:TITLE}).locator(".tkb-card-main").click();
  await drawer.getByRole("tab",{name:/Acceptance/}).click();
  return drawer.getByRole("tabpanel",{name:/Acceptance/});
}
const attachInto=async(scope:Locator,name:string,bytes:Buffer,mimeType="image/png")=>scope.locator("input[type=file]").setInputFiles({name,mimeType,buffer:bytes});
const TITLE="Visual evidence lab";

test.describe.serial("Tasks: screenshots linked to acceptance criteria",()=>{
  test.beforeAll(async()=>{
    api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":uiToken}});
    const dept=await department("Visual Evidence Lab","Vega");
    Object.assign(made,dept);
    await apiJson("/api/flow/planMessage",{method:"POST",data:{departmentId:dept.id,conversationId:dept.chat,text:`[sim:plan] [sim:criteria] ${TITLE}`,references:[],mode:"simulated",language:"en"}});
    await expect.poll(async()=>(await apiJson<{coordinator?:{plan?:{status:string}|null}}>(`/api/departments/${dept.id}/flow`)).coordinator?.plan?.status,{timeout:15_000}).toBe("draft");
  });
  test.afterAll(async()=>{await api?.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});await api?.dispose()});

  test("without images the acceptance flow shows no extra notice, then the user attaches, enlarges and links a screenshot and the review follows the evidence",async({page})=>{
    await openTasks(page);
    const drawer=drawerOf(page);
    await drawer.locator(".tkb-card",{hasText:TITLE}).getByRole("button",{name:"Review and approve"}).click();
    await drawer.locator(".tk-detail .plan-card.is-tasks.is-draft").getByRole("button",{name:"Approve and start",exact:true}).click();
    await expect.poll(async()=>(await apiJson<{flow:{status:string}|null}>(`/api/departments/${made.id}/flow`)).flow?.status,{timeout:20_000}).toBe("done");
    await drawer.getByRole("button",{name:"Back to the board"}).click();
    const panel=await openAcceptance(page);
    const list=panel.getByRole("list",{name:"Acceptance criteria"});
    await list.getByRole("button").nth(0).click();
    const inspector=panel.getByRole("complementary",{name:"Criterion details"});
    // No images: the existing flow is the same. The only additions are the optional attach button and a collapsed task section.
    await expect(inspector.getByText("Pending: no recorded evidence is linked to this criterion.")).toBeVisible();
    await expect(inspector.getByRole("button",{name:"Attach screenshot"})).toBeVisible();
    await expect(inspector.getByText("A screenshot helps review a visual state")).toHaveCount(0);
    await expect(inspector.getByRole("list",{name:/screenshot/i})).toHaveCount(0);
    const tasksPanel=panel.locator("details",{hasText:"Task artifacts"});
    await expect(tasksPanel.locator("summary")).toContainText("Task artifacts (0)");

    // Review first, so the next steps prove that a changed piece of evidence reaches the review.
    await inspector.getByRole("button",{name:"Mark as met"}).click();
    await expect(inspector.getByText("Review saved.")).toBeVisible();
    await expect(list.getByRole("button").nth(0)).toContainText("Met");

    // Attach and link in one step, from the criterion.
    await attachInto(inspector,"C:\\Users\\dev\\login-dark.png",png(24,16,40));
    await expect(inspector.getByRole("button",{name:"Enlarge the screenshot login-dark.png"})).toBeVisible();
    await expect(inspector.getByText("Attached by you from the app")).toBeVisible();
    await expect(inspector.getByText("Validity unknown", {exact:true})).toBeVisible();
    await expect(list.getByRole("button").nth(0)).toContainText("1 recorded evidence item");
    await expect(panel.getByRole("group",{name:"Filter criteria"}).getByRole("button",{name:"No evidence (2)"})).toBeVisible();
    await expect(inspector.getByText("An image never proves")).toHaveCount(0);
    await expect(inspector.getByText("does not prove on its own that the criterion is met")).toBeVisible();
    // Linking evidence made the earlier review outdated: the criterion is pending again, and the old verdict is shown as outdated, never as current.
    await expect(list.getByRole("button").nth(0)).toContainText("Pending");
    await expect(list.getByRole("button").nth(0)).toContainText("Outdated review");
    await expect(inspector.getByText("The evidence of this criterion changed after your review")).toBeVisible();
    await page.screenshot({path:join(evidence,"01-criterion-with-screenshot-light.png")});

    // The enlarged view: provenance, verified facts apart from the declared name, Esc closes it and the selection is kept.
    await inspector.getByRole("button",{name:"Enlarge the screenshot login-dark.png"}).click();
    const viewer=page.getByRole("dialog",{name:/Screenshot: login-dark\.png/});
    await expect(viewer).toBeVisible();
    await expect(viewer.getByRole("img",{name:"login-dark.png"})).toBeVisible();
    await expect(viewer.getByText("Verified by the app")).toBeVisible();
    await expect(viewer.getByText("24×16")).toBeVisible();
    await expect(viewer.getByText("PNG",{exact:true})).toBeVisible();
    await expect(viewer.getByText("Attached by you from the app")).toBeVisible();
    await expect(viewer.getByText("Declared: Name — login-dark.png")).toBeVisible();
    await page.screenshot({path:join(evidence,"02-viewer-light.png")});
    await page.keyboard.press("Escape");
    await expect(viewer).toBeHidden();
    await expect(list.getByRole("button").nth(0)).toHaveAttribute("aria-current","true");
    await expect(inspector.getByRole("button",{name:"Enlarge the screenshot login-dark.png"})).toBeFocused();

    // A review on the new evidence is current again; unlinking changes the evidence again and the review goes outdated once more.
    await inspector.getByRole("button",{name:"Mark as met"}).click();
    await expect(list.getByRole("button").nth(0)).not.toContainText("Outdated review");
    await expect(list.getByRole("button").nth(0)).toContainText("Met");
    await inspector.getByRole("button",{name:"Unlink"}).click();
    await expect(inspector.getByRole("button",{name:"Enlarge the screenshot login-dark.png"})).toHaveCount(0);
    await expect(list.getByRole("button").nth(0)).toContainText("Outdated review");
    // The image is still a task artifact, now without a criterion.
    await expect(tasksPanel.locator("summary")).toContainText("Task artifacts (1)");
    await tasksPanel.locator("summary").click();
    await expect(tasksPanel.getByRole("button",{name:"Enlarge the screenshot login-dark.png"})).toBeVisible();

    // Link it to ANOTHER criterion from the task section, explicitly.
    await tasksPanel.getByLabel("Link to a criterion").selectOption({label:"Criterion 2"});
    await tasksPanel.getByRole("button",{name:"Link",exact:true}).click();
    await expect(tasksPanel.getByRole("button",{name:"Enlarge the screenshot login-dark.png"})).toHaveCount(0);
    await list.getByRole("button").nth(1).click();
    await expect(inspector.getByRole("button",{name:"Enlarge the screenshot login-dark.png"})).toBeVisible();
    await list.getByRole("button").nth(0).click();
    await expect(inspector.getByRole("button",{name:"Enlarge the screenshot login-dark.png"})).toHaveCount(0);
    // Nothing was marked as met by the images alone.
    await expect(panel.getByRole("group",{name:"Filter criteria"}).getByRole("button")).toContainText(["Pending (3)","Met (0)","Not met (0)"]);
  });

  test("files that are not valid images are refused with a reason and nothing is stored; the task section lists what is left",async({page})=>{
    await openTasks(page);
    const panel=await openAcceptance(page);
    const tasksPanel=panel.locator("details",{hasText:"Task artifacts"});
    await tasksPanel.locator("summary").click();
    await attachInto(tasksPanel,"notes.png",Buffer.from("MZ not an image at all"),"image/png");
    await expect(tasksPanel.getByRole("alert")).toContainText("Unsupported format");
    await attachInto(tasksPanel,"vector.svg",Buffer.from("<svg xmlns='http://www.w3.org/2000/svg'/>"),"image/svg+xml");
    await expect(tasksPanel.getByRole("alert")).toContainText("Unsupported format");
    await attachInto(tasksPanel,"huge.png",Buffer.alloc(9*1024*1024,1),"image/png");
    await expect(tasksPanel.getByRole("alert")).toContainText("over 8 MB");
    await expect(tasksPanel.locator("summary")).toContainText("Task artifacts (0)");
    // A second, loose image; removing needs a confirmation and deletes its files.
    await attachInto(tasksPanel,"settings-narrow.png",png(30,20,90));
    await expect(tasksPanel.getByRole("button",{name:"Enlarge the screenshot settings-narrow.png"})).toBeVisible();
    await expect(tasksPanel.locator("summary")).toContainText("Task artifacts (1)");
    const item=tasksPanel.locator("li",{hasText:"settings-narrow.png"});
    await item.getByRole("button",{name:"Remove from the task"}).click();
    await item.getByRole("button",{name:"Cancel"}).click();
    await expect(item).toBeVisible();
    await item.getByRole("button",{name:"Remove from the task"}).click();
    await item.getByRole("button",{name:"Confirm: remove"}).click();
    await expect(tasksPanel.locator("summary")).toContainText("Task artifacts (0)");
  });

  test("the screenshots survive a reload; dark theme and a 420 px window keep thumbnails, actions and the viewer usable",async({page})=>{
    await page.setViewportSize({width:420,height:900});
    await openTasks(page,"dark",true);
    const panel=await openAcceptance(page,true);
    const list=panel.getByRole("list",{name:"Acceptance criteria"});
    await list.getByRole("button").nth(1).click();
    const inspector=panel.getByRole("complementary",{name:"Criterion details"});
    const thumb=inspector.getByRole("button",{name:"Enlarge the screenshot login-dark.png"});
    await expect(thumb).toBeVisible();
    // The thumbnail is really decoded (not a broken image), served by the engine and not by a path.
    await expect.poll(()=>thumb.locator("img").evaluate((img:HTMLImageElement)=>img.complete&&img.naturalWidth>0)).toBe(true);
    expect(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth+1),"no horizontal overflow").toBe(true);
    await inspector.getByRole("heading",{name:/Screenshots/}).scrollIntoViewIfNeeded();
    await page.screenshot({path:join(evidence,"03-criterion-with-screenshot-420-dark.png")});
    await thumb.click();
    const viewer=page.getByRole("dialog",{name:/Screenshot: login-dark\.png/});
    await expect(viewer).toBeVisible();
    const box=await viewer.boundingBox();
    expect(box!.width,"the viewer fits the window").toBeLessThanOrEqual(420);
    await page.screenshot({path:join(evidence,"04-viewer-420-dark.png")});
    await viewer.getByRole("button",{name:"Close"}).click();
    await expect(viewer).toBeHidden();
    await expect(inspector.getByRole("heading",{name:/Criterion 2/})).toBeVisible();
    // Unlinking from here and the engine's refusal of a read from another task: the content endpoint answers only for this task.
    const detail=await apiJson<{items:{id:string}[]}>(`/api/departments/${made.id}/tasks?filter=all&offset=0&limit=5`);
    const wrong=await api.fetch("/api/flow/taskArtifactContent",{method:"POST",data:{departmentId:made.id,taskId:detail.items[0].id,artifactId:"../../../../etc/passwd",variant:"full"}});
    expect(wrong.status()).toBe(404);
  });
});
