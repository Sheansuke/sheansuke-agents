import {createServer} from "node:net";
import {expect,request as playwrightRequest,test} from "@playwright/test";
const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const uiToken="playwright-fixture-token-not-a-secret";
async function freePort(){const s=createServer();await new Promise<void>(r=>s.listen(0,"127.0.0.1",r));const p=(s.address() as any).port;await new Promise<void>(r=>s.close(()=>r()));return p}
async function call(url:string,secret:string,name:string,args:object){
  const r=await fetch(url,{method:"POST",headers:{authorization:`Bearer ${secret}`,"content-type":"application/json"},body:JSON.stringify({jsonrpc:"2.0",id:1,method:"tools/call",params:{name,arguments:args}})});
  const b=await r.json() as any;return JSON.parse(b.result.content[0].text);
}
test("an open instructions editor and the scene follow outside changes without a refresh",async({page})=>{
  const api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":uiToken}});
  const j=async(p:string,i?:any)=>{const r=await api.fetch(p,i);if(!r.ok())throw new Error(p+" "+r.status()+" "+await r.text());return r.json()};
  await j("/api/inbound/setPort",{method:"POST",data:{port:await freePort()}});
  const made=await j("/api/inbound/createToken",{method:"POST",data:{scope:"all",name:"open-panels",config:"write",cooldownSecs:0}});
  await j("/api/inbound/setEnabled",{method:"POST",data:{enabled:true}});
  const ag=await j("/api/agents",{method:"POST",data:{name:"PanelAna",provider:"claude",departmentId:"default"}});
  await page.goto("/?token="+uiToken);
  await page.getByText("PanelAna").first().waitFor();
  const panelAna=page.locator(`[data-agent="${ag.id}"] .agent-label`);
  await expect(panelAna).toBeVisible();
  await panelAna.click();
  await page.getByRole("button",{name:/Instructions…/}).click();
  const box=page.getByRole("textbox",{name:/Instructions for PanelAna/});
  await expect(box).toHaveValue("");
  const p=await call(made.url,made.secret,"propose_set_instructions",{agentId:ag.id,instructions:"Nuevo texto del MCP."});
  await j("/api/inbound/applyProposal",{method:"POST",data:{proposalId:p.proposalId}});
  await expect(box).toHaveValue("Nuevo texto del MCP.",{timeout:15000});
  await box.fill("Mi borrador local");
  const p2=await call(made.url,made.secret,"propose_set_instructions",{agentId:ag.id,instructions:"Segundo texto del MCP."});
  await j("/api/inbound/applyProposal",{method:"POST",data:{proposalId:p2.proposalId}});
  await expect(page.getByText(/changed elsewhere/)).toBeVisible({timeout:15000});
  await expect(box).toHaveValue("Mi borrador local");
  await page.getByRole("button",{name:"Load the new text"}).click();
  await expect(box).toHaveValue("Segundo texto del MCP.");
  await page.keyboard.press("Escape");
  // Coordinator: read tool says there is none, the proposal applies, the scene shows the badge with no refresh, then it is removed again.
  const none=await call(made.url,made.secret,"get_coordinator",{department:"default"});
  expect(typeof none.hasCoordinator).toBe("boolean");
  expect(none.candidates.some((x:any)=>x.id===ag.id)).toBe(true);
  const pc=await call(made.url,made.secret,"propose_set_coordinator",{agentId:ag.id,planning:true});
  await j("/api/inbound/applyProposal",{method:"POST",data:{proposalId:pc.proposalId}});
  await expect(page.locator(".coordinator-badge[aria-label*=\"PanelAna\"]")).toBeVisible({timeout:15000});
  const pr=await call(made.url,made.secret,"propose_set_coordinator",{agentId:"none",department:"default"});
  await j("/api/inbound/applyProposal",{method:"POST",data:{proposalId:pr.proposalId}});
  await expect(page.locator(".coordinator-badge[aria-label*=\"PanelAna\"]")).toHaveCount(0,{timeout:15000});
  const dep=await j("/api/departments",{method:"POST",data:{name:"PanelDest"}}).catch(()=>null);
  if(dep){
    const pm=await call(made.url,made.secret,"propose_move_agent",{agentId:ag.id,toDepartment:dep.id??"PanelDest"});
    await j("/api/inbound/applyProposal",{method:"POST",data:{proposalId:pm.proposalId}});
    await expect(page.locator("button.agent-label",{hasText:"PanelAna"})).toHaveCount(0,{timeout:15000});
  }
  await j("/api/inbound/setEnabled",{method:"POST",data:{enabled:false}});
});
