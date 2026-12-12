import {execFileSync} from "node:child_process";
import {mkdir,mkdtemp,realpath,rm,writeFile} from "node:fs/promises";
import {tmpdir} from "node:os";
import {basename,isAbsolute,join,relative,sep} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const token="playwright-fixture-token-not-a-secret";
const repo=fileURLToPath(new URL("../..",import.meta.url));
const evidence=process.env.SHEANSUKE_EVIDENCE_DIR??join(repo,"evidencias");
let api:APIRequestContext;
let departmentId="";
let folderId="";
let departmentPath="";
let fixture="";
let globalConfig="";
let hooks="";
const worktreePaths:string[]=[];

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
function git(args:string[]){
  return execFileSync("git",args,{cwd:fixture,env:{...process.env,GIT_CONFIG_NOSYSTEM:"1",GIT_CONFIG_GLOBAL:globalConfig,GIT_TERMINAL_PROMPT:"0"},stdio:"pipe",shell:false}).toString().trim();
}

test.beforeAll(async()=>{api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":token}})});
test.afterAll(async()=>{
  for(const path of worktreePaths){
    try{git(["worktree","remove","--force",path])}catch{/* The isolated test profile is removed with its temporary server. */}
  }
  try{git(["worktree","prune"])}catch{/* The fixture may not have reached git init. */}
  if(folderId&&departmentId)await api.fetch(`/api/departments/${departmentId}/folders/${encodeURIComponent(folderId)}`,{method:"DELETE"}).catch(()=>{});
  if(departmentId){
    await api.fetch(`/api/departments/${departmentId}/git/worktree-selection`,{method:"PUT",headers:{"X-Sheansuke-UI":token,"Content-Type":"application/json"},data:{projectId:null,worktreeId:null}}).catch(()=>{});
    await api.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
    await api.fetch("/api/departments/"+encodeURIComponent(departmentId),{method:"DELETE"}).catch(()=>{});
  }
  await api?.dispose();
  if(fixture)await rm(fixture,{recursive:true,force:true});
  if(globalConfig)await rm(globalConfig,{force:true});
  if(hooks)await rm(hooks,{recursive:true,force:true});
});

test("creates managed worktrees outside the source and switches between them",async({page})=>{
  fixture=await mkdtemp(join(tmpdir(),"w-"));
  globalConfig=fixture+".global-config";hooks=fixture+".empty-hooks";
  await writeFile(globalConfig,"");await mkdir(hooks);
  const gitEnv={...process.env};for(const key of Object.keys(gitEnv))if(/^GIT_/i.test(key))delete gitEnv[key];
  Object.assign(gitEnv,{GIT_CONFIG_NOSYSTEM:"1",GIT_CONFIG_GLOBAL:globalConfig,GIT_TERMINAL_PROMPT:"0"});
  const init=(args:string[])=>execFileSync("git",args,{cwd:fixture,env:gitEnv,stdio:"pipe",shell:false});
  init(["init","--quiet","--initial-branch=main"]);
  init(["config","user.name","Playwright Fixture"]);init(["config","user.email","playwright@example.invalid"]);
  await writeFile(join(fixture,"source.txt"),"Original source stays untouched.\n");
  init(["add","source.txt"]);init(["-c","core.hooksPath="+hooks,"commit","--quiet","--no-verify","-m","fixture"]);
  const sourceHead=git(["rev-parse","HEAD"]),sourceStatus=git(["status","--porcelain"]);

  const department=await apiJson<{id:string;folder:string}>("/api/departments",{method:"POST",data:{name:"Playwright Git Worktrees"}});
  departmentId=department.id;departmentPath=department.folder;
  await apiJson("/api/departments/active",{method:"PUT",data:{departmentId}});
  const added=await apiJson<{folder:{id:string}}>(`/api/departments/${departmentId}/folders`,{method:"POST",data:{path:fixture,confirmBroad:false}});
  folderId=added.folder.id;
  const overview=await apiJson<{repos:{id:string;name:string;state:string;problem?:{code:string}}[]}>(`/api/departments/${departmentId}/git`);
  const sourceRepo=overview.repos.find(item=>item.name===basename(fixture));
  expect(sourceRepo,`Git overview did not discover ${fixture}: ${JSON.stringify(overview.repos)}`).toBeTruthy();

  await noProviders(page);await page.setViewportSize({width:1280,height:900});await page.addInitScript(()=>localStorage.setItem("department-layout-focus","department"));await page.goto("/?token="+token);
  await page.getByRole("button",{name:"Open file explorer"}).click();
  const explorer=page.locator("#file-explorer");await expect(explorer).toBeVisible();
  // Sources tab: every assigned folder with its path and a Git mark, using the same component as Settings.
  await explorer.getByRole("tab",{name:"Sources"}).click();
  const sources=page.locator("#gx-sources-view");
  await expect(sources.locator("code",{hasText:basename(fixture)}).first()).toBeVisible();
  await expect(sources.locator(".folder-badge.is-kind",{hasText:"Git"}).first()).toBeVisible();

  await explorer.getByRole("tab",{name:"Worktrees"}).click();
  const worktreePanel=page.locator("#gx-worktrees-view .gx-project",{hasText:sourceRepo!.name});
  await expect(worktreePanel).toBeVisible();
  await worktreePanel.getByRole("button",{name:`Create worktree: ${sourceRepo!.name}`}).click();
  await worktreePanel.getByLabel("Folder name").fill("one");
  await worktreePanel.getByLabel("New branch name").fill("feature/one");
  await expect(worktreePanel.getByLabel("Create from branch")).toHaveValue("main");
  const firstCreate=page.waitForResponse(response=>response.request().method()==="POST"&&response.url().includes(`/api/departments/${departmentId}/git/worktrees`));
  await worktreePanel.getByRole("form",{name:`Create worktree in ${sourceRepo!.name}`}).getByRole("button",{name:"Create worktree"}).click();
  const firstResponse=await firstCreate;
  expect(firstResponse.ok(),await firstResponse.text()).toBe(true);
  await expect(worktreePanel.locator(".gx-worktree-main .gx-muted",{hasText:"feature/one"})).toBeVisible();

  type Worktree={id:string;name:string;path:string;branch?:string};
  await expect.poll(async()=>{
    const result=await apiJson<{worktrees:Worktree[]}>(`/api/departments/${departmentId}/git`);
    return result.worktrees.find(item=>item.name==="one")??null;
  }).toMatchObject({name:"one",branch:"feature/one"});
  let managed=await apiJson<{worktrees:Worktree[]}>(`/api/departments/${departmentId}/git`);
  const firstWorktree=managed.worktrees.find(item=>item.name==="one");
  expect(firstWorktree).toBeTruthy();worktreePaths.push(firstWorktree!.path);
  const canonicalDepartment=await realpath(departmentPath),canonicalFixture=await realpath(fixture),canonicalFirst=await realpath(firstWorktree!.path);
  const firstRelative=relative(canonicalDepartment,canonicalFirst);
  expect(firstRelative,`department=${departmentPath}; worktree=${firstWorktree!.path}`).toMatch(/^worktrees[\\/]/);
  const sourceRelative=relative(canonicalFixture,canonicalFirst);
  const outsideSource=sourceRelative===".."||sourceRelative.startsWith(".."+sep)||isAbsolute(sourceRelative);
  expect(outsideSource,`source=${canonicalFixture}; worktree=${canonicalFirst}; relative=${sourceRelative}`).toBe(true);
  expect(git(["rev-parse","HEAD"])).toBe(sourceHead);expect(git(["status","--porcelain"])).toBe(sourceStatus);

  await worktreePanel.getByRole("button",{name:`Create worktree: ${sourceRepo!.name}`}).click();
  await worktreePanel.getByLabel("Folder name").fill("two");
  await worktreePanel.getByLabel("New branch name").fill("feature/from-main");
  const secondCreate=page.waitForResponse(response=>response.request().method()==="POST"&&response.url().includes(`/api/departments/${departmentId}/git/worktrees`));
  await worktreePanel.getByRole("form",{name:`Create worktree in ${sourceRepo!.name}`}).getByRole("button",{name:"Create worktree"}).click();
  const secondResponse=await secondCreate;
  expect(secondResponse.ok(),await secondResponse.text()).toBe(true);
  await expect(worktreePanel.locator(".gx-worktree-main .gx-muted",{hasText:"feature/from-main"})).toBeVisible();
  await expect.poll(async()=>{
    managed=await apiJson<{worktrees:Worktree[]}>(`/api/departments/${departmentId}/git`);
    return managed.worktrees.some(item=>item.name==="two"&&item.branch==="feature/from-main");
  }).toBe(true);
  const second=managed.worktrees.find(item=>item.name==="two");
  expect(second).toBeTruthy();worktreePaths.push(second!.path);
  expect(relative(canonicalDepartment,await realpath(second!.path)).split(sep)[0]).toBe("worktrees");
  expect(git(["rev-parse","HEAD"])).toBe(sourceHead);expect(git(["status","--porcelain"])).toBe(sourceStatus);

  // Header: pick the project (its main copy is preselected for the worktree), then a worktree of that project.
  const project=page.getByRole("combobox",{name:"Active project"});
  await expect(project).toHaveValue("");
  await project.selectOption(sourceRepo!.id);
  const context=page.getByRole("combobox",{name:"Active worktree"});
  await expect(context.locator("option").first()).toContainText("main copy");
  await expect(project).toHaveValue(sourceRepo!.id);
  await expect.poll(async()=>await (await api.get(`/api/departments/${departmentId}/git/worktree-selection`)).json()).toEqual({projectId:sourceRepo!.id,worktreeId:null});
  await context.selectOption(firstWorktree!.id);
  await expect.poll(async()=>await (await api.get(`/api/departments/${departmentId}/git/worktree-selection`)).json()).toEqual({projectId:sourceRepo!.id,worktreeId:firstWorktree!.id});
  await expect(context).toHaveValue(firstWorktree!.id);

  // Management: the active worktree cannot be removed; another one can, and its branch stays.
  await expect(worktreePanel.getByRole("button",{name:"Remove worktree one"})).toBeDisabled();
  await worktreePanel.getByRole("button",{name:"Remove worktree two"}).click();
  await worktreePanel.getByRole("button",{name:"Remove worktree",exact:true}).click();
  await expect.poll(async()=>(await apiJson<{worktrees:Worktree[]}>(`/api/departments/${departmentId}/git`)).worktrees.some(item=>item.name==="two")).toBe(false);
  expect(git(["branch","--list","feature/from-main"])).toContain("feature/from-main");

  // Changes follows the selection: only the active worktree.
  await explorer.getByRole("tab",{name:"Changes"}).click();
  await expect(explorer.locator(".gx-scope")).toContainText("worktree one");
  await mkdir(evidence,{recursive:true});
  await page.screenshot({path:join(evidence,"git-worktree-switch.png"),fullPage:true});
  expect(basename(firstWorktree!.path)).toBe("one");
});
