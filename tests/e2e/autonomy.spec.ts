import {execFileSync} from "node:child_process";
import {mkdtemp,mkdir,rm,writeFile} from "node:fs/promises";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {expect,request as playwrightRequest,test} from "@playwright/test";

// Real Git in a temporary fixture, with a simulated flow and the isolated test server.
test("review mixed stages and isolate the approved task without copying local changes",async({page})=>{
  test.setTimeout(90000);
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
  let dept="",folder="";
  const agents:string[]=[];
  try{
    await mkdir(source);await writeFile(config,"");
    git(source,["init","-q","-b","main"]);
    git(source,["config","user.name","Fixture"]);git(source,["config","user.email","fixture@example.invalid"]);
    await writeFile(join(source,"readme.txt"),"Initial\n");
    git(source,["add","."]);git(source,["commit","-q","-m","Initial"]);
    const mainHead=git(source,["rev-parse","HEAD"]);
    dept=(await call<{id:string}>("/api/departments","POST",{name:"Autonomy fixture"})).id;
    await call("/api/departments/active","PUT",{departmentId:dept});
    folder=(await call<{folder:{id:string}}>(`/api/departments/${dept}/folders`,"POST",{path:source,confirmBroad:false})).folder.id;
    const overview=await call<{repos:{id:string}[]}>(`/api/departments/${dept}/git`);
    const project=overview.repos[0].id;
    await writeFile(join(source,"readme.txt"),"Local only");
    await call(`/api/departments/${dept}/git/worktree-selection`,"PUT",{projectId:project,worktreeId:null});
    for(const name of ["Lead","Writer","Artist","Animator"]){
      agents.push((await call<{id:string}>("/api/agents","POST",{name,provider:"claude",departmentId:dept})).id);
    }
    await call("/api/flow/setCoordinator","POST",{departmentId:dept,agentId:agents[0]});
    await call("/api/flow/setOrder","POST",{departmentId:dept,stages:agents.slice(1).map(id=>[id])});
    await call("/api/flow/setCoordinatorEnabled","POST",{departmentId:dept,enabled:true});
    const chat=await call<{id:string}>("/api/chat/conversations","POST",{kind:"general",agent:null,title:"Delivery"});
    const draft=async(marker="")=>{
      await call("/api/flow/planMessage","POST",{departmentId:dept,conversationId:chat.id,text:"[sim:plan] Prepare a short animation"+marker,references:[],mode:"simulated",language:"en"});
      const current=async()=>(await call<{coordinator:{plan?:{id:string;status:string}}}>(`/api/departments/${dept}/flow`)).coordinator.plan;
      await expect.poll(async()=>(await current())?.status).toBe("draft");
      return (await current())!.id;
    };
    const planId=await draft();
    const bad=await api.post("/api/flow/planApprove",{data:{planId,checkout:{projectId:project,baseBranch:"missing",automatic:false}}});
    expect(bad.status()).toBe(400);
    expect(await bad.text()).toContain("plan.checkout");
    expect((await call<{worktrees:unknown[]}>(`/api/departments/${dept}/git`)).worktrees).toHaveLength(0);
    await page.route("**/*",route=>{
      const url=new URL(route.request().url());
      if(url.origin!==origin)return route.abort();
      if(url.pathname==="/api/providers"||url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))return route.fulfill({json:[]});
      if(url.pathname==="/api/chat"||url.pathname==="/api/chat/steer")return route.abort();
      return route.continue();
    });
    await page.goto("/?token="+token);
    const evidence=process.env.SHEANSUKE_EVIDENCE_DIR;
    if(evidence)await mkdir(evidence,{recursive:true});
    await page.getByRole("button",{name:"Settings",exact:true}).click();
    const settings=page.getByRole("dialog",{name:"Settings"});
    const tab=settings.getByRole("navigation",{name:"Settings"}).getByRole("button",{name:"Permissions"});
    await tab.focus();await page.keyboard.press("Enter");
    const autoStart=settings.getByRole("switch",{name:/Auto-start plans/});
    await autoStart.press("Enter");
    await settings.getByRole("alertdialog").getByRole("button",{name:"Cancel"}).click();
    await expect(autoStart).not.toBeChecked();
    await expect(autoStart).toBeFocused();
    const proposalsSwitch=settings.getByRole("switch",{name:/Propose configuration changes/});
    await proposalsSwitch.click();
    await expect(proposalsSwitch).toBeChecked();
    await expect(page.locator(".configwrites-toggle.autorun-toggle-chat").first()).toBeChecked();
    await proposalsSwitch.click();
    await expect(proposalsSwitch).not.toBeChecked();
    const mode=settings.getByLabel("Department permissions");
    await expect(mode).toHaveValue("ask");
    await expect(settings.getByText("Automatic permits only fixed Git queries.", {exact:false})).toBeVisible();
    await settings.getByText("Automatic mode scope").press("Enter");
    await expect(settings.getByText(/git branch --show-current/)).toBeVisible();
    await mode.selectOption("auto");
    await expect.poll(()=>call(`/api/departments/${dept}/command-mode`)).toBe("auto");
    await expect(mode).toHaveValue("auto");
    if(evidence)await settings.screenshot({path:join(evidence,"commands-light.png")});
    await page.setViewportSize({width:420,height:900});
    await page.evaluate(()=>localStorage.setItem("department-theme","dark"));
    await page.reload();
    await page.getByRole("button",{name:"Settings",exact:true}).click();
    await tab.click();
    await expect(mode).toHaveValue("auto");
    await expect(page.locator("html")).toHaveAttribute("data-theme","dark");
    if(evidence)await settings.screenshot({path:join(evidence,"commands-dark.png")});
    await page.keyboard.press("Escape");
    await page.setViewportSize({width:1440,height:1000});
    const plan=page.locator(".plan-card.is-draft:not(.is-tasks)");
    await plan.getByRole("button",{name:"Edit tasks"}).click();
    await plan.getByLabel("Stage for Artist").selectOption("1");
    await plan.getByLabel("Stage for Animator").selectOption("2");
    await plan.getByRole("button",{name:"Save changes"}).click();
    await expect(plan.getByText(/after Stage 1/)).toBeVisible();
    await plan.getByText(/Worktree · Manual/).press("Enter");
    await plan.getByLabel("Isolation for this task").selectOption("create");
    await expect(plan.getByLabel(/Base branch/)).toHaveValue("main");
    if(evidence){
      await plan.locator(".plan-stages").evaluate(el=>el.scrollIntoView({block:"center"}));
      await plan.locator(".plan-stages").screenshot({path:join(evidence,"mixed-stages.png")});
      await plan.getByLabel("Isolation for this task").locator("xpath=ancestor::details[1]").screenshot({path:join(evidence,"worktree-choice.png")});
    }
    await page.setViewportSize({width:420,height:900});
    await expect(plan.getByLabel(/Base branch/)).toBeVisible();
    expect(await plan.evaluate(el=>el.scrollWidth<=el.clientWidth+1)).toBe(true);
    await page.setViewportSize({width:1440,height:1000});
    const response=page.waitForResponse(r=>r.url().endsWith("/api/flow/planApprove"));
    await plan.getByRole("button",{name:"Approve and start"}).click();
    const result=await response;
    expect(result.ok(),await result.text()).toBeTruthy();
    const {flow}=await result.json();
    expect(flow.steps.map((s:{stage:number})=>s.stage)).toEqual([1,1,2]);
    const detail=()=>call<{task:{status:string};gitContext:{location:{branch:string;baseCommit:string;worktreePath:string}}}>(`/api/departments/${dept}/tasks/${flow.id}`);
    await expect.poll(async()=>(await detail()).task.status,{timeout:20000}).toBe("done");
    await page.setViewportSize({width:1920,height:1000});
    const bubble=page.locator(".flow-delivery-bubble").first();
    await expect(bubble).toBeVisible();
    await bubble.locator(".scene-bubble-summary").evaluate(el=>el.textContent="Long delivery with files ".repeat(40));
    await expect.poll(async()=>{
      const sign=(await page.locator(".flow-mode-scene").boundingBox())!;
      return (await bubble.boundingBox())!.y-sign.y-sign.height;
    }).toBeGreaterThan(0);
    if(evidence)await page.screenshot({path:join(evidence,"office-long-delivery-top.png")});
    await bubble.getByRole("button",{name:/^Close: Final delivery by/}).focus();
    await expect(bubble.getByRole("button",{name:/^Close: Final delivery by/})).toBeInViewport();
    if(evidence)await page.screenshot({path:join(evidence,"office-long-delivery.png")});
    const location=(await detail()).gitContext.location;
    expect(location.branch).toBe("sheansuke/task-"+planId.slice(0,12));
    expect(location.baseCommit).toBe(mainHead);
    expect(git(location.worktreePath,["status","--porcelain"])).toBe("");
    expect(git(source,["status","--porcelain"])).toContain("readme.txt");
    expect(git(source,["branch","--show-current"])).toBe("main");
    const duplicate=await api.post("/api/flow/planApprove",{data:{planId,checkout:{projectId:project,baseBranch:"main",automatic:false}}});
    expect(duplicate.ok()).toBe(false);
    await call(`/api/departments/${dept}/git/worktree-selection`,"PUT",{projectId:project,worktreeId:null});
    const textPlan=await draft();
    const textRun=await call<{flow:{id:string}}>("/api/flow/planApprove","POST",{planId:textPlan,checkout:{projectId:project,baseBranch:"main",automatic:true}});
    await expect.poll(async()=>(await call<{task:{status:string}}>(`/api/departments/${dept}/tasks/${textRun.flow.id}`)).task.status,{timeout:20000}).toBe("done");
    expect((await call<{worktrees:unknown[]}>(`/api/departments/${dept}/git`)).worktrees).toHaveLength(1);
    // This simulation marker declares file-producing tasks. Lead is the coordinator and has no worker step.
    const filePlan=await draft(" [sim:nofiles:Lead]");
    const fileRun=await call<{flow:{id:string}}>("/api/flow/planApprove","POST",{planId:filePlan,checkout:{projectId:project,baseBranch:"main",automatic:true}});
    const fileDetail=()=>call<{task:{status:string};gitContext:{location:{worktreePath:string}}}>(`/api/departments/${dept}/tasks/${fileRun.flow.id}`);
    await expect.poll(async()=>(await fileDetail()).task.status,{timeout:20000}).toBe("done");
    const second=(await fileDetail()).gitContext.location;
    expect(second.worktreePath).not.toBe(location.worktreePath);
    expect(git(second.worktreePath,["branch","--show-current"])).toBe("sheansuke/task-"+filePlan.slice(0,12));
    expect((await detail()).gitContext.location).toEqual(location);
    expect(git(source,["status","--porcelain"])).toContain("readme.txt");
  }finally{
    if(dept){
      await api.fetch(`/api/departments/${dept}/git/worktree-selection`,{method:"PUT",data:{projectId:null,worktreeId:null}}).catch(()=>{});
      if(folder)await api.fetch(`/api/departments/${dept}/folders/${folder}`,{method:"DELETE"}).catch(()=>{});
      await api.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
      for(const agent of agents)await api.fetch("/api/agents/"+agent,{method:"DELETE"}).catch(()=>{});
      await api.fetch("/api/departments/"+dept,{method:"DELETE"}).catch(()=>{});
    }
    await api.dispose();
    await rm(temp,{recursive:true,force:true});
  }
});
