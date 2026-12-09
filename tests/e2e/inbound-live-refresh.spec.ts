import {createServer} from "node:net";
import {expect,request as playwrightRequest,test,type APIRequestContext} from "@playwright/test";

const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const uiToken="playwright-fixture-token-not-a-secret";
let api:APIRequestContext;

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

test("what an outside tool creates or what the user applies shows up without refreshing the page",async({page})=>{
  api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":uiToken}});
  await apiJson("/api/providers",{method:"PUT",data:{id:"claude",enabled:true}}).catch(()=>{});
  await apiJson("/api/inbound/setPort",{method:"POST",data:{port:await freePort()}});
  const made=await apiJson<{token:{id:string};secret:string;url:string}>("/api/inbound/createToken",{method:"POST",data:{scope:"all",name:"live-refresh",config:"write",cooldownSecs:0}});
  await apiJson("/api/inbound/setEnabled",{method:"POST",data:{enabled:true}});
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
  await apiJson("/api/inbound/applyProposal",{method:"POST",data:{proposalId:id}});
  const agents=await apiJson<{id:string;instructions:string}[]>("/api/agents");
  expect(agents.find(a=>a.id===agentId)?.instructions).toBe("Responde siempre corto.");
  // Any other change reaches the open page too: an agent made through the normal API (as another window would).
  await apiJson("/api/agents",{method:"POST",data:{name:"Agente de otra ventana",provider:"claude",departmentId:"default"}});
  await expect(page.getByText("Agente de otra ventana").first()).toBeVisible({timeout:15_000});
  await page.screenshot({path:"/tmp/live-refresh.png"});
});
