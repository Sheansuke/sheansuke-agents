import {expect,request,test} from "@playwright/test";

// The coordinator and workers are simulated. No provider is contacted.
test("a blocker keeps its actions visible and quotes the selected question in chat",async({page,baseURL},testInfo)=>{
  const api=await request.newContext({baseURL,extraHTTPHeaders:{"X-Sheansuke-UI":"playwright-fixture-token-not-a-secret"}});
  const call=async(path:string,data:unknown,method="POST")=>{const response=await api.fetch(path,{method,data});expect(response.ok(),`${path}: ${await response.text()}`).toBeTruthy();return response.json()};
  try{
    const department=await call("/api/departments",{name:"Blocker visual review"});
    await call("/api/departments/active",{departmentId:department.id},"PUT");
    const lead=await call("/api/agents",{name:"Blocker Lead",provider:"codex",departmentId:department.id});
    const worker=await call("/api/agents",{name:"Blocker Worker",provider:"claude",departmentId:department.id});
    await call("/api/flow/setCoordinator",{departmentId:department.id,agentId:lead.id});
    await call("/api/flow/setOrder",{departmentId:department.id,stages:[[worker.id]]});
    await call("/api/flow/setCoordinatorEnabled",{departmentId:department.id,enabled:true});
    const chat=await call("/api/chat/conversations",{kind:"general",agent:null,title:"Blocker review"});
    await call("/api/flow/planMessage",{departmentId:department.id,conversationId:chat.id,text:"[sim:blocker] Update the game",references:[],mode:"simulated",language:"en"});
    await expect.poll(async()=>{const r=await api.get(`/api/departments/${department.id}/flow`);return (await r.json()).coordinator?.blockers?.length??0}).toBe(1);
    await page.route("**/*",async route=>{const url=new URL(route.request().url());if(url.origin!==new URL(baseURL!).origin)return route.abort();if(url.pathname==="/api/providers"||url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))return route.fulfill({json:[]});return route.continue()});
    await page.addInitScript(()=>localStorage.setItem("department-theme","dark"));
    await page.goto("/?token=playwright-fixture-token-not-a-secret");
    const card=page.locator("[data-coordinator-question]").first();
    await expect(card).toBeVisible();
    const answer=card.getByRole("button",{name:"Answer",exact:true});
    await card.getByText("Why it asks").click();
    await expect(answer).toBeVisible();
    expect(await answer.boundingBox()).not.toBeNull();
    await page.setViewportSize({width:420,height:900});
    await card.scrollIntoViewIfNeeded();
    await page.screenshot({path:testInfo.outputPath("blocker-dark-420.png")});
    const composer=page.locator(".composer-input textarea");
    await composer.fill("The project is in the assigned folder.");
    await answer.click();
    await expect(page.getByRole("group",{name:/Quoting Blocker Lead/})).toContainText(/folder/i);
    await expect(composer).toBeFocused();
    await expect(composer).toHaveValue("The project is in the assigned folder.");
    await page.screenshot({path:testInfo.outputPath("blocker-reply-420.png")});
  }finally{await api.dispose()}
});
