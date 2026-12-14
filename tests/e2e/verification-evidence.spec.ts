import {mkdtemp,readFile,rm,mkdir,writeFile} from "node:fs/promises";
import {basename,join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page} from "@playwright/test";

const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const token="playwright-fixture-token-not-a-secret";
const repo=fileURLToPath(new URL("../..",import.meta.url));
const evidence=join(repo,"evidencias");
let api:APIRequestContext;
const evidenceDepartments:string[]=[];
const evidenceAgents:string[]=[];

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
      return route.fulfill({status:503,body:"Real provider calls are disabled in evidence tests."});
    return route.continue();
  });
}

test.beforeAll(async()=>{
  api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":token}});
});
test.afterAll(async()=>{
  if(api){
    await api.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
    for(const id of evidenceAgents)await api.fetch("/api/agents/"+encodeURIComponent(id),{method:"DELETE"}).catch(()=>{});
    for(const id of evidenceDepartments)await api.fetch("/api/departments/"+encodeURIComponent(id),{method:"DELETE"}).catch(()=>{});
    await api.dispose();
  }
});
test("file explorer previews a real temporary folder and restores a trashed file",async({page})=>{
  await mkdir(evidence,{recursive:true});
  const tempRoot=await mkdtemp(join(evidence,"campaign-"));
  const folder=join(tempRoot,"Daymark Launch");await mkdir(folder);
  const sub=join(folder,"Creative Notes");await mkdir(sub);
  const file=join(sub,"launch-brief.md");await writeFile(file,"# Daymark\nA calm focus app that helps people finish one meaningful task at a time.\n","utf8");
  let assigned="";
  try{
    const added=await apiJson<{folder:{id:string}}>("/api/departments/default/folders",{method:"POST",data:{path:folder,confirmBroad:false}});
    assigned=added.folder.id;
    await noProviders(page);await page.setViewportSize({width:1200,height:900});await page.goto("/?token="+token);
    await page.getByRole("button",{name:"Open file explorer"}).click();
    const explorer=page.locator("#file-explorer");await expect(explorer).toBeVisible();
    const root=explorer.locator("button[data-row]").filter({hasText:basename(folder)}).first();await root.click();
    const child=explorer.locator("button[data-row]").filter({hasText:"Creative Notes"}).first();await expect(child).toBeVisible();await child.click();
    const note=explorer.locator("button[data-row]").filter({hasText:"launch-brief.md"}).first();await expect(note).toBeVisible();await note.click();
    await expect(explorer.locator(".fx-code")).toContainText("A calm focus app");
    await page.screenshot({path:join(evidence,"file-explorer-tree-preview.png"),fullPage:true});

    await explorer.getByRole("button",{name:"More actions for launch-brief.md"}).click();
    await page.getByRole("menuitem",{name:/Delete/}).click();
    const confirmation=page.getByRole("dialog");await expect(confirmation).toContainText("It is not deleted for good");
    await page.screenshot({path:join(evidence,"file-explorer-delete-confirmation.png"),fullPage:true});
    await confirmation.getByRole("button",{name:"Move to trash"}).click();
    await expect(explorer.locator(".fx-flash")).toContainText("was moved to the trash");
    await expect(readFile(file,"utf8")).rejects.toThrow();
    await page.getByRole("button",{name:"Undo",exact:true}).click();
    await expect.poll(async()=>readFile(file,"utf8").then(()=>true).catch(()=>false)).toBe(true);
    await expect(readFile(file,"utf8")).resolves.toBe("# Daymark\nA calm focus app that helps people finish one meaningful task at a time.\n");
    await expect(explorer.locator(".fx-flash")).toContainText("Restored.");
    await page.screenshot({path:join(evidence,"file-explorer-undo-restored.png"),fullPage:true});
  }finally{
    if(assigned)await api.fetch("/api/departments/default/folders/"+encodeURIComponent(assigned),{method:"DELETE"}).catch(()=>{});
    await rm(tempRoot,{recursive:true,force:true});
  }
});

test("agent instructions and skills stay with a reusable agent when duplicated and moved",async({page})=>{
  test.setTimeout(60000);
  const destination=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name:"Daymark Narrative Studio"}});
  const copyDestination=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name:"Daymark Campaign Lab"}});
  const agent=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Script Editor",provider:"claude",departmentId:"default"}});
  evidenceDepartments.push(destination.id,copyDestination.id);evidenceAgents.push(agent.id);
  const instructions="Role: Refine short-form video scripts.\nRule: Keep each line clear and easy to say aloud.";
  await apiJson("/api/agents/"+agent.id+"/instructions",{method:"PUT",data:{instructions}});
  await apiJson("/api/agents/"+agent.id+"/skills",{method:"POST",data:{name:"script-review",description:"Polish a short video script.",body:"1. Lead with one clear idea.\n2. Keep the call to action natural."}});
  await noProviders(page);await page.setViewportSize({width:1440,height:980});await page.goto("/?token="+token);
  await page.getByRole("button",{name:"Settings",exact:true}).click();
  const settings=page.getByRole("dialog",{name:"Settings"});await settings.getByRole("navigation",{name:"Settings"}).getByRole("button",{name:"Agents"}).click();
  await settings.getByRole("button",{name:"Actions for Script Editor"}).click();
  await settings.getByRole("menuitem",{name:"Edit instructions",exact:true}).click();
  const instructionArea=settings.getByRole("textbox",{name:/Instructions for Script Editor/});await expect(instructionArea).toHaveValue(instructions);
  await page.screenshot({path:join(evidence,"agent-instructions-configured.png"),fullPage:true});
  await settings.getByRole("button",{name:"Close",exact:true}).click();

  await settings.getByRole("button",{name:"Actions for Script Editor"}).click();
  await settings.getByRole("menuitem",{name:"Skills",exact:true}).click();
  await expect(settings.getByText("script-review",{exact:true})).toBeVisible();
  await page.screenshot({path:join(evidence,"agent-private-skill.png"),fullPage:true});
  await settings.getByRole("button",{name:"Close",exact:true}).click();

  await settings.getByRole("button",{name:"Actions for Script Editor"}).click();
  await settings.getByRole("menuitem",{name:"Duplicate in Daymark Campaign Lab"}).click();
  let agents=await apiJson<Array<{id:string;name:string;departmentId:string|null;instructions:string;provider:string;enabled:boolean;defaultModel?:string|null;defaultEffort?:string|null}>>("/api/agents");
  const copies=agents.filter(item=>item.departmentId===copyDestination.id);
  expect(copies).toHaveLength(1);expect(copies[0].instructions).toBe(instructions);
  evidenceAgents.push(copies[0].id);
  await apiJson("/api/agents/"+encodeURIComponent(copies[0].id),{method:"PUT",data:{name:"Storyboard Reviewer",enabled:copies[0].enabled,defaultModel:copies[0].defaultModel??null,defaultEffort:copies[0].defaultEffort??null}});
  const copySkills=await apiJson<{skills:Array<{name:string}>}>("/api/agents/"+copies[0].id+"/skills");
  expect(copySkills.skills.map(item=>item.name)).toContain("script-review");

  await settings.getByRole("button",{name:"Actions for Script Editor"}).click();
  await settings.getByRole("menuitem",{name:"Move to Daymark Narrative Studio"}).click();
  await expect.poll(async()=>{
    agents=await apiJson<Array<{id:string;name:string;departmentId:string|null;instructions:string;provider:string;enabled:boolean;defaultModel?:string|null;defaultEffort?:string|null}>>("/api/agents");
    return agents.find(item=>item.id===agent.id)?.departmentId;
  }).toBe(destination.id);

  // Show the same reusable agent in its destination department, then show the
  // scene controls for sending it to the lobby and bringing it back.
  await page.getByRole("button",{name:"Close settings"}).click();
  await page.reload(); // Refresh the UI roster after renaming the independent copy through the fixture API.
  await page.getByRole("button",{name:/Switch department/}).click();
  await page.getByRole("menuitemradio",{name:"Daymark Narrative Studio 1 agent",exact:true}).click();
  await expect.poll(async()=>apiJson<{departmentId:string}>("/api/departments/active").then(item=>item.departmentId)).toBe(destination.id);
  await expect(page.locator(".agent-label").filter({hasText:"Script Editor"})).toBeVisible();
  await page.screenshot({path:join(evidence,"office-agent-moved-department.png"),fullPage:true});

  await page.locator(".department-team-control > button").click();
  const team=page.getByRole("dialog",{name:/Agents of Daymark Narrative Studio/});
  await expect(team.getByRole("heading",{name:"In this department"})).toBeVisible();
  await expect(team).toContainText("Script Editor");
  await expect(team).toContainText("Storyboard Reviewer");
  await page.screenshot({path:join(evidence,"office-team-roster.png"),fullPage:true});
  await team.getByRole("button",{name:"Send to lobby: Script Editor"}).click();
  await expect(team.getByRole("region",{name:"In the lobby"}).getByRole("button",{name:"Bring here: Script Editor"})).toBeVisible();
  await page.screenshot({path:join(evidence,"office-agent-in-lobby.png"),fullPage:true});
  await team.getByRole("region",{name:"In the lobby"}).getByRole("button",{name:"Bring here: Script Editor"}).click();
  await expect(team.getByRole("button",{name:"Send to lobby: Script Editor"})).toBeVisible();
  await page.screenshot({path:join(evidence,"office-agent-returned-to-team.png"),fullPage:true});
});

test("Spanish and dark theme are applied across the settings interface",async({page})=>{
  await page.addInitScript(()=>{localStorage.setItem("department-language","es");localStorage.setItem("department-theme","dark")});
  await noProviders(page);await page.setViewportSize({width:1200,height:900});await page.goto("/?token="+token);
  await expect(page.locator("html")).toHaveAttribute("lang","es");
  await expect(page.locator("html")).toHaveAttribute("data-theme","dark");
  await page.getByRole("button",{name:"Configuración",exact:true}).click();
  const settings=page.getByRole("dialog",{name:"Configuración"});
  await expect(settings.getByText("Idioma",{exact:true})).toBeVisible();
  await expect(settings.getByLabel("Tema",{exact:true})).toHaveValue("dark");
  await expect(settings.getByRole("option",{name:"Oscuro"})).toHaveCount(1);
  await page.screenshot({path:join(evidence,"settings-spanish-dark.png"),fullPage:true});
});
