import {createServer} from "node:net";
import {expect,request as playwrightRequest,test,type APIRequestContext} from "@playwright/test";

const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const uiToken="playwright-fixture-token-not-a-secret";
let api:APIRequestContext;
let activeTokenId="";

async function apiJson<T>(path:string,init?:Parameters<APIRequestContext["fetch"]>[1]):Promise<T>{
  const response=await api.fetch(path,init);
  if(!response.ok())throw new Error(`E2E setup failed (${response.status()}): ${path} ${await response.text()}`);
  return response.json() as Promise<T>;
}
async function freePort():Promise<number>{
  const server=createServer();
  await new Promise<void>((resolve,reject)=>{server.once("error",reject);server.listen(0,"127.0.0.1",resolve)});
  const address=server.address();
  if(!address||typeof address==="string")throw new Error("no port");
  await new Promise<void>(resolve=>server.close(()=>resolve()));
  return address.port;
}
async function call(url:string,secret:string,name:string,args:object){
  const response=await fetch(url,{method:"POST",headers:{authorization:`Bearer ${secret}`,"content-type":"application/json"},body:JSON.stringify({jsonrpc:"2.0",id:1,method:"tools/call",params:{name,arguments:args}})});
  const body=await response.json() as {result:{content:{text:string}[];isError:boolean}};
  return {error:body.result.isError,text:body.result.content[0].text};
}

// Runs last (the file name starts with z): it leaves extra agents and a department in the shared test server.
test("what an outside tool creates or what the user applies shows up without refreshing the page",async({page})=>{
  api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":uiToken}});
  await apiJson("/api/providers",{method:"PUT",data:{id:"claude",enabled:true}}).catch(()=>{});
  await apiJson("/api/inbound/setPort",{method:"POST",data:{port:await freePort()}});
  const made=await apiJson<{token:{id:string};secret:string;url:string}>("/api/inbound/createToken",{method:"POST",data:{scope:"all",name:"live-refresh",config:"write",cooldownSecs:0}});
  activeTokenId=made.token.id;
  await apiJson("/api/inbound/setEnabled",{method:"POST",data:{enabled:true}});
  // Desktop notifications switched on, with the browser's API replaced by a recorder.
  await page.addInitScript(()=>{
    localStorage.setItem("department-notifications",JSON.stringify({enabled:true,events:{reply:true,flowDone:true,flowFailed:true,approval:true},excerpt:true,tab:false}));
    const sent:string[]=[];(window as any).__sent=sent;
    class FakeNotification{static permission="granted";static requestPermission=async()=>"granted";onshow:any;onerror:any;onclick:any;constructor(title:string,options?:NotificationOptions){(window as any).__icon=options?.icon;sent.push(title+" | "+(options?.body??""))}close(){}}
    (window as any).Notification=FakeNotification;
  });
  await page.goto("/?token="+uiToken);
  await expect(page.locator("body")).toBeVisible();
  // Creates a department and an agent through the MCP while the page stays open.
  const dep=await call(made.url,made.secret,"create_department",{name:"Creado por MCP"});
  expect(dep.error,dep.text).toBe(false);
  const agent=await call(made.url,made.secret,"create_agent",{department:"default",name:"Agente remoto",provider:"claude"});
  expect(agent.error,agent.text).toBe(false);
  const agentId=JSON.parse(agent.text).agentId as string;
  await expect(page.getByText("Agente remoto").first()).toBeVisible({timeout:15_000});
  // A proposal the user applies in the UI (through the engine) shows its new instructions in the agent list.
  const proposal=await call(made.url,made.secret,"propose_set_instructions",{agentId,instructions:"Responde siempre corto."});
  expect(proposal.error,proposal.text).toBe(false);
  const id=JSON.parse(proposal.text).proposalId as string;
  // A change waiting for the user's Apply raises a desktop notification, even though the app is in focus (the Tasks drawer is closed).
  await expect.poll(()=>page.evaluate(()=>((window as any).__sent as string[]).filter(m=>/Changes waiting for your approval/.test(m)).length),{timeout:15_000}).toBe(1);
  expect(await page.evaluate(()=>(window as any).__icon)).toMatch(/^data:image\/png/);
  expect(await page.evaluate(()=>(window as any).__sent[(window as any).__sent.length-1])).toContain("live-refresh");
  await page.getByRole("button",{name:"Open the department's tasks"}).click();
  const tasks=page.getByRole("complementary",{name:"Tasks"});
  await expect(tasks.getByRole("heading",{name:"Proposed changes"})).toHaveCount(0);
  await tasks.getByRole("button",{name:/^Proposed changes/}).click();
  await expect(tasks.getByRole("heading",{name:"Proposed changes"})).toBeVisible();
  await expect(tasks).toContainText("Responde siempre corto.");
  await page.waitForTimeout(400);
  await tasks.screenshot({path:"evidencias/mcp-notification-task-status.png"});
  const viewport=page.viewportSize()!;
  await page.setViewportSize({width:420,height:800});
  await page.locator("html").evaluate(el=>el.setAttribute("data-theme","dark"));
  await expect(tasks.getByRole("button",{name:/^Proposed changes/})).toHaveAttribute("aria-pressed","true");
  expect(await tasks.evaluate(el=>el.scrollWidth-el.clientWidth)).toBeLessThanOrEqual(1);
  await page.screenshot({animations:"disabled",path:"evidencias/mcp-proposals-dark-420.png"});
  await page.setViewportSize(viewport);
  await apiJson("/api/inbound/applyProposal",{method:"POST",data:{proposalId:id}});
  const agents=await apiJson<{id:string;instructions:string}[]>("/api/agents");
  expect(agents.find(a=>a.id===agentId)?.instructions).toBe("Responde siempre corto.");
  // Any other change reaches the open page too: an agent made through the normal API (as another window would).
  await apiJson("/api/agents",{method:"POST",data:{name:"Agente de otra ventana",provider:"claude",departmentId:"default"}});
  await expect(page.getByText("Agente de otra ventana").first()).toBeVisible({timeout:15_000});
});

test.afterEach(async()=>{
  if(api){
    await api.fetch("/api/inbound/setEnabled",{method:"POST",data:{enabled:false}}).catch(()=>{});
    if(activeTokenId)await api.fetch("/api/inbound/revokeToken",{method:"POST",data:{tokenId:activeTokenId}}).catch(()=>{});
    await api.dispose();
  }
  activeTokenId="";
});
