import {execFileSync} from "node:child_process";
import {mkdtemp,mkdir,rm,writeFile} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {expect,request as playwrightRequest,test} from "@playwright/test";

// Real Git in a temporary fixture, with a simulated flow and the isolated test server.
test("a task keeps its starting worktree after the department switches checkout",async({page})=>{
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
    dept=(await call<{id:string}>("/api/departments","POST",{name:"Task delivery fixture"})).id;
    await call("/api/departments/active","PUT",{departmentId:dept});
    folder=(await call<{folder:{id:string}}>(`/api/departments/${dept}/folders`,"POST",{path:source,confirmBroad:false})).folder.id;
    const overview=await call<{repos:{id:string}[]}>(`/api/departments/${dept}/git`);
    const project=overview.repos[0].id;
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
    async function openTask(){
      await expect(drawer.locator('.tkb')).toBeVisible();
      const tabs=drawer.getByRole("tablist",{name:"Board columns"});
      if(await tabs.isVisible())await tabs.getByRole("tab",{name:/^Done/}).click();
      const column=drawer.locator('.tkb-column.is-done');
      const task=column.getByRole("button",{name:"Review delivery fixture. Task delivery fixture. Done. 1 step",exact:true});
      const more=column.getByRole("button",{name:"Load more"});
      for(let i=0;i<20&&!await task.count()&&await more.count();i++){
        const count=await column.locator('.tkb-card').count();
        await more.click();
        await expect.poll(async()=>await column.locator('.tkb-card').count()>count||!await more.count()).toBe(true);
      }
      await task.click();
    }
    await openTask();
    for(const name of ["Summary","Execution","Changes"]){
      await drawer.getByRole("tab",{name:new RegExp("^"+name)}).click();
      const view=drawer.getByRole("tabpanel",{name:new RegExp("^"+name)});
      await expect(view).toBeVisible();
      expect(await view.evaluate(el=>el.scrollWidth<=el.clientWidth+1)).toBe(true);
      if(process.env.SHEANSUKE_EVIDENCE_DIR)await drawer.screenshot({path:join(process.env.SHEANSUKE_EVIDENCE_DIR,"task-"+name+".png")});
    }
    await drawer.getByRole("tab",{name:"Delivery"}).click();
    const panel=drawer.getByRole("tabpanel",{name:"Delivery"});
    const card=panel.getByRole("region",{name:"Delivery context"});
    await expect(panel.getByRole("heading",{name:"Delivery context"})).toBeVisible();
    await expect(card.getByText("feature/one",{exact:true})).toBeVisible();
    await expect(card.getByText(treeHead.slice(0,12),{exact:true})).toBeVisible();
    await panel.getByText("View full details").click();
    await expect(card.getByText(treeHead,{exact:true})).toBeVisible();
    await expect(card.getByText(tree.path,{exact:true})).toBeVisible();
    await panel.getByText("View full details").click();
    const evidence=process.env.SHEANSUKE_EVIDENCE_DIR;
    if(evidence){
      await mkdir(evidence,{recursive:true});
      await drawer.screenshot({path:join(evidence,"task-delivery-light.png")});
    }
    await page.setViewportSize({width:420,height:900});
    await expect(card.getByText("feature/one",{exact:true})).toBeVisible();
    await page.evaluate(()=>localStorage.setItem("department-theme","dark"));
    await page.reload();
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    await openTask();
    await drawer.getByRole("tab",{name:"Delivery"}).click();
    await expect(card.getByText("feature/one",{exact:true})).toBeVisible();
    await expect(page.locator("html")).toHaveAttribute("data-theme","dark");
    if(evidence){
      await card.screenshot({path:join(evidence,"task-delivery-narrow.png")});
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
    await rm(temp,{recursive:true,force:true,maxRetries:8,retryDelay:250});
  }
});
