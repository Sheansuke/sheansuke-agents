import {execFileSync} from "node:child_process";
import {mkdtemp,mkdir,rm,writeFile} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {expect,request as playwrightRequest,test} from "@playwright/test";

// Real Git in a temporary fixture, with a simulated flow and the isolated test server.
test("reviewing a task shows commits and requires confirmation before publication",async({page})=>{
  const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
  const token="playwright-fixture-token-not-a-secret";
  const temp=await mkdtemp(join(tmpdir(),"sheansuke-delivery-"));
  const source=join(temp,"source"),config=join(temp,"gitconfig");
  const env={...process.env};
  for(const key of Object.keys(env))if(/^GIT_/i.test(key))delete env[key];
  Object.assign(env,{GIT_CONFIG_NOSYSTEM:"1",GIT_CONFIG_GLOBAL:config,GIT_TERMINAL_PROMPT:"0"});
  const git=(cwd:string,args:string[])=>execFileSync("git",args,{cwd,env,stdio:"pipe"}).toString().trim();
  const api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":token}});
  const call=async<T>(path:string,method="GET",data?:unknown):Promise<T>=>{
    const r=await api.fetch(path,{method,data});
    if(!r.ok())throw Error(`${method} ${path}: ${r.status()} ${await r.text()}`);
    return r.json() as Promise<T>;
  };
  let dept="",folder="",agent="";
  try{
    await mkdir(source);await writeFile(config,"");
    git(source,["init","-q","-b","main"]);
    git(source,["config","user.name","Fixture"]);git(source,["config","user.email","fixture@example.invalid"]);
    await writeFile(join(source,"readme.txt"),"Initial\n");
    git(source,["add","."]);git(source,["commit","-q","-m","Initial"]);
    const mainHead=git(source,["rev-parse","HEAD"]);
    dept=(await call<{id:string}>("/api/departments","POST",{name:"Delivery fixture"})).id;
    await call("/api/departments/active","PUT",{departmentId:dept});
    folder=(await call<{folder:{id:string}}>(`/api/departments/${dept}/folders`,"POST",{path:source,confirmBroad:false})).folder.id;
    const overview=await call<{repos:{id:string}[]}>(`/api/departments/${dept}/git`);
    const project=overview.repos[0].id;
    git(source,["remote","add","origin","https://github.com/example/project.git"]);
    const tree=await call<{id:string;path:string}>(`/api/departments/${dept}/git/worktrees`,"POST",{repo:project,name:"one",branch:"feature/one",baseBranch:"main"});
    await writeFile(join(tree.path,"change.txt"),"Worktree only\n");
    git(tree.path,["add","."]);git(tree.path,["commit","-q","-m","Worktree change"]);
    const treeHead=git(tree.path,["rev-parse","HEAD"]);
    expect(treeHead).not.toBe(mainHead);
    await call(`/api/departments/${dept}/git/worktree-selection`,"PUT",{projectId:project,worktreeId:tree.id});
    agent=(await call<{id:string}>("/api/agents","POST",{name:"Worker",provider:"claude",departmentId:dept})).id;
    await call("/api/flow/setOrder","POST",{departmentId:dept,stages:[[agent]]});
    const chat=await call<{id:string}>("/api/chat/conversations","POST",{kind:"general",agent:null,title:"Delivery"});
    const flow=await call<{flow:{id:string}}>("/api/flow/start","POST",{departmentId:dept,conversationId:chat.id,text:"Review delivery fixture",references:[],mode:"simulated",language:"en"});
    const path=`/api/departments/${dept}/tasks/${flow.flow.id}`;
    type Detail={task:{status:string};gitContext:{status:string;location:{branch:string;baseCommit:string;worktreePath:string}}};
    await expect.poll(async()=>(await call<Detail>(path)).task.status).toBe("done");
    await call(`/api/departments/${dept}/git/worktree-selection`,"PUT",{projectId:project,worktreeId:null});
    expect((await call<Detail>(path)).gitContext.location).toMatchObject({branch:"feature/one",baseCommit:treeHead,worktreePath:tree.path});
    await page.route("**/*",route=>{
      const url=new URL(route.request().url());
      if(url.origin!==origin)return route.abort();
      if(url.pathname==="/api/providers"||url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))return route.fulfill({json:[]});
      if(url.pathname==="/api/chat"||url.pathname==="/api/chat/steer")return route.abort();
      return route.continue();
    });
    await page.goto("/?token="+token);
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    const drawer=page.getByRole("complementary",{name:"Tasks"});
    await drawer.getByRole("button",{name:"Review delivery fixture. Delivery fixture. Done. 1 step",exact:true}).click();
    await drawer.getByRole("tab",{name:"Delivery"}).click();
    const panel=drawer.getByRole("tabpanel",{name:"Delivery"});
    const card=panel.getByRole("region",{name:"Delivery context"});
    await expect(panel.getByRole("heading",{name:"Delivery context"})).toBeVisible();
    await expect(panel.getByText("feature/one")).toBeVisible();
    await expect(panel.getByText(treeHead.slice(0,12),{exact:true})).toBeVisible();
    const review=panel.getByRole("region",{name:"Delivery review"});
    await expect(review.getByRole("heading",{name:"Review and publication"})).toBeVisible();
    await expect(review.getByText("feature/one")).toBeVisible();
    await review.getByText("History and metrics").press("Enter");
    await expect(review.getByText(/Human decisions for commands and delivery/)).toBeVisible();
    await expect(review.getByText(/Automatic command queries \/ PR checks/)).toBeVisible();
    if(process.env.SHEANSUKE_EVIDENCE_DIR){
      await mkdir(process.env.SHEANSUKE_EVIDENCE_DIR,{recursive:true});
      await review.screenshot({path:join(process.env.SHEANSUKE_EVIDENCE_DIR,"delivery-review-light.png")});
    }
    await review.getByText("Commits and differences").click();
    await expect(review.getByText(/Worktree change/)).toBeVisible();
    const publish=review.getByRole("button",{name:"Publish and create PR"});
    await publish.focus();
    await page.keyboard.press("Enter");
    await expect(review.getByRole("group",{name:"Confirm operation"})).toBeVisible();
    await expect(review.getByLabel("PR title")).toHaveValue("Review delivery fixture");
    await review.getByRole("button",{name:"Cancel"}).press("Enter");
    await expect(review.getByRole("group",{name:"Confirm operation"})).toHaveCount(0);
    await expect(review.getByRole("button",{name:"Clean up worktree"})).toBeDisabled();
    await page.setViewportSize({width:420,height:900});
    await page.evaluate(()=>localStorage.setItem("department-theme","dark"));
    await page.reload();
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    await drawer.getByRole("button",{name:"Review delivery fixture. Delivery fixture. Done. 1 step",exact:true}).click();
    await drawer.getByRole("tab",{name:"Delivery"}).click();
    await expect(review.getByRole("heading",{name:"Review and publication"})).toBeVisible();
    await expect(page.locator("html")).toHaveAttribute("data-theme","dark");
    await expect(review.getByText("feature/one")).toBeVisible();
    await review.getByText("Commits and differences").press("Enter");
    expect(await review.evaluate(el=>el.scrollWidth<=el.clientWidth+1)).toBe(true);
    await publish.focus();
    await expect(publish).toBeInViewport();
    await page.setViewportSize({width:420,height:1450});
    await review.evaluate(el=>el.scrollIntoView({block:"center"}));
    if(process.env.SHEANSUKE_EVIDENCE_DIR){
      await mkdir(process.env.SHEANSUKE_EVIDENCE_DIR,{recursive:true});
      await review.screenshot({path:join(process.env.SHEANSUKE_EVIDENCE_DIR,"delivery-review-dark.png")});
    }
  }finally{
    if(dept){
      await api.fetch(`/api/departments/${dept}/git/worktree-selection`,{method:"PUT",data:{projectId:null,worktreeId:null}}).catch(()=>{});
      if(folder)await api.fetch(`/api/departments/${dept}/folders/${folder}`,{method:"DELETE"}).catch(()=>{});
      await api.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
      if(agent)await api.fetch("/api/agents/"+agent,{method:"DELETE"}).catch(()=>{});
      await api.fetch("/api/departments/"+dept,{method:"DELETE"}).catch(()=>{});
    }
    await api.dispose();
    await rm(temp,{recursive:true,force:true});
  }
});
