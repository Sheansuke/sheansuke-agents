import {mkdirSync,writeFileSync} from "node:fs";
import {createServer} from "node:net";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext} from "@playwright/test";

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
    for(const t of [mcp.tokenId,blind.tokenId])if(t)await api?.fetch("/api/inbound/revokeToken",{method:"POST",data:{tokenId:t}}).catch(()=>{});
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
    expect(names).toEqual(expect.arrayContaining(["list_departments","get_coordinator","submit_task","list_tasks","get_task_status","get_plan"]));
    // What does NOT exist: any way to talk to the coordinator or to a running task.
    for(const missing of ["send_message","ask_coordinator","send_instruction","get_coordinator_reply","list_messages","approve_plan","approve_task","stop_task","retry_task","edit_task"])expect(names,missing).not.toContain(missing);
    const plainNames=(await rpc("1c tools/list (token without configuration access)",blind.url,blind.secret,"tools/list")).body.result.tools.map((t:{name:string})=>t.name) as string[];
    expect(plainNames).toEqual(["list_departments","submit_task","list_tasks","get_task_status","get_plan","get_app_context"]);
    const deps=await tool("1d list_departments",mcp.url,mcp.secret,"list_departments");
    expect(deps.answer.scope).toBe("department");
    expect(deps.answer.departments).toEqual([{id:dept.id,name:dept.name}]);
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
    // KNOWN GAP: the Inbox item is linked to its plan only when the plan's request is EXACTLY the item's text. The coordinator rewrites the
    // request (here the simulated one drops the marker), so inboxId -> planId stays empty and the client must match by list_tasks.
    const accepted=await tool("3b' get_task_status (accepted item)",mcp.url,mcp.secret,"get_task_status",{id:inboxId});
    expect(accepted.answer).toMatchObject({kind:"inbox",status:"accepted",planId:null});
    const plan=await tool("3c get_plan",mcp.url,mcp.secret,"get_plan",{id:planId});
    expect(plan.answer.status).toBe("draft");
    expect(plan.answer.departmentId).toBe(dept.id);
    expect(plan.answer.request).toContain(REQUEST);
    // The draft is NOT running: the plan card needs the user's own approval.
    expect((await apiJson<{flow:unknown|null}>(`/api/departments/${dept.id}/flow`)).flow).toBeNull();
  });

  test("4-7. while the task runs: states are readable, a follow-up has no channel, an extra instruction has no tool, and a new submit_task is a separate request",async()=>{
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
    // The same task through its inbox id still resolves to the accepted item and its plan.
    expect((await tool("4c get_task_status by inboxId during execution",mcp.url,mcp.secret,"get_task_status",{id:inboxId})).answer).toMatchObject({kind:"inbox",status:"accepted"});
    // 5-6. A follow-up question to the coordinator: there is NO tool for it. Every plausible name is refused as unknown; nothing is created.
    const attempts:Record<string,string>={};
    for(const name of ["ask_coordinator","send_message","send_instruction","get_messages","get_coordinator_reply"]){
      const r=await tool(`5 try ${name}`,mcp.url,mcp.secret,name,{id:planId,text:"How far along is the task?"});
      expect(r.isError,name).toBe(true);
      attempts[name]=String(r.answer);
    }
    // 7. An instruction for the ACTIVE task has no tool either; the only write is submit_task, which files a NEW, separate request.
    const extra=await tool("7a submit_task as 'extra instruction' (what a client can really do)",mcp.url,mcp.secret,"submit_task",{text:"Also add a section about subject lines",title:"Extra instruction for the newsletter task"});
    expect(extra.isError).toBe(false);
    expect(extra.answer.status).toBe("pending");
    expect(extra.answer.inboxId).not.toBe(inboxId);
    const afterExtra=await tool("7b list_tasks after the extra request",mcp.url,mcp.secret,"list_tasks");
    expect(afterExtra.answer.tasks.length,"no second task, and the running one is not modified").toBe(1);
    expect(afterExtra.answer.inbox.filter((i:any)=>i.status==="pending").length).toBe(1);
    const unchanged=await tool("7c get_plan of the running task is unchanged",mcp.url,mcp.secret,"get_plan",{id:planId});
    expect(unchanged.answer.request).not.toContain("subject lines");
    expect(unchanged.answer.revision).toBe(1);
    // The coordinator's own chat reply exists in the app but no MCP tool returns it: the plan and the statuses are all a client can read.
    // The coordinator's free-text reply travels back only to the caller of planMessage (the app's UI saves it into the chat). With no UI open
    // the engine keeps no chat message of it, and no MCP tool reads chat messages at all.
    const chat=await apiJson<{messages:unknown[]}>(`/api/chat/messages?conversation=${dept.chat}&limit=50`);
    transcript.push({step:"6 (contrast) the department chat read through the APP's own API, not MCP",method:"GET /api/chat/messages",answer:{messagesStoredByTheEngine:chat.messages.length,note:"with no UI open the coordinator's reply is not stored; no MCP tool returns chat messages"}});
    const mcpText=JSON.stringify(transcript.filter(c=>c.method.startsWith("tools/call")).map(c=>c.answer));
    expect(mcpText,"no MCP answer carries the coordinator's chat reply").not.toContain("[Simulation · "+dept.coordinator);
  });

  test("8. after the user approves the agent's request, the final state belongs to the original task and the extra request is still waiting for the user",async()=>{
    const waiting=await apiJson<{id:string}[]>(`/api/departments/${dept.id}/file-approvals`);
    for(const a of waiting)await apiJson(`/api/file-approvals/${a.id}`,{method:"POST",data:{approve:true}}).catch(()=>{});
    await expect.poll(async()=>(await apiJson<{flow:{status:string}|null}>(`/api/departments/${dept.id}/flow`)).flow?.status,{timeout:30_000}).toBe("done");
    const final=await tool("8a get_task_status final",mcp.url,mcp.secret,"get_task_status",{id:planId});
    expect(final.answer.task.status).toBe("done");
    expect(final.answer.task.planId).toBe(planId);
    expect(final.answer.steps.every((s:any)=>s.status==="done")).toBe(true);
    const plan=await tool("8b get_plan final",mcp.url,mcp.secret,"get_plan",{id:planId});
    expect(plan.answer.status).toBe("done");
    expect(plan.answer.request).toContain(REQUEST);
    expect(plan.answer.file?.content).toContain("Result");
    const list=await tool("8c list_tasks final",mcp.url,mcp.secret,"list_tasks");
    expect(list.answer.tasks.length).toBe(1);
    expect(list.answer.inbox.map((i:any)=>i.status).sort()).toEqual(["accepted","pending"]);
    // Permissions held all along: the plain token reads the same department but cannot see the first token's inbox items.
    const plain=await tool("8d list_tasks with the other token",blind.url,blind.secret,"list_tasks");
    expect(plain.answer.inbox).toEqual([]);
    const notMine=await tool("8e get_task_status of another token's inbox item",blind.url,blind.secret,"get_task_status",{id:inboxId});
    expect(notMine.isError).toBe(true);
  });
});
