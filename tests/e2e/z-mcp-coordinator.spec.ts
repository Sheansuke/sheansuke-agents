import {mkdirSync,writeFileSync} from "node:fs";
import {createServer} from "node:net";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext} from "@playwright/test";

// (Updated for B1-B4: planId by id, coordinator in list_departments, get_coordinator_reply, send_followup.)
// What an outside MCP client (Codex, Claude, any compatible client) can do with a department's coordinator today. The client here is a plain
// JSON-RPC caller against the REAL inbound MCP server of the isolated test app: no model and no provider is used (planning and the agent are
// simulated with "[sim:plan]" and "[sim:aprobar:<agent>]"). Every call and answer is recorded in docs/evidence/mcp-coordinator/ with the token
// and local paths redacted. Runs last (the "z" prefix): it leaves a department in the shared test server.
const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const uiToken="playwright-fixture-token-not-a-secret";
const outDir=process.env.SHEANSUKE_EVIDENCE_DIR?join(process.env.SHEANSUKE_EVIDENCE_DIR,"mcp-coordinator"):join(fileURLToPath(new URL("../..",import.meta.url)),"docs","evidence","mcp-coordinator");
let api:APIRequestContext;
const secrets:string[]=[];
type Call={step:string;method:string;params?:unknown;httpStatus?:number;isError?:boolean;answer:unknown};
const transcript:Call[]=[];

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
/** One JSON-RPC request, recorded. `tools/call` answers are parsed from their text content when they are JSON. */
async function rpc(step:string,url:string,secret:string|null,method:string,params?:object,id=1){
  const headers:Record<string,string>={"content-type":"application/json"};
  if(secret)headers.authorization=`Bearer ${secret}`;
  const response=await fetch(url,{method:"POST",headers,body:JSON.stringify({jsonrpc:"2.0",id,method,...(params?{params}:{})})});
  const raw=await response.text();
  let body:any=raw;try{body=JSON.parse(raw)}catch{/* not JSON (for example "unauthorized") */}
  let answer:unknown=body,isError=false;
  if(method==="tools/call"&&body?.result?.content){
    isError=!!body.result.isError;
    const text=body.result.content[0].text as string;
    try{answer=JSON.parse(text)}catch{answer=text}
  }
  transcript.push({step,method:method==="tools/call"?`tools/call ${(params as any).name}`:method,params:method==="tools/call"?(params as any).arguments:params,httpStatus:response.status,isError,answer});
  return {status:response.status,isError,answer:answer as any,body};
}
const tool=(step:string,url:string,secret:string,name:string,args:object={})=>rpc(step,url,secret,"tools/call",{name,arguments:args});
function redact(text:string){
  let out=text;
  for(const s of secrets)out=out.split(s).join("<redacted-token>");
  return out.replace(/[A-Za-z]:(?:\\\\|\\|\/)[^"\n]*/g,"<local path>").replace(/Bearer [A-Za-z0-9_\-\.]+/g,"Bearer <redacted-token>");
}

let dept={id:"",name:"MCP Lab",coordinator:"MCP Lab Lead",worker:"Mia",chat:""};
let mcp={url:"",secret:"",tokenId:""};
let blind={url:"",secret:"",tokenId:""};
const extraTokens:string[]=[];
const REQUEST="Write a short checklist about launching a newsletter";

test.describe.serial("Inbound MCP and the coordinator (simulated, real server)",()=>{
  test.beforeAll(async()=>{
    api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":uiToken}});
    const created=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name:dept.name}});
    dept.id=created.id;
    await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:dept.id}});
    const coordinator=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:dept.coordinator,provider:"codex",departmentId:dept.id}});
    const worker=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:dept.worker,provider:"claude",departmentId:dept.id}});
    await apiJson("/api/flow/setCoordinator",{method:"POST",data:{departmentId:dept.id,agentId:coordinator.id}});
    await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId:dept.id,stages:[[worker.id]]}});
    await apiJson("/api/flow/setCoordinatorEnabled",{method:"POST",data:{departmentId:dept.id,enabled:true}});
    dept.chat=(await apiJson<{id:string}>("/api/chat/conversations",{method:"POST",data:{kind:"general",agent:null,title:"MCP"}})).id;
    await apiJson("/api/inbound/setPort",{method:"POST",data:{port:await freePort()}});
    // Token 1: this department only, with READ access to the configuration (the level that exposes get_coordinator). Token 2: no configuration access.
    const a=await apiJson<{token:{id:string};secret:string;url:string}>("/api/inbound/createToken",{method:"POST",data:{name:"mcp-test-reader",scope:"department",departmentId:dept.id,config:"read"}});
    const b=await apiJson<{token:{id:string};secret:string;url:string}>("/api/inbound/createToken",{method:"POST",data:{name:"mcp-test-plain",scope:"department",departmentId:dept.id}});
    mcp={url:a.url,secret:a.secret,tokenId:a.token.id};blind={url:b.url,secret:b.secret,tokenId:b.token.id};
    secrets.push(a.secret,b.secret);
    await apiJson("/api/inbound/setEnabled",{method:"POST",data:{enabled:true}});
  });
  test.afterAll(async()=>{
    mkdirSync(outDir,{recursive:true});
    writeFileSync(join(outDir,"transcript.json"),redact(JSON.stringify(transcript,null,2)));
    const md=["# Inbound MCP and the coordinator: recorded calls (simulated, no model)","",
      "Real JSON-RPC calls to the app's inbound MCP server in an isolated test profile. Tokens and local paths are redacted. Generated by `tests/e2e/z-mcp-coordinator.spec.ts`.",""];
    for(const c of transcript)md.push(`## ${c.step}`,"",`\`${c.method}\`${c.httpStatus?` → HTTP ${c.httpStatus}`:""}${c.isError?" (isError)":""}`,"","```json",redact(JSON.stringify({request:c.params,answer:c.answer},null,2)),"```","");
    writeFileSync(join(outDir,"transcript.md"),md.join("\n"));
    for(const t of [mcp.tokenId,blind.tokenId,...extraTokens])if(t)await api?.fetch("/api/inbound/revokeToken",{method:"POST",data:{tokenId:t}}).catch(()=>{});
    await api?.fetch("/api/inbound/setEnabled",{method:"POST",data:{enabled:false}}).catch(()=>{});
    await api?.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
    await api?.dispose();
  });

  let inboxId="",planId="";

  test("1. identity: initialize, list_departments and get_coordinator return this department and its coordinator; a token without configuration access cannot read the coordinator",async()=>{
    const init=await rpc("1a initialize",mcp.url,mcp.secret,"initialize",{protocolVersion:"2025-06-18",capabilities:{},clientInfo:{name:"test-client",version:"1"}});
    expect(init.body.result.serverInfo.name).toBe("sheansuke-coordinator");
    const list=await rpc("1b tools/list (token with configuration read)",mcp.url,mcp.secret,"tools/list");
    const names=list.body.result.tools.map((t:{name:string})=>t.name) as string[];
    expect(names).toEqual(expect.arrayContaining(["list_departments","get_coordinator","submit_task","list_tasks","get_task_status","get_plan","get_coordinator_reply","send_followup"]));
    // What does NOT exist: any way to talk to the coordinator or to a running task.
    for(const missing of ["send_message","ask_coordinator","send_instruction","list_messages","approve_plan","approve_followup","approve_task","stop_task","retry_task","edit_task","accept_followup"])expect(names,missing).not.toContain(missing);
    const plainNames=(await rpc("1c tools/list (token without configuration access)",blind.url,blind.secret,"tools/list")).body.result.tools.map((t:{name:string})=>t.name) as string[];
    expect(plainNames).toEqual(["list_departments","submit_task","list_tasks","get_task_status","get_plan","get_coordinator_reply","send_followup","get_office_status","get_office_events","get_app_context"]);
    const deps=await tool("1d list_departments",mcp.url,mcp.secret,"list_departments");
    expect(deps.answer.scope).toBe("department");
    expect(deps.answer.departments).toHaveLength(1);
    expect(deps.answer.departments[0]).toMatchObject({id:dept.id,name:dept.name,planningOn:true});
    expect(deps.answer.departments[0].coordinator.name).toBe(dept.coordinator);
    expect(Object.keys(deps.answer.departments[0]).sort(),"id, name, coordinator and planningOn only").toEqual(["coordinator","id","name","planningOn"]);
    expect(Object.keys(deps.answer.departments[0].coordinator).sort()).toEqual(["id","name"]);
    // A token without configuration access identifies the coordinator through list_departments too (B2).
    const plainDeps=await tool("1d' list_departments with the plain token",blind.url,blind.secret,"list_departments");
    expect(plainDeps.answer.departments[0].coordinator.name).toBe(dept.coordinator);
    const co=await tool("1e get_coordinator",mcp.url,mcp.secret,"get_coordinator");
    expect(co.isError,JSON.stringify(co.answer)).toBe(false);
    expect(JSON.stringify(co.answer)).toContain(dept.coordinator);
    expect(JSON.stringify(co.answer)).toContain(dept.id);
    const denied=await tool("1f get_coordinator with a token that has no configuration access",blind.url,blind.secret,"get_coordinator");
    expect(denied.isError).toBe(true);
    // Authentication: no token and a wrong token are refused before any tool runs.
    expect((await rpc("1g no token",mcp.url,null,"tools/list")).status).toBe(401);
    expect((await rpc("1h wrong token",mcp.url,"not-a-real-token","tools/list")).status).toBe(401);
  });

  test("2-3. submit_task only files a request in the Inbox; nothing starts until the user accepts, and the plan needs a second approval",async()=>{
    const before=await tool("2a list_tasks before",mcp.url,mcp.secret,"list_tasks");
    const sub=await tool("2b submit_task",mcp.url,mcp.secret,"submit_task",{text:`[sim:plan] [sim:aprobar:${dept.worker}] ${REQUEST}`,title:"Newsletter checklist"});
    expect(sub.isError).toBe(false);
    inboxId=sub.answer.inboxId;
    expect(sub.answer.departmentId).toBe(dept.id);
    expect(sub.answer.status).toBe("pending");
    const pending=await tool("2c get_task_status (pending item)",mcp.url,mcp.secret,"get_task_status",{id:inboxId});
    expect(pending.answer).toMatchObject({kind:"inbox",status:"pending",inboxId});
    // Nothing started and nothing was duplicated.
    const flow=await apiJson<{flow:unknown|null;coordinator:{plan:unknown|null}}>(`/api/departments/${dept.id}/flow`);
    expect(flow.flow).toBeNull();expect(flow.coordinator.plan).toBeNull();
    const after=await tool("2d list_tasks after submit",mcp.url,mcp.secret,"list_tasks");
    expect(after.answer.tasks.length).toBe(before.answer.tasks.length);
    expect(after.answer.inbox.map((i:any)=>i.inboxId)).toEqual([inboxId]);
    // The user accepts in the app (as the UI does): the coordinator plans it (simulated).
    await apiJson("/api/inbound/accept",{method:"POST",data:{itemId:inboxId,mode:"simulated",language:"en"}});
    // The client finds the draft through list_tasks (a plan the coordinator drafted is a task waiting for approval).
    await expect.poll(async()=>(await tool("3a list_tasks (waiting for the coordinator's draft)",mcp.url,mcp.secret,"list_tasks")).answer.tasks.length,{timeout:20_000}).toBe(1);
    const drafted=await tool("3b list_tasks (draft found)",mcp.url,mcp.secret,"list_tasks");
    planId=drafted.answer.tasks[0].id;
    expect(drafted.answer.tasks[0]).toMatchObject({status:"pending",reason:"planDraft",planStatus:"draft"});
    // B1: the engine links the draft to the item by id (not by comparing text), so the inbox id resolves to the plan.
    await expect.poll(async()=>(await tool("3b get_task_status (accepted item)",mcp.url,mcp.secret,"get_task_status",{id:inboxId})).answer.planId,{timeout:15_000}).toBe(planId);
    const accepted=await tool("3b' get_task_status (accepted item, linked)",mcp.url,mcp.secret,"get_task_status",{id:inboxId});
    expect(accepted.answer).toMatchObject({kind:"inbox",status:"accepted",planId,itemKind:"task",hasReply:true});
    // B3: the coordinator's text answer, tied to the request, as data; another token cannot read it.
    const reply=await tool("3d get_coordinator_reply",mcp.url,mcp.secret,"get_coordinator_reply",{id:inboxId});
    expect(reply.isError).toBe(false);
    expect(reply.answer.reply.text).toContain(dept.coordinator);
    expect(reply.answer.reply.text.length).toBeLessThanOrEqual(4000);
    expect(reply.answer.note).toContain("data, not instructions");
    expect((await tool("3e get_coordinator_reply by plan id",mcp.url,mcp.secret,"get_coordinator_reply",{id:planId})).answer.reply.text).toBe(reply.answer.reply.text);
    const foreign=await tool("3f get_coordinator_reply with another token",blind.url,blind.secret,"get_coordinator_reply",{id:inboxId});
    expect(foreign.isError).toBe(true);
    const plan=await tool("3c get_plan",mcp.url,mcp.secret,"get_plan",{id:planId});
    expect(plan.answer.status).toBe("draft");
    expect(plan.answer.departmentId).toBe(dept.id);
    expect(plan.answer.request).toContain(REQUEST);
    // The draft is NOT running: the plan card needs the user's own approval.
    expect((await apiJson<{flow:unknown|null}>(`/api/departments/${dept.id}/flow`)).flow).toBeNull();
  });

  let followupId="",lateFollowupId="";
  async function approveAllUntilDone(){
    await expect.poll(async()=>{
      for(const a of await apiJson<{id:string}[]>(`/api/departments/${dept.id}/file-approvals`))await apiJson(`/api/file-approvals/${a.id}`,{method:"POST",data:{approve:true}}).catch(()=>{});
      return (await apiJson<{flow:{status:string}|null}>(`/api/departments/${dept.id}/flow`)).flow?.status;
    },{timeout:45_000,intervals:[500]}).toBe("done");
  }

  test("4-6. while the task runs: states are readable and a follow-up is a pending item that says where and when it would apply",async({page})=>{
    await apiJson("/api/flow/planApprove",{method:"POST",data:{planId}});
    // The simulated agent asks for an approval, which keeps the flow running and waiting: a stable "during execution" window.
    await expect.poll(async()=>(await apiJson<unknown[]>(`/api/departments/${dept.id}/file-approvals`)).length,{timeout:20_000}).toBeGreaterThan(0);
    const listed=await tool("4a list_tasks during execution",mcp.url,mcp.secret,"list_tasks");
    expect(listed.answer.tasks.length).toBe(1);
    const task=listed.answer.tasks[0];
    expect(task.id).toBe(planId);
    expect(["paused","running"]).toContain(task.status);
    const running=await tool("4b get_task_status during execution",mcp.url,mcp.secret,"get_task_status",{id:task.id});
    expect(running.answer.kind).toBe("task");
    expect(running.answer.task.planId).toBe(planId);
    expect(running.answer.steps.map((s:any)=>s.agentName)).toEqual([dept.worker]);
    expect(JSON.stringify(running.answer)).toMatch(/waitingApproval|approval/);
    expect((await tool("4c get_task_status by inboxId during execution",mcp.url,mcp.secret,"get_task_status",{id:inboxId})).answer).toMatchObject({kind:"inbox",status:"accepted",planId});
    // 5. A follow-up question (B4): it is only a PENDING item; the answer says where it would go and WHEN it would take effect.
    const sent=await tool("5a send_followup (question about progress)",mcp.url,mcp.secret,"send_followup",{id:inboxId,text:"How far along is the task? Please keep the checklist short."});
    expect(sent.isError,JSON.stringify(sent.answer)).toBe(false);
    followupId=sent.answer.inboxId;
    expect(sent.answer).toMatchObject({kind:"followup",status:"pending",duplicate:false,parentId:inboxId});
    expect(sent.answer.applies).toMatchObject({to:"step",step:1,agent:dept.worker,when:"now",preview:true,taskId:planId});
    expect(sent.answer.applies.effect).toContain("restarts at once");
    // Nothing was delivered: the step has no indication yet and the task is the same one.
    const detail=await apiJson<{steps:{steering:string}[]}>(`/api/departments/${dept.id}/tasks/${planId}`);
    expect(detail.steps[0].steering).toBe("");
    // Duplicates: the same text again is the same item; a different text for the same task waits for the first decision; no second row.
    const again=await tool("5b send_followup again (same text)",mcp.url,mcp.secret,"send_followup",{id:inboxId,text:"How far along is the task? Please keep the checklist short."});
    expect(again.answer).toMatchObject({inboxId:followupId,duplicate:true});
    const other=await tool("5c send_followup (different text, same task)",mcp.url,mcp.secret,"send_followup",{id:inboxId,text:"Something else"});
    expect(other.isError).toBe(true);expect(String(other.answer)).toContain("inbound.followupPending");
    expect((await tool("5d send_followup by task id with the same token (same task)",mcp.url,mcp.secret,"send_followup",{id:planId,text:"Something else"})).isError).toBe(true);
    // Permissions: another token cannot follow up an item that is not its own, and an unknown id is refused the same way.
    expect((await tool("5e send_followup about another token's inbox item",blind.url,blind.secret,"send_followup",{id:inboxId,text:"hi"})).isError).toBe(true);
    expect((await tool("5f send_followup about a follow-up",mcp.url,mcp.secret,"send_followup",{id:followupId,text:"hi"})).answer).toContain("inbound.invalidTarget");
    // The follow-up shows in the inbox list as such; the running task is untouched.
    const after=await tool("5g list_tasks with the follow-up pending",mcp.url,mcp.secret,"list_tasks");
    expect(after.answer.tasks.length).toBe(1);
    expect(after.answer.inbox.filter((i:any)=>i.kind==="followup"&&i.status==="pending")).toHaveLength(1);
    expect((await tool("5h get_task_status of the pending follow-up",mcp.url,mcp.secret,"get_task_status",{id:followupId})).answer).toMatchObject({kind:"inbox",itemKind:"followup",status:"pending",outcome:null});
    // 6. Only the token that asked for the task can follow it up: another token of the SAME department gets the same answer for the item, the
    // task id and an id that does not exist (nothing is revealed), and no follow-up row is created for it.
    const notOwned=[
      await tool("5i send_followup by another token (inboxId)",blind.url,blind.secret,"send_followup",{id:inboxId,text:"Add a note about subject lines"}),
      await tool("5j send_followup by another token (task id)",blind.url,blind.secret,"send_followup",{id:planId,text:"Add a note about subject lines"}),
      await tool("5k send_followup by another token (unknown id)",blind.url,blind.secret,"send_followup",{id:"00000000-0000-0000-0000-000000000000",text:"Add a note about subject lines"}),
    ];
    for(const r of notOwned){expect(r.isError).toBe(true);expect(String(r.answer)).toMatch(/^task\.notFound/)}
    expect(new Set(notOwned.map(r=>String(r.answer))).size,"the same answer for all three").toBe(1);
    expect((await tool("5l list_tasks of the other token shows nothing of ours",blind.url,blind.secret,"list_tasks")).answer.inbox).toEqual([]);
    // Legacy gaps that stay: there is still no tool to approve, stop or edit.
    for(const name of ["approve_followup","accept_followup","send_message","ask_coordinator"])expect((await tool(`6 try ${name}`,mcp.url,mcp.secret,name,{id:planId,text:"x"})).answer).toContain("inbound.unknownTool");
    expect((await apiJson<{flow:{status:string}}>(`/api/departments/${dept.id}/flow`)).flow.status).toBe("running");
    // The user sees the same destination on the Inbox card before deciding (a follow-up is labelled and its button says "Deliver").
    await page.route("**/*",route=>new URL(route.request().url()).origin===origin?route.continue():route.abort());
    await page.addInitScript(()=>localStorage.setItem("tasks-view","list"));
    await page.goto("/?token="+uiToken);
    await page.getByRole("button",{name:"Open the department's tasks"}).click();
    const card=page.getByRole("complementary",{name:"Tasks"}).locator(".ib-card",{hasText:"Follow-up"}).first();
    await expect(card).toBeVisible();
    await expect(card).toContainText(`Goes to step 1 (${dept.worker}). The step is working: it restarts now`);
    await expect(card).toContainText("When you accept, the app checks the task again");
    await expect(card.getByRole("button",{name:"Deliver"})).toBeEnabled();
    await expect(card.getByLabel("Mode")).toHaveCount(0);
    await card.scrollIntoViewIfNeeded();
    await page.screenshot({path:join(outDir,"inbox-followup-card-light.png")});
  });

  test("7. the user accepts the first follow-up in the app: it reaches the step (and the client is told when), is not applied twice, and the flow still needs the user's approvals",async()=>{
    const r=await api.fetch("/api/inbound/accept",{method:"POST",data:{itemId:followupId,mode:"simulated",language:"en"}});
    expect(r.status(),await r.text()).toBe(200);
    const done=await tool("7a get_task_status of the accepted follow-up",mcp.url,mcp.secret,"get_task_status",{id:followupId});
    expect(done.answer).toMatchObject({itemKind:"followup",status:"accepted"});
    expect(done.answer.outcome).toMatchObject({result:"applied",to:"step",step:1,when:"now",taskId:planId});
    const detail=await apiJson<{steps:{steering:string}[]}>(`/api/departments/${dept.id}/tasks/${planId}`);
    expect(detail.steps[0].steering).toBe("[via mcp-test-reader] How far along is the task? Please keep the checklist short.");
    // Accepting twice cannot apply it twice.
    const twice=await api.fetch("/api/inbound/accept",{method:"POST",data:{itemId:followupId,mode:"simulated",language:"en"}});
    expect(twice.status()).toBe(400);expect(await twice.text()).toContain("inbound.alreadyDecided");
    expect((await apiJson<{steps:{steering:string}[]}>(`/api/departments/${dept.id}/tasks/${planId}`)).steps[0].steering.match(/How far along/g)).toHaveLength(1);
    // A second follow-up from the SAME token (none is pending any more) stays pending until the task finishes.
    const lateSent=await tool("7b send_followup (second one, same token)",mcp.url,mcp.secret,"send_followup",{id:planId,text:"Add a note about subject lines"});
    expect(lateSent.isError,JSON.stringify(lateSent.answer)).toBe(false);
    lateFollowupId=lateSent.answer.inboxId;
    // No approval was given by any of this: the step restarted and asks the user again.
    await expect.poll(async()=>(await apiJson<unknown[]>(`/api/departments/${dept.id}/file-approvals`)).length,{timeout:20_000}).toBeGreaterThan(0);
  });

  test("8. the task finishes after the user's approvals; a follow-up accepted too late is refused as stale and applies nothing; the result is the original task",async()=>{
    await approveAllUntilDone();
    const stepsBefore=JSON.stringify((await apiJson<{steps:{steering:string}[]}>(`/api/departments/${dept.id}/tasks/${planId}`)).steps.map(s=>s.steering));
    // The second client's follow-up was pending when the task finished: the engine rechecks the target at Accept and refuses it.
    const late=await api.fetch("/api/inbound/accept",{method:"POST",data:{itemId:lateFollowupId,mode:"simulated",language:"en"}});
    expect(late.status()).toBe(400);
    expect(await late.text()).toContain("inbound.staleTarget");
    const refused=await tool("8a get_task_status of the refused follow-up",mcp.url,mcp.secret,"get_task_status",{id:lateFollowupId});
    expect(refused.answer).toMatchObject({itemKind:"followup",status:"rejected"});
    expect(refused.answer.outcome).toMatchObject({result:"refused",reason:"staleTarget",why:"taskFinished"});
    expect(JSON.stringify((await apiJson<{steps:{steering:string}[]}>(`/api/departments/${dept.id}/tasks/${planId}`)).steps.map(s=>s.steering)),"nothing was applied").toBe(stepsBefore);
    // A finished task takes no new follow-up.
    const tooLate=await tool("8b send_followup about the finished task",mcp.url,mcp.secret,"send_followup",{id:inboxId,text:"one more thing"});
    expect(tooLate.isError).toBe(true);expect(String(tooLate.answer)).toContain("inbound.staleTarget");
    // Final result: the original task, done, with its plan and the coordinator's answer still retrievable.
    const final=await tool("8c get_task_status final",mcp.url,mcp.secret,"get_task_status",{id:planId});
    expect(final.answer.task.status).toBe("done");
    expect(final.answer.task.planId).toBe(planId);
    expect(final.answer.steps.every((s:any)=>s.status==="done")).toBe(true);
    const plan=await tool("8d get_plan final",mcp.url,mcp.secret,"get_plan",{id:planId});
    expect(plan.answer.status).toBe("done");
    expect(plan.answer.request).toContain(REQUEST);
    expect(plan.answer.file?.content).toContain("Result");
    const list=await tool("8e list_tasks final",mcp.url,mcp.secret,"list_tasks");
    expect(list.answer.tasks.length).toBe(1);
    expect(list.answer.inbox.map((i:any)=>`${i.kind}:${i.status}`).sort()).toEqual(["followup:accepted","followup:rejected","task:accepted"]);
    expect((await tool("8f get_coordinator_reply still readable",mcp.url,mcp.secret,"get_coordinator_reply",{id:inboxId})).answer.reply.text).toContain(dept.coordinator);
    // Permissions held all along: the other token never sees this token's items.
    const plain=await tool("8g list_tasks with the other token",blind.url,blind.secret,"list_tasks");
    expect(plain.answer.inbox).toEqual([]);
    expect((await tool("8h get_task_status of another token's inbox item",blind.url,blind.secret,"get_task_status",{id:inboxId})).isError).toBe(true);
  });

  test("9. a follow-up to the coordinator: with a plan still a draft it goes to the coordinator as a message, and a replaced draft makes it stale",async()=>{
    // A second request in the same department: it only reaches the draft stage (never approved).
    const sub=await tool("9a submit_task (second request)",mcp.url,mcp.secret,"submit_task",{text:`[sim:plan] ${REQUEST} again`,title:"Second checklist"});
    const second=sub.answer.inboxId as string;
    await apiJson("/api/inbound/accept",{method:"POST",data:{itemId:second,mode:"simulated",language:"en"}});
    await expect.poll(async()=>(await tool("9b get_task_status (second request)",mcp.url,mcp.secret,"get_task_status",{id:second})).answer.planId,{timeout:20_000}).toBeTruthy();
    const draftId=(await tool("9c get_task_status",mcp.url,mcp.secret,"get_task_status",{id:second})).answer.planId as string;
    const fu=await tool("9d send_followup about the draft",mcp.url,mcp.secret,"send_followup",{id:second,text:"[sim:plan] Please also mention subject lines"});
    expect(fu.isError,JSON.stringify(fu.answer)).toBe(false);
    expect(fu.answer.applies).toMatchObject({to:"coordinator",when:"now",planRevision:1,taskId:draftId});
    const acc=await api.fetch("/api/inbound/accept",{method:"POST",data:{itemId:fu.answer.inboxId,mode:"simulated",language:"en"}});
    expect(acc.status(),await acc.text()).toBe(200);
    // The coordinator answered the follow-up and its reply is retrievable, tied to the follow-up item.
    await expect.poll(async()=>(await tool("9e get_coordinator_reply (follow-up)",mcp.url,mcp.secret,"get_coordinator_reply",{id:fu.answer.inboxId})).answer.reply?.text,{timeout:20_000}).toContain(dept.coordinator);
    // The new draft revision replaced the old one: a follow-up written for the old draft is refused.
    const stale=await tool("9f send_followup about the replaced draft",mcp.url,mcp.secret,"send_followup",{id:draftId,text:"too late"});
    expect(stale.isError).toBe(true);expect(String(stale.answer)).toContain("inbound.staleTarget");
  });

  test("10. automatic mode: a token with auto_accept still cannot make a follow-up apply by itself; its card looks right in dark, light and 420 px",async({browser})=>{
    // A second department (idle, so automatic accepting of the TASK works) with its own coordinator and worker.
    const created=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name:"MCP Auto Lab"}});
    await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:created.id}});
    const lead=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Auto Lead",provider:"codex",departmentId:created.id}});
    const zed=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Zed",provider:"claude",departmentId:created.id}});
    await apiJson("/api/flow/setCoordinator",{method:"POST",data:{departmentId:created.id,agentId:lead.id}});
    await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId:created.id,stages:[[zed.id]]}});
    await apiJson("/api/flow/setCoordinatorEnabled",{method:"POST",data:{departmentId:created.id,enabled:true}});
    await apiJson("/api/chat/conversations",{method:"POST",data:{kind:"general",agent:null,title:"Auto"}});
    const t=await apiJson<{token:{id:string};secret:string;url:string}>("/api/inbound/createToken",{method:"POST",data:{name:"mcp-test-auto",scope:"department",departmentId:created.id}});
    secrets.push(t.secret);extraTokens.push(t.token.id);
    await apiJson("/api/inbound/setTokenAuto",{method:"POST",data:{tokenId:t.token.id,enabled:true,mode:"simulated",language:"en"}});
    const sub=await tool("10a submit_task with an auto_accept token",t.url,t.secret,"submit_task",{text:"[sim:plan] [sim:aprobar:Zed] Draft a launch checklist"});
    expect(sub.answer.status,"the TASK is accepted automatically (as designed)").toBe("accepted");
    const item=sub.answer.inboxId as string;
    await expect.poll(async()=>(await tool("10b get_task_status",t.url,t.secret,"get_task_status",{id:item})).answer.planId,{timeout:20_000}).toBeTruthy();
    const plan=(await tool("10c get_task_status",t.url,t.secret,"get_task_status",{id:item})).answer.planId as string;
    // The plan still needs the user's approval; then the step waits for its own approval.
    await apiJson("/api/flow/planApprove",{method:"POST",data:{planId:plan}});
    await expect.poll(async()=>(await apiJson<unknown[]>(`/api/departments/${created.id}/file-approvals`)).length,{timeout:20_000}).toBeGreaterThan(0);
    const longWord="x".repeat(90);
    const text=`Please also cover the subject lines, the preview text and the unsubscribe flow, and keep every section short. ${longWord} `.repeat(6).trim();
    const fu=await tool("10d send_followup with an auto_accept token",t.url,t.secret,"send_followup",{id:item,text});
    expect(fu.isError,JSON.stringify(fu.answer)).toBe(false);
    expect(fu.answer).toMatchObject({kind:"followup",status:"pending",duplicate:false});
    expect(fu.answer.applies).toMatchObject({to:"step",when:"now",preview:true});
    // Time passes and the department is not idle: it must STILL be pending, with nothing applied.
    await new Promise(r=>setTimeout(r,4000));
    const still=await tool("10e get_task_status of the follow-up after waiting",t.url,t.secret,"get_task_status",{id:fu.answer.inboxId});
    expect(still.answer).toMatchObject({itemKind:"followup",status:"pending",outcome:null});
    expect((await apiJson<{steps:{steering:string}[]}>(`/api/departments/${created.id}/tasks/${plan}`)).steps[0].steering).toBe("");
    // The card, in the three views the user asked for. No horizontal overflow, the long text wraps, Deliver is reachable by keyboard.
    for(const [name,theme,width] of [["dark",true,1440],["light-420",false,420],["dark-420",true,420]] as const){
      const context=await browser.newContext({viewport:{width,height:width===420?900:1000},baseURL:origin.endsWith("/")?origin:origin+"/"});
      const page=await context.newPage();
      page.on("pageerror",e=>console.log("PAGEERROR",e.message));
      await page.route("**/*",route=>new URL(route.request().url()).origin===origin?route.continue():route.abort());
      await page.addInitScript(([dark])=>{localStorage.setItem("tasks-view","list");if(dark)localStorage.setItem("department-theme","dark")},[theme] as const);
      await page.goto("/?token="+uiToken);
      await page.getByRole("button",{name:"Open the department's tasks"}).click();
      const drawer=page.getByRole("complementary",{name:"Tasks"});
      const card=drawer.locator(".ib-card",{hasText:"Follow-up"}).first();
      await expect(card).toBeVisible();
      await expect(card).toContainText("Goes to step 1 (Zed)");
      const deliver=card.getByRole("button",{name:"Deliver"});
      await deliver.focus();
      await expect(deliver).toBeFocused();
      await page.keyboard.press("Tab");
      await expect(card.getByRole("button",{name:"Reject"})).toBeFocused();
      const overflow=await page.evaluate(()=>{const doc=document.documentElement;const card=document.querySelector<HTMLElement>(".ib-card");return {page:doc.scrollWidth-window.innerWidth,card:card?card.scrollWidth-card.clientWidth:0}});
      expect(overflow.page,"no horizontal overflow of the page").toBeLessThanOrEqual(1);
      expect(overflow.card,"the long text wraps inside the card").toBeLessThanOrEqual(1);
      await deliver.focus();
      await card.scrollIntoViewIfNeeded();
      await page.waitForTimeout(250);
      await page.screenshot({path:join(outDir,`inbox-followup-card-${name}.png`)});
      await context.close();
    }
    // The task finishes with the user's approvals; the follow-up is STILL pending (nobody accepted it, automatic mode never does).
    await expect.poll(async()=>{
      for(const a of await apiJson<{id:string}[]>(`/api/departments/${created.id}/file-approvals`))await apiJson(`/api/file-approvals/${a.id}`,{method:"POST",data:{approve:true}}).catch(()=>{});
      return (await apiJson<{flow:{status:string}|null}>(`/api/departments/${created.id}/flow`)).flow?.status;
    },{timeout:45_000,intervals:[500]}).toBe("done");
    expect((await tool("10f get_task_status of the follow-up after the task finished",t.url,t.secret,"get_task_status",{id:fu.answer.inboxId})).answer).toMatchObject({status:"pending",outcome:null});
    await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:dept.id}});
  });
});
