import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

// The Tasks board (Kanban view): every department's tasks grouped by their derived status, updated live, no drag.
// Flows run in simulated mode (no provider is called); "[sim:aprobar:<agent>]" asks for an approval, "[sim:fallo:<agent>]" fails once.
const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const uiToken="playwright-fixture-token-not-a-secret";
const evidence=process.env.SHEANSUKE_EVIDENCE_DIR??join(fileURLToPath(new URL("../..",import.meta.url)),"evidencias");
let api:APIRequestContext;
const made:{alpha:string;beta:string;alphaAgent:string;betaAgent:string;alphaChat:string;betaChat:string}={alpha:"",beta:"",alphaAgent:"",betaAgent:"",alphaChat:"",betaChat:""};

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
/** A department with one active agent and a general chat (made while it is the active department). */
async function department(name:string,agent:string,provider:string){
  const created=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name}});
  await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:created.id}});
  const worker=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:agent,provider,departmentId:created.id}});
  await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId:created.id,stages:[[worker.id]]}});
  const chat=await apiJson<{id:string}>("/api/chat/conversations",{method:"POST",data:{kind:"general",agent:null,title:"Board"}});
  return {id:created.id,agent:worker.id,chat:chat.id};
}
const start=(departmentId:string,conversationId:string,text:string)=>apiJson<{flow:{id:string}}>("/api/flow/start",{method:"POST",data:{departmentId,conversationId,text,references:[],mode:"simulated",language:"en"}});
const column=(page:Page,id:string)=>page.locator(`.tkb-column.is-${id}`);
const card=(page:Page,id:string,title:string)=>column(page,id).locator(".tkb-card",{hasText:title});
const impactFixture={
  files:[{path:"C:/fixture/src/example.ts",state:"analyzed",dependenciesTruncated:false,dependencies:[{specifier:"./util",resolution:"resolved",target:"C:/fixture/src/util.ts",line:2,text:'import {util} from "./util";',alsoChanged:true}]},
    {path:"C:/fixture/src/util.ts",state:"analyzed",dependenciesTruncated:false,dependencies:[{specifier:"./nested",resolution:"resolved",target:"C:/fixture/src/nested.ts",line:4,text:'import "./nested";',alsoChanged:false}]}],
  omittedFiles:0,dependents:[{path:"C:/fixture/src/consumer.ts",specifier:"./example",line:3,text:'import {example} from "./example";',imports:"C:/fixture/src/example.ts"}],
  scan:{complete:false,reason:"depth",scanned:12,skipped:0,roots:1},supported:["ts","tsx"],
};

test.describe.serial("Tasks board",()=>{
  test.beforeAll(async()=>{
    api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":uiToken}});
    const alpha=await department("Lumen Campaign Studio","Script Editor","claude");
    const beta=await department("Daymark Launch Lab","Campaign Reviewer","codex");
    Object.assign(made,{alpha:alpha.id,beta:beta.id,alphaAgent:alpha.agent,betaAgent:beta.agent,alphaChat:alpha.chat,betaChat:beta.chat});
    // The page opens on another department: the two sample departments appear as other workspaces.
    await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:"default"}});
  });
  // Later specs expect the default department on screen; remove the fictional fixture workspaces too.
  test.afterAll(async()=>{
    await api?.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
    for(const id of [made.alphaAgent,made.betaAgent])if(id)await api?.fetch("/api/agents/"+encodeURIComponent(id),{method:"DELETE"}).catch(()=>{});
    for(const id of [made.alpha,made.beta])if(id)await api?.fetch("/api/departments/"+encodeURIComponent(id),{method:"DELETE"}).catch(()=>{});
    await api?.dispose();
  });

  test("shows every department's tasks in derived columns and moves cards live, without a reload",async({page},testInfo)=>{
    await isolateProviders(page);
    let loads=0;page.on("load",()=>{loads+=1});
    await page.goto("/?token="+uiToken);
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    const drawer=page.getByRole("complementary",{name:"Tasks"});
    await drawer.getByRole("button",{name:"Board",exact:true}).click();
    await expect(drawer).toHaveClass(/is-board/);
    await expect(drawer.getByText("All departments")).toBeVisible();
    for(const name of ["To approve","Running","Needs you","Done","Closed"])await expect(drawer.getByRole("heading",{name,exact:true})).toBeVisible();
    // The Inbox column is there only when an outside tool left something waiting (an earlier spec may have).
    const waiting=(await apiJson<{inbox:unknown[]}>("/api/tasks/board")).inbox.length;
    await expect(drawer.getByRole("heading",{name:"Inbox",exact:true})).toHaveCount(waiting>0?1:0);
    if(waiting>0)await expect(column(page,"inbox").locator(".tkb-card").first().getByRole("button",{name:"Review"})).toBeVisible();

    // The script waits for approval (a pause: "Needs you"); the campaign notes run and finish.
    await start(made.alpha,made.alphaChat,"[sim:aprobar:Script Editor] Review the Daymark launch script");
    await start(made.beta,made.betaChat,"Prepare the Daymark campaign notes");
    // A simulated step takes 2.5 s and the board reads every 3 s, so Running may be skipped: the card must end in Done.
    const beta=page.locator(".tkb-column.is-running, .tkb-column.is-done").locator(".tkb-card",{hasText:"Prepare the Daymark campaign notes"});
    await expect(beta).toBeVisible({timeout:10_000});
    await expect(beta).toContainText("Launch Lab");
    await expect(beta.locator(".tkb-lane")).toContainText("Campaign Reviewer");
    await expect(beta.getByRole("button",{name:"Stop"})).toHaveCount(0);
    const alpha=card(page,"attention","Review the Daymark launch script");
    await expect(alpha).toBeVisible({timeout:15_000});
    await expect(alpha).toContainText("Lumen Campaign Studio");
    await expect(alpha.locator(".tkb-lane.is-waitingApproval")).toContainText("Script Editor");
    await expect(alpha.getByRole("button",{name:"Review and approve"})).toBeVisible();
    await page.screenshot({path:join(evidence,"tasks-board-light.png")});
    await expect(card(page,"done","Prepare the Daymark campaign notes")).toBeVisible({timeout:15_000});
    await expect(card(page,"running","Prepare the Daymark campaign notes")).toHaveCount(0);
    await expect(card(page,"done","Prepare the Daymark campaign notes").locator(".tkb-lane.is-done")).toContainText("Campaign Reviewer");

    // A failure is a pause with one action on the card: Retry runs the step again and the card goes on to Done.
    await start(made.beta,made.betaChat,"[sim:fallo:Campaign Reviewer] Check the Daymark storyboard");
    const failed=card(page,"attention","Check the Daymark storyboard");
    await expect(failed).toBeVisible({timeout:15_000});
    await failed.getByRole("button",{name:"Retry",exact:true}).click();
    await expect(card(page,"done","Check the Daymark storyboard")).toBeVisible({timeout:15_000});
    expect(loads,"the page never reloaded").toBe(1);

    // The choice is remembered.
    await page.reload();
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    await expect(page.getByRole("complementary",{name:"Tasks"})).toHaveClass(/is-board/);
    await expect(card(page,"attention","Review the Daymark launch script")).toBeVisible();

    // A card opens the task's existing detail (another department's task, read with its own department), and Back returns to the board.
    let reviewFlow="";
    await page.route("**/api/departments/*/tasks/*",async route=>{
      const response=await route.fetch();
      const detail=await response.json();
      reviewFlow=detail.task.flowId;
      detail.files=[{entryId:"fixture",step:0,kind:"edited",path:"C:/fixture/src/example.ts",undone:false},{entryId:"created",step:0,kind:"created",path:"C:/fixture/src/util.ts",undone:false}];
      await route.fulfill({response,json:detail});
    });
    const actions:string[]=[];
    await page.route("**/api/flow/taskFile",route=>{
      const {operation,path}=route.request().postDataJSON();
      actions.push(operation+" "+path);
      return route.fulfill({json:{text:path.endsWith("util.ts")?'import "./nested";\nexport const util = 42;':"export const example = 1;"}});
    });
    await page.route("**/api/departments/*/git",route=>route.fulfill({json:{git:{available:true},repos:[{id:"fixture",root:"C:/fixture",state:"ok"}],worktrees:[],omitted:0}}));
    await page.route("**/api/departments/*/git/status?*",route=>route.fulfill({json:{id:"fixture",root:"C:/fixture",state:"ok",staged:[],unstaged:[{path:"src/example.ts",status:"modified"}],untracked:[],conflicts:[]}}));
    await page.route("**/api/departments/*/git/diff?*",route=>route.fulfill({json:{kind:"text",text:"@@ -1 +1 @@\n-old\n+new",added:1,removed:1,truncated:false}}));
    await page.route("**/api/departments/*/tasks/*/impact",route=>route.fulfill({json:impactFixture}));
    await page.route("**/api/departments/*/command-runs",route=>route.fulfill({json:[{id:"cmd",departmentId:made.alpha,flowId:reviewFlow,agentName:"Script Editor",command:"npm test",cwd:"C:/fixture",status:"done",result:{exitCode:0}}]}));
    await card(page,"attention","Review the Daymark launch script").locator(".tkb-card-main").click();
    await expect(drawer.getByRole("heading",{name:"Review the Daymark launch script"})).toBeVisible();
    await expect(drawer.getByRole("heading",{name:"Review summary"})).toBeVisible();
    await expect(drawer.getByText("Simulated execution.")).toBeVisible();
    const tabs=drawer.getByRole("tablist",{name:"Task detail"});
    await tabs.getByRole("tab",{name:/Changes/}).click();
    await drawer.getByRole("button",{name:/util.ts/}).click();
    await expect(drawer.getByText(/export const util/)).toBeVisible();
    await drawer.getByRole("button",{name:"VS Code"}).click();
    await expect.poll(()=>actions).toContain("code C:/fixture/src/util.ts");
    await expect(drawer.getByRole("button",{name:"VS Code"})).toBeEnabled();
    await page.screenshot({path:join(evidence,"task-changes-preview.png")});
    await drawer.getByRole("button",{name:/example.ts/}).click();
    await drawer.getByRole("button",{name:"Check Git diff"}).click();
    const diff=drawer.locator("details summary").filter({hasText:"src/example.ts"});
    await expect(diff).toBeVisible();
    await diff.click();
    await expect(drawer.getByText(/-old/)).toBeVisible();
    await tabs.getByRole("tab",{name:/Execution/}).click();
    await drawer.getByRole("button",{name:"Check commands"}).click();
    await expect(drawer.getByText(/Script Editor · Completed · exit 0/)).toBeVisible();
    await tabs.getByRole("tab",{name:"Impact"}).click();
    // The functional view comes first; the direct-import graph is one click away (covered in tasks-impact.spec.ts).
    await expect(drawer.getByRole("heading",{name:"Functional impact"})).toBeVisible();
    await drawer.getByRole("button",{name:"View technical graph"}).click();
    await expect(drawer.getByRole("button",{name:"Refresh impact"})).toBeVisible();
    const impact=drawer.getByRole("tabpanel",{name:"Impact"});
    await expect(impact.getByRole("heading",{name:"Change impact"})).toBeVisible();
    await expect(impact.getByRole("region",{name:"Possible impact"})).toBeVisible();
    await expect(impact.getByRole("status")).toContainText("Search incomplete");
    await impact.getByRole("button",{name:/consumer.ts/}).click();
    await expect(impact.getByRole("complementary",{name:"File inspector"}).locator("code").filter({hasText:'import {example} from "./example";'})).toHaveText('import {example} from "./example";');
    await impact.getByRole("button",{name:/nested.ts/}).click();
    await expect(impact.getByRole("complementary",{name:"File inspector"})).toContainText('import "./nested";');
    await impact.getByRole("button",{name:/util/}).click();
    await expect(impact.getByRole("complementary",{name:"File inspector"}).locator("code").filter({hasText:'import {util} from "./util";'})).toHaveText('import {util} from "./util";');
    await impact.screenshot({path:join(evidence,"task-impact-light.png")});
    await page.screenshot({path:join(evidence,"task-impact-light-context.png")});
    await page.screenshot({path:testInfo.outputPath("task-review.png")});
    await tabs.getByRole("tab",{name:"Summary"}).click();
    await drawer.getByRole("button",{name:"Recorded steps"}).click();
    await expect(drawer.getByRole("heading",{name:"Steps",exact:true})).toBeInViewport();
    await expect(drawer.locator(".tk-detail").getByRole("button",{name:"Review and approve"})).toBeVisible();
    await expect(drawer.locator(".tk-step")).toContainText("Script Editor");
    await expect(drawer.getByText("Lumen Campaign Studio").first()).toBeVisible();
    await drawer.getByRole("button",{name:"Back to the board"}).click();
    await expect(card(page,"attention","Review the Daymark launch script")).toBeVisible();
  });

  test("change impact remains readable and keyboard operable in a narrow dark window",async({page})=>{
    await isolateProviders(page);
    await page.addInitScript(()=>{localStorage.setItem("department-theme","dark");localStorage.setItem("tasks-view","board")});
    await page.route("**/api/departments/*/tasks/*",async route=>{
      const response=await route.fetch();const detail=await response.json();
      detail.files=[{entryId:"fixture",step:0,kind:"edited",path:"C:/fixture/src/example.ts",undone:false}];
      await route.fulfill({response,json:detail});
    });
    await page.route("**/api/departments/*/tasks/*/impact",route=>route.fulfill({json:impactFixture}));
    await page.goto("/?token="+uiToken);
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    await card(page,"attention","Review the Daymark launch script").locator(".tkb-card-main").click();
    const drawer=page.getByRole("complementary",{name:"Tasks"});
    await drawer.getByRole("tab",{name:"Impact"}).click();
    await drawer.getByRole("button",{name:"View technical graph"}).click();
    await expect(drawer.getByRole("button",{name:"Refresh impact"})).toBeVisible();
    await drawer.getByRole("button",{name:/consumer.ts/}).click();
    await expect(drawer.getByRole("complementary",{name:"File inspector"})).toContainText('import {example} from "./example";');
    await expect.poll(()=>drawer.evaluate(el=>el.clientWidth>=window.innerWidth-2)).toBe(true);
    await expect(drawer.getByRole("button",{name:"Review changes",exact:true})).toBeInViewport({ratio:1});
    await page.screenshot({path:join(evidence,"task-impact-dark-wide.png")});
    await drawer.getByRole("tab",{name:"Summary"}).click();
    await page.setViewportSize({width:480,height:900});
    await drawer.getByRole("tab",{name:"Summary"}).focus();
    await page.keyboard.press("ArrowRight");
    await expect(drawer.getByRole("tab",{name:/Changes/})).toHaveAttribute("aria-selected","true");
    await page.keyboard.press("ArrowRight");
    await expect(drawer.getByRole("tab",{name:"Impact"})).toHaveAttribute("aria-selected","true");
    // The panel stays mounted, so the technical graph chosen above is still the one shown.
    await expect(drawer.getByRole("button",{name:"Refresh impact"})).toBeVisible();
    const impact=drawer.getByRole("tabpanel",{name:"Impact"});
    await expect(impact.getByRole("status")).toContainText("Search incomplete");
    await impact.getByRole("button",{name:/consumer.ts/}).click();
    await expect(impact.getByRole("complementary",{name:"File inspector"}).locator("code").filter({hasText:'import {example} from "./example";'})).toHaveText('import {example} from "./example";');
    await expect(impact.getByRole("heading",{name:"File inspector"})).toBeFocused();
    await impact.screenshot({path:join(evidence,"task-impact-dark-narrow.png")});
    await page.screenshot({path:join(evidence,"task-impact-dark-narrow-context.png")});
    expect(await impact.evaluate(el=>el.scrollWidth<=el.clientWidth+1)).toBeTruthy();
    await impact.getByRole("button",{name:"Back to files"}).click();
    await expect(impact.getByRole("button",{name:/consumer.ts/})).toBeFocused();
  });

  test("dark mode and a narrow window show one column at a time",async({page})=>{
    await isolateProviders(page);
    await page.addInitScript(()=>{localStorage.setItem("department-theme","dark");localStorage.setItem("tasks-view","board")});
    await page.goto("/?token="+uiToken);
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    await expect(card(page,"attention","Review the Daymark launch script")).toBeVisible();
    await page.waitForTimeout(400);
    await page.screenshot({path:join(evidence,"tasks-board-dark.png")});
    await page.setViewportSize({width:700,height:900});
    const tabs=page.getByRole("tablist",{name:"Board columns"});
    await expect(tabs).toBeVisible();
    await expect(tabs.getByRole("tab",{name:/Needs you/})).toHaveAttribute("aria-selected","true");
    await expect(page.locator(".tkb-column")).toHaveCount(1);
    await tabs.getByRole("tab",{name:/Done/}).click();
    await expect(card(page,"done","Prepare the Daymark campaign notes")).toBeVisible();
    await page.mouse.move(690,890);await page.waitForTimeout(300);
    await page.screenshot({path:join(evidence,"tasks-board-narrow-dark.png")});
    const width=await page.locator("#tasks-drawer").evaluate(el=>el.getBoundingClientRect().width);
    expect(width).toBeLessThanOrEqual(700);
  });

  test("an action on another department's card switches to it first",async({page})=>{
    await isolateProviders(page);
    await page.addInitScript(()=>localStorage.setItem("tasks-view","board"));
    await page.goto("/?token="+uiToken);
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    await card(page,"attention","Review the Daymark launch script").getByRole("button",{name:"Review and approve"}).click();
    await expect(page.getByRole("complementary",{name:"Tasks"})).toBeHidden();
    await expect(page.locator("#tasks-drawer"),"the old department's drawer is gone after the switch").toHaveCount(1);
    await expect.poll(async()=>(await apiJson<{departmentId:string}>("/api/departments/active")).departmentId).toBe(made.alpha);
    // The button leads straight to the approval dialog (it used to point at a card hidden in the closed status panel).
    const dialog=page.getByRole("dialog");
    await expect(dialog).toBeVisible({timeout:10_000});
    await dialog.screenshot({path:join(evidence,"agent-file-approval.png")});
    // Allow it: the task goes on and finishes on the board.
    await dialog.getByRole("button",{name:"Accept"}).click();
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    await expect(card(page,"done","Review the Daymark launch script")).toBeVisible({timeout:15_000});
  });
});
