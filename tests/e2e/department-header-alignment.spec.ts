import {expect,test} from "@playwright/test";

test("aligns department, project and worktree controls",async({page})=>{
  const repo={id:"fixture-project",name:"Example project",root:"C:/fixture",sources:[],limited:false,state:"ok",head:{branch:"main",detached:false,unborn:false},localBranches:["main"],counts:{staged:0,unstaged:0,untracked:0,conflicts:0},truncated:false};
  await page.route(/\/api\/departments\/[^/]+\/git(?:\/worktree-selection)?$/,async route=>{
    const selection=route.request().url().endsWith("/worktree-selection");
    await route.fulfill({json:selection?{projectId:repo.id,worktreeId:null}:{git:{available:true,version:"fixture"},repos:[repo],worktrees:[],withoutGit:[],omitted:0,generatedAt:0}});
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
});
