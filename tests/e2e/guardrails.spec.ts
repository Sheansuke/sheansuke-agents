import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";
import {mkdir} from "node:fs/promises";
import {join} from "node:path";
import {fileURLToPath} from "node:url";

const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const token="playwright-fixture-token-not-a-secret";
const evidence=join(fileURLToPath(new URL("../..",import.meta.url)),"evidencias","pr-30-guardrails");
let api:APIRequestContext;
let agentId="";
const agentName="Guardrail Tester";

async function capture(page:Page,name:string){await mkdir(evidence,{recursive:true});await page.screenshot({path:join(evidence,name),fullPage:true,style:".space-folders{display:none!important}"})}

type View={rules:{text:string;enabled:boolean;kind:string}[];departmentRules:{text:string}[];activeRules:number;chars:number};

async function isolateProviders(page:Page){
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if(url.origin!==origin)return route.abort();
    if(url.pathname==="/api/providers"||url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))return route.fulfill({contentType:"application/json",body:"[]"});
    return route.continue();
  });
}

test.beforeAll(async()=>{
  api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":token}});
  const agent=await (await api.post("/api/agents",{data:{name:agentName,provider:"claude",departmentId:"default"}})).json() as {id:string};
  agentId=agent.id;
});
test.afterAll(async()=>{
  await api.put("/api/departments/default/guardrails",{data:{rules:[]}}).catch(()=>{});
  if(agentId)await api.delete("/api/agents/"+encodeURIComponent(agentId)).catch(()=>{});
  await api.dispose();
});

test("the engine keeps whole lists, refuses bad rules and the outside has no way in",async()=>{
  const saved=await api.put("/api/agents/"+agentId+"/guardrails",{data:{rules:[{text:"  always use typescript ",enabled:true},{text:"always use phaser js",enabled:false}]}});
  expect(saved.ok()).toBeTruthy();
  const view=await saved.json() as View;
  expect(view.rules.map(r=>[r.text,r.enabled,r.kind])).toEqual([["always use typescript",true,"guidance"],["always use phaser js",false,"guidance"]]);
  expect(view.activeRules).toBe(1);
  const bad=await api.put("/api/agents/"+agentId+"/guardrails",{data:{rules:[{text:"two\nlines",enabled:true}]}});
  expect(bad.status()).toBe(400);expect((await bad.text()).trim()).toBe("guardrail.invalid");
  expect((await api.put("/api/agents/"+agentId+"/guardrails",{data:{rules:Array.from({length:21},(_,n)=>({text:"r"+n,enabled:true}))}})).status()).toBe(400);
  expect((await api.put("/api/agents/missing/guardrails",{data:{rules:[]}})).status()).toBe(404);
  const kept=await (await api.get("/api/agents/"+agentId+"/guardrails")).json() as View;
  expect(kept.rules.length,"a refused save leaves the list").toBe(2);
  // A request without the UI secret cannot change anything.
  const outside=await playwrightRequest.newContext({baseURL:origin});
  expect([401,403]).toContain((await outside.put("/api/agents/"+agentId+"/guardrails",{data:{rules:[]}})).status());
  await outside.dispose();
});

test("rules are listed, switched, reordered and counted in Settings > Agents",async({page})=>{
  await isolateProviders(page);
  await api.put("/api/agents/"+agentId+"/guardrails",{data:{rules:[]}});
  await api.put("/api/departments/default/guardrails",{data:{rules:[{text:"don't touch tests",enabled:true}]}});
  await page.goto("/?token="+token);
  await page.getByRole("button",{name:"Settings",exact:true}).click();
  const settings=page.getByRole("dialog",{name:"Settings"});
  await settings.getByRole("navigation",{name:"Settings"}).getByRole("button",{name:"Agents"}).click();

  const department=settings.locator("section.guardrails",{hasText:"Department guardrails"});
  await expect(department.getByRole("list",{name:"Rules"}).getByText("don't touch tests")).toBeVisible();
  await department.getByLabel("New rule").fill("don't install packages by your own");
  await department.getByRole("button",{name:"Add"}).click();
  await expect(department.getByText("don't install packages by your own")).toBeVisible();
  await expect(department.getByText(/2 active rules · \d[\d,.]* characters added to every turn/)).toBeVisible();
  await expect(department.getByText(/≈ \d+ tokens \(approximate/)).toBeVisible();
  await capture(page,"01-settings-department-guardrails.png");

  await department.getByRole("button",{name:"Move up: don't install packages by your own"}).click();
  await expect.poll(async()=>(await (await api.get("/api/departments/default/guardrails")).json() as View).rules.map(r=>r.text)).toEqual(["don't install packages by your own","don't touch tests"]);
  // The switch is saved with the whole list, so the checkbox follows the engine's answer (not the click).
  const touch=department.getByRole("checkbox",{name:"Rule active: don't touch tests"});
  await touch.click();
  await expect(department.getByText(/1 active rule · /)).toBeVisible();
  await expect(touch).not.toBeChecked();
  await touch.click();
  await expect(department.getByText(/2 active rules · /)).toBeVisible();
  await expect(touch).toBeChecked();

  // A rule that is not one clean line cannot be added.
  await department.getByLabel("New rule").fill("x".repeat(201));
  await expect(department.getByRole("button",{name:"Add"})).toBeDisabled();
  await department.getByLabel("New rule").fill("");

  // The agent's own list shows the department's rules read only.
  const card=settings.locator("li.agent-card",{hasText:agentName});
  await card.getByRole("button",{name:`Actions for ${agentName}`}).click();
  await page.getByRole("menuitem",{name:"Guardrails…"}).click();
  const mine=settings.locator("section.guardrails",{hasText:`Guardrails of ${agentName}`});
  await mine.getByLabel("New rule").fill("always use pixel art");
  await mine.getByRole("button",{name:"Add"}).click();
  await expect(mine.getByText("always use pixel art")).toBeVisible();
  await expect(mine.getByText(/3 active rules/)).toBeVisible();
  const readOnly=mine.locator(".guardrails-department");
  await expect(readOnly.getByText("don't touch tests")).toBeVisible();
  await expect(readOnly.getByRole("checkbox")).toHaveCount(0);
  await capture(page,"02-settings-agent-guardrails-inherited.png");

  await mine.getByRole("button",{name:"Edit rule: always use pixel art"}).click();
  await mine.getByLabel("Edit rule: always use pixel art").fill("always use pixel art sprites");
  await mine.getByRole("button",{name:"Save",exact:true}).click();
  await expect(mine.getByText("always use pixel art sprites")).toBeVisible();
  await mine.getByRole("button",{name:"Delete rule: always use pixel art sprites"}).click();
  await expect(mine.getByText(/No rules yet/)).toBeVisible();
  await expect(mine.getByText(/2 active rules/)).toBeVisible();
  const final=await (await api.get("/api/agents/"+agentId+"/guardrails")).json() as View;
  expect([final.rules.length,final.departmentRules.length,final.activeRules]).toEqual([0,2,2]);

  // Verify the two scene entry points as rendered: the agent's menu/panel and the department's quick settings.
  await api.put("/api/agents/"+agentId+"/guardrails",{data:{rules:[{text:"always use pixel art sprites",enabled:true}]}});
  await settings.getByRole("button",{name:"Close settings"}).click();
  await page.locator(".agent-label").filter({hasText:agentName}).click();
  const sceneMenu=page.locator(`[data-department-panel-for="${agentId}"]`);
  await expect(sceneMenu.getByRole("button",{name:"Guardrails…"})).toBeVisible();
  await capture(page,"03-scene-agent-menu.png");
  await sceneMenu.getByRole("button",{name:"Guardrails…"}).click();
  const sceneAgent=page.locator(".agent-guardrails-panel");
  await expect(sceneAgent).toContainText("always use pixel art sprites");
  await expect(sceneAgent.locator(".guardrails-department")).toContainText("don't touch tests");
  await capture(page,"04-scene-agent-guardrails.png");
  await sceneAgent.getByRole("button",{name:"Close"}).click();

  await page.locator(".department-scene .scene-config-toggle").click();
  const sceneDepartment=page.locator(".scene-config .scene-config-guardrails");
  await expect(sceneDepartment).toContainText("don't install packages by your own");
  // Capture the actual guardrails section. The folder panel contains a machine-specific path and is unrelated to this evidence.
  await sceneDepartment.scrollIntoViewIfNeeded();
  await sceneDepartment.screenshot({path:join(evidence,"05-scene-department-guardrails.png")});
});
