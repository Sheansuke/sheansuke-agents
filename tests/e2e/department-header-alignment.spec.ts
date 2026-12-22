import {expect,test} from "@playwright/test";

test("aligns department, project and worktree controls",async({page})=>{
  const repo={id:"fixture-project",name:"Example project",root:"C:/fixture",sources:[],limited:false,state:"ok",head:{branch:"main",detached:false,unborn:false},localBranches:["main"],counts:{staged:0,unstaged:0,untracked:0,conflicts:0},truncated:false};
  const tree={id:"task-tree",repoId:repo.id,repoName:repo.name,name:"task-ffd62c86-e7e",branch:"sheansuke/task-ffd62c86-e7e",path:"C:/fixture/task",locked:false,prunable:false,detached:false};
  await page.route(/\/api\/departments\/[^/]+\/git(?:\/worktree-selection)?$/,async route=>{
    const selection=route.request().url().endsWith("/worktree-selection");
    await route.fulfill({json:selection?{projectId:repo.id,worktreeId:tree.id}:{git:{available:true,version:"fixture"},repos:[repo],worktrees:[tree],withoutGit:[],omitted:0,generatedAt:0}});
  });
  await page.addInitScript(()=>localStorage.setItem("department-layout-focus","department"));
  await page.goto("/?token=playwright-fixture-token-not-a-secret");
  const project=page.getByRole("combobox",{name:"Active project"});
  const worktree=page.getByRole("combobox",{name:"Active worktree"});
  await expect(worktree).toBeVisible();
  const controls=[page.locator(".department-switcher-toggle"),project.locator(".."),worktree.locator("..")];
  for(const control of controls)await expect(control).toBeVisible();
  const boxes=await Promise.all(controls.map(control=>control.boundingBox()));
  const centers=boxes.map(box=>box!.y+box!.height/2);
  expect(Math.max(...centers)-Math.min(...centers)).toBeLessThanOrEqual(2);
  const value=worktree.locator("..").locator("span[aria-hidden]");
  await expect(value).toContainText(tree.name);
  await expect(value).toContainText(tree.branch);
  for(const width of [1100,820,420]){
    if(width===820)await page.getByRole("button",{name:/Show department and chat/}).click();
    await page.setViewportSize({width,height:900});
    await expect(value).toBeVisible();
    await worktree.focus();
    expect(await value.evaluate(el=>el.scrollWidth<=el.clientWidth+1&&el.scrollHeight<=el.clientHeight+1)).toBe(true);
    await page.locator(".department-heading").screenshot({path:"evidencias/worktree-header-"+width+".png"});
  }
});
