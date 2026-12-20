import {mkdir} from "node:fs/promises";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const token="playwright-fixture-token-not-a-secret";
const repo=fileURLToPath(new URL("../..",import.meta.url));
const evidence=process.env.SHEANSUKE_EVIDENCE_DIR??join(repo,"evidencias");
const simulatedCwd=process.platform==="win32"?"C:\\demo\\project":"/demo/project";
let api:APIRequestContext;
let departmentId="";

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
    await api.fetch("/api/departments/"+encodeURIComponent(departmentId),{method:"DELETE"}).catch(()=>{});
  }
  await api?.dispose();
});

test("simulated command approval is isolated from generic file approval and never executes",async({page})=>{
  const department=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name:"Playwright Agent Commands"}});
  departmentId=department.id;
  await apiJson("/api/departments/active",{method:"PUT",data:{departmentId}});
  const agent=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"DemoAgent",provider:"claude",departmentId}});
  await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId,stages:[[agent.id]]}});
  const conversation=await apiJson<{id:string}>("/api/chat/conversations",{method:"POST",data:{kind:"general",agent:null,title:"Command approval simulation"}});
  await apiJson("/api/flow/start",{method:"POST",data:{departmentId,conversationId:conversation.id,text:"[sim:command:DemoAgent] Check a simulated command",references:[],mode:"simulated",language:"en"}});

  type Approval={id:string;command?:{command:string;cwd:string;os:string;canRemember:boolean}};
  await expect.poll(async()=>{
    const approvals=await apiJson<Approval[]>(`/api/departments/${departmentId}/file-approvals`);
    return approvals.find(item=>item.command?.os==="simulation")?.command??null;
  }).toMatchObject({command:"npm run test",cwd:simulatedCwd,os:"simulation",canRemember:false});
  const approvals=await apiJson<Approval[]>(`/api/departments/${departmentId}/file-approvals`);
  const approval=approvals.find(item=>item.command?.os==="simulation");
  expect(approval?.id).toBeTruthy();
  const generic=await api.fetch(`/api/file-approvals/${approval!.id}`,{method:"POST",data:{approve:true}});
  expect(generic.ok()).toBe(false);
  const shared=await api.fetch(`/api/command-approvals/${approval!.id}`,{method:"POST",data:{decision:"department"}});
  expect(shared.ok()).toBe(false);

  await noProviders(page);await page.setViewportSize({width:1280,height:900});await page.goto("/?token="+token);
  // Plain words: it says a command is asked, shows it, and the dock names where to approve.
  await expect(page.locator(".status-dock-text")).toContainText("wants to run a command: npm run test");
  const details=page.locator(".status-dock-review");
  await expect(details).toBeVisible();await details.click();
  const dialog=page.getByRole("dialog");
  await expect(dialog).toContainText("Simulation: no command will run.");
  await expect(dialog).toContainText("npm run test");
  await expect(dialog).toContainText(simulatedCwd);
  await expect(dialog.getByRole("button",{name:"Reject"})).toBeFocused();
  await mkdir(evidence,{recursive:true});
  await dialog.screenshot({path:join(evidence,"agent-command-approval-simulated.png")});

  const accepted=await api.fetch(`/api/command-approvals/${approval!.id}`,{method:"POST",data:{decision:"approve"}});
  expect(accepted.ok()).toBe(true);
  await expect.poll(()=>apiJson<unknown[]>(`/api/departments/${departmentId}/command-runs`)).toHaveLength(0);
  await expect.poll(()=>apiJson<unknown[]>(`/api/departments/${departmentId}/command-rules`)).toHaveLength(0);
});

test("project permission preview and revocation with simulated responses",async({page})=>{
  await noProviders(page);
  const target=departmentId||"default";
  let granted=false;
  const rule={id:"fixture",flowId:"@project:department\n/demo/project",agentId:"@department",command:"npm test",cwd:"/demo/project",createdAt:"2026-12-20 12:00:00",os:"simulation",shell:"simulated shell"};
  await page.route("**/file-approvals",route=>route.fulfill({json:granted?[]:[{
    id:"fixture",departmentId:target,agentId:"fixture",agentName:"Worker",op:"ask",path:"Command",reasons:[],
    preview:{kind:"command"},createdAt:Date.now(),expiresAt:Date.now()+600000,
    command:{...rule,canRemember:true,canShare:true,project:rule.cwd}
  }]}));
  await page.route("**/command-approvals/fixture",route=>{
    expect(route.request().postDataJSON().decision).toBe("project");granted=true;return route.fulfill({json:{}});
  });
  await page.route("**/command-mode",route=>route.fulfill({json:"remember"}));
  let revoked=false;
  await page.route("**/command-rules",route=>route.fulfill({json:granted&&!revoked?[rule]:[]}));
  await page.route("**/command-rules/fixture/revoke",route=>{revoked=true;return route.fulfill({json:{}})});
  await page.goto("/?token="+token);
  await mkdir(evidence,{recursive:true});
  for(const theme of ["light","dark"]){
    await page.setViewportSize({width:theme==="light"?1280:420,height:900});
    await page.evaluate(t=>localStorage.setItem("department-theme",t),theme);
    await page.reload();
    await page.locator(".status-dock-review").press("Enter");
    const dialog=page.getByRole("dialog");
    await expect(dialog.getByRole("button",{name:"Reject"})).toBeFocused();
    await dialog.getByLabel("Permission scope").selectOption("project");
    await expect(dialog.getByText(/without a sandbox/)).toBeVisible();
    expect(await dialog.evaluate(el=>el.scrollWidth<=el.clientWidth+1)).toBe(true);
    await dialog.screenshot({path:join(evidence,"project-grant-"+theme+".png")});
  }
  await page.getByRole("button",{name:"Allow for this project"}).press("Enter");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  for(const theme of ["light","dark"]){
    await page.setViewportSize({width:theme==="light"?1280:420,height:900});
    await page.evaluate(t=>localStorage.setItem("department-theme",t),theme);
    await page.reload();
    await page.getByRole("button",{name:"Settings",exact:true}).click();
    const panel=page.getByRole("dialog",{name:"Settings"});
    await panel.getByRole("navigation",{name:"Settings"}).getByRole("button",{name:"Permissions"}).press("Enter");
    await panel.getByText("Remembered permissions (1)").press("Enter");
    await panel.locator("summary").filter({hasText:"npm test"}).press("Enter");
    await expect(panel.getByText(/Granted ·/)).toBeVisible();
    await panel.getByRole("button",{name:"Revoke permission"}).focus();
    await expect(panel.getByRole("button",{name:"Revoke permission"})).toBeInViewport();
    await panel.screenshot({path:join(evidence,"project-rules-"+theme+".png")});
  }
  await page.getByRole("button",{name:"Revoke permission"}).press("Enter");
  await expect(page.getByText("Permission revoked")).toBeVisible();
  await expect(page.getByText("There are no remembered permissions.")).toBeVisible();
  await page.getByRole("dialog",{name:"Settings"}).screenshot({path:join(evidence,"project-revoked.png")});
});
