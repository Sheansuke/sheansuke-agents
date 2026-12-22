import {execFileSync} from "node:child_process";
import {mkdir,mkdtemp,rm,writeFile} from "node:fs/promises";
import {tmpdir} from "node:os";
import {basename,join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const token="playwright-fixture-token-not-a-secret";
const repo=join(fileURLToPath(new URL("../..",import.meta.url)));
const department="default";
const secret="PLAYWRIGHT_FIXTURE_SECRET_MUST_NEVER_APPEAR";
let fixture="";
let globalConfig="";
let hooks="";
let api:APIRequestContext;
let coordinatorId="";
let assignedFolderId:string|undefined;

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
  const departments=await apiJson<Array<{id:string}>>("/api/departments");
  expect(departments.some(item=>item.id===department),"isolated app profile should contain the default department").toBe(true);
  const coordinator=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Git Evidence Coordinator",provider:"codex",departmentId:department}});
  coordinatorId=coordinator.id;
  await apiJson("/api/flow/setCoordinator",{method:"POST",data:{departmentId:department,agentId:coordinatorId}});
  await apiJson("/api/flow/setCoordinatorEnabled",{method:"POST",data:{departmentId:department,enabled:true}});

  fixture=await mkdtemp(join(tmpdir(),"sheansuke-git-e2e-repo-"));
  globalConfig=fixture+".global-config";
  hooks=fixture+".empty-hooks";
  await writeFile(globalConfig,"");
  await mkdir(hooks);
  const gitEnv={...process.env};
  for(const name of Object.keys(gitEnv))if(/^GIT_/i.test(name))delete gitEnv[name];
  Object.assign(gitEnv,{GIT_CONFIG_NOSYSTEM:"1",GIT_CONFIG_GLOBAL:globalConfig,GIT_TERMINAL_PROMPT:"0"});
  const git=(args:string[])=>execFileSync("git",args,{cwd:fixture,env:gitEnv,stdio:"pipe",shell:false});
  git(["init","--quiet","--initial-branch=main"]);
  git(["config","user.name","Playwright Fixture"]);
  git(["config","user.email","playwright@example.invalid"]);
  await writeFile(join(fixture,"tracked.txt"),"before\n");
  await writeFile(join(fixture,"conflict.txt"),"base\n");
  git(["add","tracked.txt"]);
  git(["add","conflict.txt"]);
  git(["-c","core.hooksPath="+hooks,"commit","--quiet","--no-verify","-m","fixture"]);
  git(["checkout","--quiet","-b","fixture-topic"]);
  await writeFile(join(fixture,"conflict.txt"),"topic change\n");
  git(["add","conflict.txt"]);git(["commit","--quiet","-m","topic change"]);
  git(["checkout","--quiet","main"]);
  await writeFile(join(fixture,"conflict.txt"),"main change\n");
  git(["add","conflict.txt"]);git(["commit","--quiet","-m","main change"]);
  try{git(["merge","fixture-topic"])}catch{/* The non-zero exit is the expected unresolved merge conflict. */}
  await writeFile(join(fixture,"tracked.txt"),"before\nafter\n");
  await writeFile(join(fixture,"staged.txt"),"staged fixture\n");
  git(["add","staged.txt"]);
  await writeFile(join(fixture,"hola.md"),"hola");
  await writeFile(join(fixture,".env"),secret+"=do-not-display\n");

  const added=await apiJson<{folder:{id:string}}>("/api/departments/default/folders",{
    method:"POST",headers:{"Content-Type":"application/json"},data:{path:fixture,confirmBroad:false},
  });
  assignedFolderId=added.folder.id;
  const overview=await apiJson<{repos:Array<{id:string;root:string;counts:{staged:number}}>}> ("/api/departments/default/git");
  const fixtureRepo=overview.repos.find(item=>basename(item.root)===basename(fixture));
  expect(fixtureRepo,"the assigned temporary repository should be discovered; repositories: "+JSON.stringify(overview.repos)).toBeDefined();
  expect(fixtureRepo!.counts.staged,"the fixture must contain a staged change before the browser opens").toBeGreaterThan(0);
});

test.afterAll(async()=>{
  if(coordinatorId){
    await api.fetch("/api/flow/setCoordinatorEnabled",{method:"POST",data:{departmentId:department,enabled:false}}).catch(()=>{});
    await api.fetch("/api/flow/setCoordinator",{method:"POST",data:{departmentId:department,agentId:null}}).catch(()=>{});
  }
  if(assignedFolderId)await api.fetch("/api/departments/"+department+"/folders/"+encodeURIComponent(assignedFolderId),{method:"DELETE"}).catch(()=>{});
  await api?.dispose();
  if(fixture)await rm(fixture,{recursive:true,force:true});
  if(globalConfig)await rm(globalConfig,{force:true});
  if(hooks)await rm(hooks,{recursive:true,force:true});
});

test("shows Git status and diff without exposing a sensitive untracked file",async({page})=>{
  await isolateProviders(page);
  await page.setViewportSize({width:1090,height:870});
  await page.addInitScript(()=>localStorage.setItem("department-layout-focus","department"));
  await page.goto("/?token="+token);

  await page.getByRole("button",{name:"Open file explorer"}).click();
  const explorer=page.locator("#file-explorer");
  await expect(explorer).toBeVisible();
  await explorer.getByRole("tab",{name:"Changes"}).click();
  const fixtureRepoButton=explorer.getByRole("button",{name:"Open the repository "+basename(fixture),exact:true});
  if(await fixtureRepoButton.count())await fixtureRepoButton.click();

  await expect(page.getByText("Branch main",{exact:true})).toBeVisible();
  await expect(page.getByText("Staged (index vs. last commit)",{exact:true})).toBeVisible();
  await expect(page.getByText("Not staged (working folder vs. index)",{exact:true})).toBeVisible();
  await expect(page.getByText("Untracked (new files Git does not follow)",{exact:true})).toBeVisible();
  await expect(page.locator(".gx-section").filter({hasText:/Conflicts\s*1/})).toBeVisible();
  await page.screenshot({path:join(repo,"evidencias","git-changes-overview.png"),fullPage:true});
  await page.locator('button[data-row="conflict:conflict.txt"]').click();
  await expect(page.getByText("File in conflict: resolve it in your Git tool. Its diff is not shown here.",{exact:true})).toBeVisible();
  await page.screenshot({path:join(repo,"evidencias","git-changes-conflict.png"),fullPage:true});
  await page.getByRole("button",{name:/Back/}).click();

  await page.getByRole("button",{name:/staged\.txt/}).click();
  await expect(page.getByText("staged fixture",{exact:false})).toBeVisible();
  await expect(page.getByRole("region",{name:"Diff of staged.txt"}).first()).toBeVisible();
  await page.screenshot({path:join(repo,"evidencias","git-changes-staged-diff.png"),fullPage:true});
  await page.getByRole("button",{name:/Back/}).click();

  await page.getByRole("button",{name:/tracked\.txt/}).click();
  await expect(page.locator("#gx-panel .gx-l.is-add .gx-text")).toHaveText("after");
  await page.screenshot({path:join(repo,"evidencias","git-changes-unstaged-diff.png"),fullPage:true});
  await page.getByRole("button",{name:/Back/}).click();

  await page.getByRole("button",{name:/hola\.md/}).click();
  await expect(page.locator("#gx-panel .gx-l.is-add .gx-text")).toHaveText("hola");
  await expect(page.getByRole("region",{name:"General chat"}).getByRole("switch",{name:/Coordinator/})).toHaveAttribute("aria-checked","true");
  await page.screenshot({path:join(repo,"evidencias","git-changes.png"),fullPage:true});
  await page.getByRole("button",{name:/Back/}).click();

  await page.getByRole("button",{name:/\.env/}).click();
  await expect(page.getByText("This file may hold credentials or keys: Git says it changed, but the app does not read or show its content.",{exact:true})).toBeVisible();
  await expect(page.getByText(new RegExp(secret))).toHaveCount(0);
  await expect(page.locator("body")).not.toContainText(secret);
  await page.screenshot({path:join(repo,"evidencias","git-changes-sensitive-file-hidden.png"),fullPage:true});
});
