import {expect,test} from "@playwright/test";

const token="playwright-fixture-token-not-a-secret";

test("chat focus ring stays clear of flow controls",async({page,request})=>{
  const headers={"X-Sheansuke-UI":token};
  const department=await (await request.post("/api/departments",{headers,data:{name:"Focus fixture"}})).json() as {id:string};
  let agent="";
  try{
    await request.put("/api/departments/active",{headers,data:{departmentId:department.id}});
    agent=(await (await request.post("/api/agents",{headers,data:{name:"Focus lead",provider:"claude",departmentId:department.id}})).json() as {id:string}).id;
    await request.post("/api/flow/setCoordinator",{headers,data:{departmentId:department.id,agentId:agent}});
    await request.post("/api/flow/setCoordinatorEnabled",{headers,data:{departmentId:department.id,enabled:true}});
    await page.goto("/?token="+token);
    const composer=page.locator(".chat-panel .composer-input textarea");
    const toolbar=page.locator(".chat-panel .flow-mode-chat");
    await expect(toolbar).toBeVisible();
    await composer.focus();
    await expect(composer).toBeFocused();
    const gap=await composer.evaluate(el=>{
      const toolbar=el.closest(".chat-panel")?.querySelector(".flow-mode-chat");
      return toolbar?el.getBoundingClientRect().top-toolbar.getBoundingClientRect().bottom:0;
    });
    expect(gap).toBeGreaterThan(6);
  }finally{
    await request.put("/api/departments/active",{headers,data:{departmentId:"default"}});
    if(agent)await request.delete("/api/agents/"+agent,{headers});
    await request.delete("/api/departments/"+department.id,{headers});
  }
});

// The test server uses an isolated home and a test-mode UI build; never call real providers.
test.beforeEach(async ({page}, testInfo)=>{
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if(url.origin!==new URL(testInfo.project.use.baseURL as string).origin)return route.abort();
    if(url.pathname==="/api/providers"||url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname==="/api/chat"||url.pathname==="/api/chat/steer")return route.fulfill({status:503,body:"Provider calls are disabled in this test."});
    return route.continue();
  });
});

test("workspace panels fit the viewport and keep their controls in light and dark themes",async({page},testInfo)=>{
  await page.addInitScript(()=>localStorage.setItem("department-theme","light"));
  await page.goto("/?token="+token);
  const office=page.locator(".department-column");
  const chat=page.locator(".chat-panel");
  const output=page.locator(".bottom-panel");
  const settings=page.getByRole("button",{name:"Settings",exact:true});
  await expect(office).toBeVisible();
  await expect(chat).toBeVisible();
  await expect(output).toBeHidden();
  await page.getByRole("button",{name:/Expand chat to the whole window/}).click();
  await expect(office).toBeHidden();
  await expect(output).toBeHidden();
  await page.getByRole("button",{name:/Show department and chat/}).click();
  await expect(output).toBeHidden();
  await page.getByRole("button",{name:"Open file explorer"}).click();
  const explorer=page.getByRole("complementary",{name:"Files"});
  await expect(explorer).toBeVisible();
  await explorer.getByRole("button",{name:"Close file explorer"}).click();
  await page.getByRole("button",{name:"Open the department's tasks"}).click();
  const tasks=page.getByRole("complementary",{name:"Tasks"});
  await expect(tasks.getByRole("button",{name:"Tasks",exact:true})).toBeVisible();
  await expect(tasks.getByRole("button",{name:"Board",exact:true})).toBeVisible();
  await tasks.getByRole("button",{name:"Close tasks"}).click();

  for(const {width,height} of [{width:1440,height:1000},{width:900,height:800},{width:700,height:900},{width:390,height:844},{width:320,height:720}]){
    await page.setViewportSize({width,height});
    const boxes=await Promise.all([office.boundingBox(),chat.boundingBox()]);
    expect(boxes.every(Boolean)).toBeTruthy();
    const [a,b]=boxes as [{x:number;y:number;width:number;height:number},{x:number;y:number;width:number;height:number}];
    for(const box of [a,b]){expect(box.x).toBeGreaterThanOrEqual(-1);expect(box.x+box.width).toBeLessThanOrEqual(width+1)}
    expect(await page.evaluate(()=>document.documentElement.scrollWidth),"page does not overflow horizontally").toBeLessThanOrEqual(width+1);
    if(width<=760)expect(b.y).toBeGreaterThanOrEqual(a.y+a.height-1);
    if(width<=680){
      const buttons=page.locator(".sidebar-toggle");
      const nav=await buttons.evaluateAll(elements=>elements.map(el=>{const r=el.getBoundingClientRect();return {left:r.left,right:r.right,top:r.top,bottom:r.bottom}}));
      expect(nav).toHaveLength(8);
      for(const box of nav){expect(box.top).toBeGreaterThanOrEqual(height-75);expect(box.bottom).toBeLessThanOrEqual(height)}
      const sorted=nav.sort((x,y)=>x.left-y.left);
      for(let i=1;i<sorted.length;i++)expect(sorted[i].left).toBeGreaterThanOrEqual(sorted[i-1].right);
    }
    if([1440,900,390].includes(width))await page.screenshot({path:testInfo.outputPath(`workspace-${width}.png`),fullPage:true});
  }
  await page.getByRole("button",{name:"Terminal and output"}).click();
  await expect(output).toBeVisible();
  const terminalTab=output.getByRole("tab",{name:/Terminal/});
  await terminalTab.focus();
  await page.keyboard.press("ArrowRight");
  await expect(output.getByRole("tab",{name:/Output/})).toHaveAttribute("aria-selected","true");
  await page.keyboard.press("ArrowLeft");
  await expect(terminalTab).toHaveAttribute("aria-selected","true");
  await settings.click();
  const dialog=page.getByRole("dialog",{name:"Settings"});
  await expect(dialog).toBeVisible();
  await dialog.getByLabel("Theme",{exact:true}).selectOption("dark");
  await expect(page.locator("html")).toHaveAttribute("data-theme","dark");
  await dialog.getByLabel("Interface size").fill("115");
  await expect(dialog.getByLabel("Interface size")).toHaveValue("115");
  await dialog.getByRole("button",{name:"Close settings"}).click();
  await expect(settings).toBeFocused();
  await page.setViewportSize({width:900,height:800});
  await page.emulateMedia({reducedMotion:"reduce"});
  await expect(page.locator(".tk-drawer")).toHaveCSS("transition-duration","0s");
  await expect(page.locator(".coordinator-slot-button").first()).toHaveCSS("color","rgb(56, 47, 64)");
  expect(await page.evaluate(()=>document.documentElement.scrollWidth)).toBeLessThanOrEqual(901);
  await page.screenshot({path:testInfo.outputPath("workspace-dark.png"),fullPage:true});
});

test("a large remembered height keeps the office resize handle in view",async({page})=>{
  await page.addInitScript(()=>localStorage.setItem("department-scene-height","1200"));
  await page.goto("/?token="+token);
  const office=page.locator(".department-column");
  const handle=office.getByRole("separator",{name:"Resize the scene height"});
  await expect(handle).toBeVisible();
  for(const height of [900,740]){
    await page.setViewportSize({width:1910,height});
    await expect(handle).toBeInViewport({ratio:1});
    expect(await office.evaluate(el=>el.scrollHeight-el.clientHeight)).toBeLessThanOrEqual(1);
  }
  const before=await handle.boundingBox();
  await handle.press("ArrowUp");
  expect((await handle.boundingBox())!.y).toBeLessThan(before!.y);
  await handle.press("Home");
  await expect(handle).toBeInViewport({ratio:1});
  expect(await page.evaluate(()=>localStorage.getItem("department-scene-height"))).toBeNull();
  await page.setViewportSize({width:1100,height:400});
  await handle.scrollIntoViewIfNeeded();
  await expect(handle).toBeInViewport();
  const team=await office.locator(".department-team").boundingBox();
  expect(team!.y).toBeGreaterThan((await handle.boundingBox())!.y);
});

test("resizing the message area moves the chat edge and resets on double click",async({page})=>{
  await page.goto("/?token="+token);
  const chat=page.locator(".chat-panel");
  const grip=chat.getByRole("separator",{name:"Resize the messages area"});
  await expect(grip).toBeVisible();
  const initial=(await chat.boundingBox())!.height;
  const box=(await grip.boundingBox())!;
  await page.mouse.move(box.x+box.width/2,box.y+box.height/2);
  await page.mouse.down();
  await page.mouse.move(box.x+box.width/2,box.y-150,{steps:5});
  await page.mouse.up();
  await expect.poll(async()=>(await chat.boundingBox())!.height).toBeLessThan(initial-100);
  const reduced=(await chat.boundingBox())!.height;
  await grip.press("ArrowDown");
  await expect.poll(async()=>(await chat.boundingBox())!.height).toBeGreaterThan(reduced+30);
  await page.screenshot({path:"evidencias/chat-resized.png"});
  await grip.dblclick();
  await expect.poll(async()=>(await chat.boundingBox())!.height).toBeCloseTo(initial,0);
});

test("a saved chat height cannot push the composer outside the workspace",async({page})=>{
  await page.addInitScript(()=>localStorage.setItem("chat-messages-height","1200"));
  for(const [width,height] of [[1920,1080],[2560,1440]]){
    await page.setViewportSize({width,height});
    await page.goto("/?token="+token);
    const chat=page.locator(".chat-panel");
    const composer=chat.locator(".composer");
    await expect(composer).toBeVisible();
    const bounds=await chat.boundingBox();
    const input=await composer.boundingBox();
    expect(bounds).not.toBeNull();
    expect(input).not.toBeNull();
    expect(bounds!.y+bounds!.height).toBeLessThanOrEqual(height+1);
    expect(input!.y+input!.height).toBeLessThanOrEqual(bounds!.y+bounds!.height+1);
    expect(await page.evaluate(()=>document.documentElement.scrollHeight)).toBeLessThanOrEqual(height+1);
  }
});
