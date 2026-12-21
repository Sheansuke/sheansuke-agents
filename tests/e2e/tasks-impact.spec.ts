import {mkdirSync} from "node:fs";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
import {expect,request as playwrightRequest,test,type APIRequestContext,type Page,type Route} from "@playwright/test";

// Functional impact of a task (Tasks > Impact): what changed, who may be affected, which contracts changed and which criteria and commands are
// explicitly linked. Everything is SIMULATED: the task is a simulated flow, the read-only responses (impact, Git, acceptance, commands) are fixtures
// because simulated agents record no files, and every provider endpoint is blocked or answered by a fixture. No provider is called, no quota is used.
// The engine rules (limits, links, redaction, consent, validation) are covered by Rust and TypeScript unit tests.
const origin="http://127.0.0.1:"+(process.env.SHEANSUKE_TEST_PORT??"4380");
const uiToken="playwright-fixture-token-not-a-secret";
const evidence=join(process.env.SHEANSUKE_EVIDENCE_DIR??join(fileURLToPath(new URL("../..",import.meta.url)),"evidencias"),"functional-impact");
mkdirSync(evidence,{recursive:true});
let api:APIRequestContext;
const made={id:"",agent:"",chat:""};
const TITLE="Review the session expiry change";

async function apiJson<T>(path:string,init?:Parameters<APIRequestContext["fetch"]>[1]):Promise<T>{
  const response=await api.fetch(path,init);
  if(!response.ok())throw new Error(`E2E setup failed (${response.status()}): ${path} ${await response.text()}`);
  return response.json() as Promise<T>;
}
async function isolateProviders(page:Page){
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if(url.origin!==origin)return route.abort();
    if(url.pathname==="/api/providers")return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname.startsWith("/api/models/")||url.pathname.startsWith("/api/usage/"))return route.fulfill({contentType:"application/json",body:"[]"});
    if(url.pathname==="/api/chat"||url.pathname==="/api/chat/steer")return route.fulfill({status:503,body:"Provider calls are disabled in Playwright."});
    return route.continue();
  });
}

const P="C:/fixture/src/";
const repoCard={id:"fixture",name:"fixture",root:"C:/fixture",sources:[],limited:false,state:"ok",head:{branch:"main",detached:false,unborn:false},localBranches:["main"],counts:{staged:0,unstaged:2,untracked:1,conflicts:0},truncated:false};
const changed=[
  {entryId:"e1",step:0,kind:"edited",path:P+"session.ts",undone:false},
  {entryId:"e2",step:0,kind:"edited",path:P+"routes.ts",undone:false},
  {entryId:"e3",step:0,kind:"created",path:"C:/fixture/db/schema.sql",undone:false},
  {entryId:"e4",step:0,kind:"created",path:"C:/fixture/notes.md",undone:false},
];
const file=(path:string,over:Record<string,unknown>={})=>({path,state:"analyzed",dependencies:[],dependenciesTruncated:false,change:"edited",freshness:"current",...over});
const impact=(over:Record<string,unknown>={})=>({
  files:[file(P+"session.ts"),file(P+"routes.ts",{freshness:"changedAfter"}),file("C:/fixture/db/schema.sql",{state:"unsupported",change:"created"}),file("C:/fixture/notes.md",{state:"unsupported",change:"created",freshness:"unknown"})],
  omittedFiles:0,
  dependents:[{path:P+"auth.ts",specifier:"./session",line:3,text:'import {session} from "./session";',imports:P+"session.ts"},{path:P+"user.ts",specifier:"./session",line:7,text:'import type {Session} from "./session";',imports:P+"session.ts"}],
  scan:{complete:true,reason:null,scanned:14,skipped:0,roots:1},supported:["ts","tsx"],...over});
const diffs:Record<string,string>={
  "src/session.ts":"@@ -1,7 +1,8 @@\n export interface Session {\n   id: string;\n-  expires: number;\n+  expiresAt: number;\n+  renewable?: boolean;\n }\n-export function login(user: string): Session {\n+export function login(user: string, remember: boolean): Session {\n   return make(user);",
  "src/routes.ts":"@@ -4,3 +4,3 @@\n-app.get('/sessions', list);\n+app.get('/sessions', listWithExpiry);\n app.post('/logout', logout);",
  "db/schema.sql":"--- /dev/null\n+++ b/db/schema.sql\n@@ -0,0 +1,4 @@\n+CREATE TABLE sessions (\n+  id TEXT PRIMARY KEY,\n+  expires_at INTEGER NOT NULL\n+);",
};
const criterion=(id:string,number:number,text:string,claims:unknown[]=[])=>({id,number,text,version:1,status:"pending",review:null,history:[],evidenceFingerprint:"fp"+id,agentClaim:claims.length?"met":null,evidenceCount:claims.length,claims});
const acceptance=()=>({supported:true,started:true,summary:{total:2,met:0,notMet:0,pending:2,withoutEvidence:1},criteria:[
  criterion("c1",1,"Sessions expire after 30 minutes",[{id:"cl1",kind:"agentClaim",step:1,agent:"Ana",claim:"met",note:"Expiry added",createdAt:"2026-01-01T00:00:00Z",stale:false,staleReason:null,evidence:[
    {id:"f1",kind:"automatic",type:"file",subject:P+"session.ts",facts:{change:"edited",step:1},stale:false,staleReason:null},
    {id:"r1",kind:"automatic",type:"command",subject:"npm test",facts:{status:"done",exitCode:0,agent:"Ana"},stale:false,staleReason:null}]}]),
  criterion("c2",2,"Expired sessions are rejected by the API")]});

type Fixture={impact?:unknown;acceptance?:"ok"|"fail";status?:"listed"|"clean";diff?:"ok"|"fail"};
/** Opens the review task with the read-only responses replaced by fixtures. Returns the requests that mention any AI action. */
async function openImpact(page:Page,fixture:Fixture={},theme?:"dark"){
  page.on("pageerror",e=>console.log("PAGEERROR",e.message));
  await isolateProviders(page);
  await page.addInitScript(([dark])=>{localStorage.setItem("tasks-view","board");if(dark)localStorage.setItem("department-theme","dark")},[theme==="dark"]);
  const ai:string[]=[];
  page.on("request",r=>{if(/taskImpactAi/.test(r.url()))ai.push(r.url())});
  let flow="";
  await page.route("**/api/departments/*/tasks/*",async route=>{
    if(new URL(route.request().url()).pathname.split("/").length>6)return route.fallback();
    const response=await route.fetch();const detail=await response.json();
    flow=detail.task.flowId;detail.files=changed;detail.task.planId="fixture-plan";
    await route.fulfill({response,json:detail});
  });
  await page.route("**/api/departments/*/tasks/*/impact",route=>route.fulfill({json:fixture.impact??impact()}));
  await page.route("**/api/departments/*/tasks/*/acceptance",route=>fixture.acceptance==="fail"?route.fulfill({status:500,body:"flow.disk"}):route.fulfill({json:acceptance()}));
  await page.route("**/api/departments/*/command-runs",route=>route.fulfill({json:[{id:"cmd",departmentId:made.id,agentId:"a",agentName:"Ana",flowId:flow,command:"npm test",cwd:"C:/fixture",status:"done",result:{exitCode:0,cancelled:false,timedOut:false,stdout:"",stderr:"",stdoutTruncated:false,stderrTruncated:false},error:null}]}));
  await page.route("**/api/departments/*/git",route=>route.fulfill({json:{git:{available:true,version:"2.45"},repos:[repoCard],worktrees:[],withoutGit:[],omitted:0}}));
  await page.route("**/api/departments/*/git/status?*",route=>route.fulfill({json:{...repoCard,generatedAt:1,staged:[],
    unstaged:fixture.status==="clean"?[]:[{path:"src/session.ts",status:"modified"},{path:"src/routes.ts",status:"modified"}],untracked:fixture.status==="clean"?[]:[{path:"db/schema.sql",status:"added"}],conflicts:[]}}));
  await page.route("**/api/departments/*/git/diff?*",route=>{
    if(fixture.diff==="fail")return route.fulfill({status:500,body:"git.failed"});
    const path=new URL(route.request().url()).searchParams.get("path")??"";
    return route.fulfill({json:{kind:"text",text:diffs[path]??"",added:2,removed:1,truncated:false,generatedAt:1}});
  });
  await page.goto("/?token="+uiToken);
  await page.getByRole("button",{name:"Open the department's tasks"}).click();
  await page.locator(".tkb-column.is-attention .tkb-card",{hasText:TITLE}).locator(".tkb-card-main").click();
  const drawer=page.getByRole("complementary",{name:"Tasks"});
  await drawer.getByRole("tab",{name:"Impact"}).click();
  return {drawer,ai,panel:drawer.getByRole("tabpanel",{name:"Impact"})};
}
const finding=(scope:ReturnType<Page["locator"]>,name:RegExp|string)=>scope.getByRole("list",{name:"Findings"}).last().getByRole("button",{name});

test.describe.serial("Tasks: functional impact",()=>{
  test.beforeAll(async()=>{
    api=await playwrightRequest.newContext({baseURL:origin,extraHTTPHeaders:{"X-Sheansuke-UI":uiToken}});
    const created=await apiJson<{id:string}>("/api/departments",{method:"POST",data:{name:"Impact Lab"}});
    await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:created.id}});
    const agent=await apiJson<{id:string}>("/api/agents",{method:"POST",data:{name:"Ana",provider:"claude",departmentId:created.id}});
    await apiJson("/api/flow/setOrder",{method:"POST",data:{departmentId:created.id,stages:[[agent.id]]}});
    const chat=await apiJson<{id:string}>("/api/chat/conversations",{method:"POST",data:{kind:"general",agent:null,title:"Impact"}});
    Object.assign(made,{id:created.id,agent:agent.id,chat:chat.id});
    // A simulated step that waits for an approval: the task stays open ("Needs you") with a flow to read.
    await apiJson("/api/flow/start",{method:"POST",data:{departmentId:created.id,conversationId:chat.id,text:`[sim:aprobar:Ana] ${TITLE}`,references:[],mode:"simulated",language:"en"}});
    await expect.poll(async()=>(await apiJson<{columns:{id:string;items:{title:string}[]}[]}>("/api/tasks/board")).columns.find(c=>c.id==="attention")?.items.some(i=>i.title.includes(TITLE)),{timeout:20_000}).toBe(true);
    await apiJson("/api/departments/active",{method:"PUT",data:{departmentId:"default"}});
  });
  test.afterAll(async()=>{
    await api?.fetch("/api/departments/active",{method:"PUT",data:{departmentId:"default"}}).catch(()=>{});
    if(made.agent)await api?.fetch("/api/agents/"+encodeURIComponent(made.agent),{method:"DELETE"}).catch(()=>{});
    if(made.id)await api?.fetch("/api/departments/"+encodeURIComponent(made.id),{method:"DELETE"}).catch(()=>{});
    await api?.dispose();
  });

  test("opening Impact reads records and Git only, and every claim says what it rests on",async({page})=>{
    const {drawer,ai,panel}=await openImpact(page);
    await expect(panel.getByRole("heading",{name:"Functional impact"})).toBeVisible();
    await expect(panel.getByText("This view only reads records and Git on your computer. It uses no models and spends no tokens.")).toBeVisible();
    const scope=panel.getByRole("list",{name:"Analysis scope"});
    await expect(scope).toContainText("4 recorded files");
    await expect(scope).toContainText("Git compared 3 of 3");
    await expect(scope).toContainText("Consumer search complete");
    await expect(scope).toContainText("1 of 2 criteria linked");
    expect(ai,"opening Impact never touches the AI actions").toEqual([]);
    await expect(panel.getByRole("list",{name:"Impact summary"})).toContainText("in 1 changed file");
    const quick=panel.getByRole("region",{name:"Quick diagram"});
    await expect(quick.getByRole("heading",{name:"Quick diagram"})).toBeVisible();
    await expect(quick.getByRole("button",{name:/session.ts/})).toBeVisible();
    await quick.screenshot({path:join(evidence,"impact-quick-diagram-light.png")});
    await page.screenshot({path:join(evidence,"impact-findings-light-top.png")});
    await quick.getByRole("button",{name:/auth.ts/}).click();
    await expect(panel.getByRole("heading",{name:"Change impact"})).toBeVisible();
    await expect(panel.getByRole("complementary",{name:"File inspector"}).getByText("This file was not changed by the task",{exact:false})).toBeVisible();
    await panel.getByRole("button",{name:"← Back to findings"}).click();

    // A contract change: the diff shows it, two unchanged files import the file, a criterion and a command are linked by the agent's own claim.
    await finding(panel,/Export changed: login/).click();
    const inspector=panel.getByRole("complementary",{name:"Finding details"});
    await expect(inspector.getByText("The diff shows export changed: login.")).toBeVisible();
    await expect(inspector.getByText("export function login(user: string): Session {",{exact:false}).first()).toBeVisible();
    await expect(inspector.getByText("Git diff (unstaged)")).toBeVisible();
    await expect(inspector.getByText(/may include changes that are not from this task/)).toBeVisible();
    await inspector.getByRole("button",{name:"View the diff around it"}).click();
    await expect(inspector.locator("pre")).toContainText("+export function login(user: string, remember: boolean): Session {");
    await expect(inspector.getByText("Import in auth.ts, line 3")).toBeVisible();
    await expect(inspector.getByText('import type {Session} from "./session";')).toBeVisible();
    await expect(inspector.getByText(/whether the change affects them has not been checked/)).toBeVisible();
    await expect(inspector.getByText("Criterion 1: Sessions expire after 30 minutes").first()).toBeVisible();
    await expect(inspector.getByText("The agent said: met")).toBeVisible();
    await expect(inspector.getByText("Waiting for your review")).toBeVisible();
    await expect(inspector.getByText(/npm test/).first()).toBeVisible();
    await expect(inspector.getByText(/finished successfully · exit code 0/)).toBeVisible();
    await expect(inspector.getByText("A successful command does not prove a criterion by itself; your review decides.")).toBeVisible();
    await expect(inspector.getByRole("list",{name:"Evidence chain"}).or(inspector.getByRole("region",{name:"Evidence chain"}))).toBeVisible();
    await page.screenshot({path:join(evidence,"impact-findings-light-wide.png")});

    // A member of a type and a route are findings of their own; a SQL file is read as statements, never assumed to be a migration.
    await finding(panel,/Type member added: Session.renewable/).click();
    await expect(inspector.getByText(/does not prove public behavior changed/)).toBeVisible();
    await finding(panel,/API route changed: GET \/sessions/).click();
    await expect(inspector.getByText("Git diff (unstaged)")).toBeVisible();
    await expect(inspector.getByText(/changed after the task's last write/)).toBeVisible();
    await panel.getByRole("button",{name:"Show 8 more"}).or(panel.getByRole("button",{name:/^Show \d+ more$/})).first().click();
    await finding(panel,/SQL added: sessions.expires_at/).click();
    await expect(inspector.getByText("The file is not assumed to be a migration.",{exact:false})).toBeVisible();
    await expect(inspector.getByText("New file to Git: there is no earlier version to compare")).toBeVisible();

    // Unknowns are separate from facts: stale evidence, a criterion with no linked file and files that cannot be read.
    await panel.getByRole("group",{name:"Filter findings"}).getByRole("button",{name:/Missing/}).click();
    for(const name of [/Criterion with no linked file/,/Outdated evidence/,/File types not read/])await expect(finding(panel,name)).toBeVisible();
    await finding(panel,/Outdated evidence/).click();
    await expect(inspector.getByText(/changed after the task's last write|no longer counts/).first()).toBeVisible();

    // Evidence by criterion, and the existing technical graph one click away.
    await panel.getByRole("group",{name:"Filter findings"}).getByRole("button",{name:/Evidence/}).click();
    await finding(panel,/Criterion 1/).click();
    await expect(inspector.getByRole("button",{name:"session.ts"})).toBeVisible();
    await inspector.getByRole("button",{name:"Open Acceptance"}).click();
    await expect(drawer.getByRole("tab",{name:/Acceptance/})).toHaveAttribute("aria-selected","true");
    await drawer.getByRole("tab",{name:"Impact"}).click();
    await panel.getByRole("button",{name:"View technical graph"}).click();
    await expect(panel.getByRole("heading",{name:"Change impact"})).toBeVisible();
    await panel.getByRole("button",{name:"← Back to findings"}).click();
    await expect(panel.getByRole("heading",{name:"Functional impact"})).toBeVisible();
    expect(ai,"still no AI action: nothing here uses a model").toEqual([]);
  });

  test("a narrow dark window shows one view at a time, keeps focus and never overflows",async({page})=>{
    await page.setViewportSize({width:420,height:900});
    const {panel,ai}=await openImpact(page,{},"dark");
    await expect(panel.getByRole("heading",{name:"Functional impact"})).toBeVisible();
    expect(await panel.evaluate(el=>el.scrollWidth<=el.clientWidth+1),"no horizontal scrolling").toBeTruthy();
    await page.screenshot({path:join(evidence,"impact-findings-dark-420.png")});
    await panel.getByRole("region",{name:"Quick diagram"}).screenshot({path:join(evidence,"impact-quick-diagram-dark-420.png")});
    const card=finding(panel,/Export changed: login/);
    await card.focus();
    await page.keyboard.press("Enter");
    const heading=panel.getByRole("heading",{name:"Finding details"});
    await expect(heading).toBeFocused();
    await expect(panel.getByRole("list",{name:"Findings"})).toBeHidden();
    await expect(panel.getByRole("button",{name:"← Back to findings"})).toBeVisible();
    expect(await panel.evaluate(el=>el.scrollWidth<=el.clientWidth+1)).toBeTruthy();
    await panel.getByRole("button",{name:"View the diff around it"}).click();
    expect(await panel.evaluate(el=>el.scrollWidth<=el.clientWidth+1),"a long diff scrolls inside its own block").toBeTruthy();
    await page.screenshot({path:join(evidence,"impact-detail-dark-420.png")});
    await page.keyboard.press("Tab");
    await panel.getByRole("button",{name:"← Back to findings"}).click();
    await expect(finding(panel,/Export changed: login/)).toBeFocused();
    // Contrast of the labels in the dark theme: foreground against its own background is readable.
    const ratio=await panel.evaluate(el=>{
      const lum=(c:string)=>{const m=c.match(/[\d.]+/g)!.map(Number);const f=(v:number)=>{v/=255;return v<=.03928?v/12.92:((v+.055)/1.055)**2.4};return .2126*f(m[0])+.7152*f(m[1])+.0722*f(m[2])};
      const tag=el.querySelector<HTMLElement>('[data-certainty="observed"]')!;
      let bg=tag;while(bg&&/rgba\(0, 0, 0, 0\)|transparent/.test(getComputedStyle(bg).backgroundColor))bg=bg.parentElement!;
      const a=lum(getComputedStyle(tag).color),b=lum(getComputedStyle(bg).backgroundColor);
      return (Math.max(a,b)+.05)/(Math.min(a,b)+.05);
    });
    expect(ratio).toBeGreaterThanOrEqual(4.5);
    expect(ai).toEqual([]);
  });

  test("missing and failed sources are unknowns, never an empty success",async({page})=>{
    const {panel,ai}=await openImpact(page,{impact:impact({scan:{complete:false,reason:"depth",scanned:3,skipped:0,roots:1},omittedFiles:4}),acceptance:"fail",status:"clean"});
    await expect(panel.getByRole("heading",{name:"Functional impact"})).toBeVisible();
    const scope=panel.getByRole("list",{name:"Analysis scope"});
    await expect(scope).toContainText("Consumer search incomplete (folders deeper than the limit exist)");
    await expect(scope).toContainText("Git compared 0 of 3");
    await expect(scope).toContainText("No acceptance criteria");
    await panel.getByRole("group",{name:"Filter findings"}).getByRole("button",{name:/Missing/}).click();
    await expect(finding(panel,/Acceptance could not be read/)).toBeVisible();
    await expect(finding(panel,/Contract change cannot be determined/).first()).toBeVisible();
    await expect(finding(panel,/Consumer search incomplete/)).toBeVisible();
    await expect(finding(panel,/Files not analyzed/)).toBeVisible();
    await expect(finding(panel,/No linked evidence/),"absence of evidence is not claimed when it could not be read").toHaveCount(0);
    await finding(panel,/Contract change cannot be determined/).first().click();
    await expect(panel.getByText(/Git lists no changes for this file/)).toBeVisible();
    await expect(panel.getByRole("group",{name:"Filter findings"}).getByRole("button",{name:/Contracts 0/})).toBeVisible();
    await panel.getByRole("group",{name:"Filter findings"}).getByRole("button",{name:/Contracts/}).click();
    await expect(panel.getByText(/No contract changes were observed in the compared diffs\. That does not prove there are none/)).toBeVisible();
    await page.screenshot({path:join(evidence,"impact-unknowns-light.png")});
    expect(ai).toEqual([]);
  });

  test("a failing Git diff leaves the file undetermined and the rest of the view working",async({page})=>{
    const {panel}=await openImpact(page,{diff:"fail"});
    await expect(panel.getByRole("heading",{name:"Functional impact"})).toBeVisible();
    await expect(panel.getByRole("list",{name:"Analysis scope"})).toContainText("Git compared 0 of 3");
    await panel.getByRole("group",{name:"Filter findings"}).getByRole("button",{name:/Consumers/}).click();
    await finding(panel,/2 possible direct consumers/).click();
    await expect(panel.getByText("Import in auth.ts, line 3")).toBeVisible();
  });

  const preview=(over:Record<string,unknown>={})=>({
    context:{text:'{\n  "task": {"title": "Review"},\n  "changedFiles": [{"id": "file:src/session.ts"}]\n}',instructions:"You analyse the functional impact of ONE software task. You are read only.",
      sections:[{id:"criteria",found:2,included:2},{id:"files",found:4,included:3},{id:"commands",found:1,included:1}],chars:2310,truncated:false,redactions:1,withheldFiles:1,hash:"hash-1"},
    providers:[{id:"claude",models:["claude-fixture-1"],efforts:["low","high"]},{id:"codex",models:null,efforts:["low"]}],
    latest:null,simulated:true,running:false,canRun:true,...over});
  const answered=(over:Record<string,unknown>={})=>({...preview(),latest:{provider:"claude",model:"claude-fixture-1",effort:"high",simulated:true,createdAt:"2026-01-02T10:00:00Z",contextHash:"hash-1",validity:"current",
    analysis:{summary:"Session expiry touches the login path.",findings:[{title:"login signature changed",detail:"The diff changes login.",certainty:"possible",downgraded:true,references:[{type:"file",id:"file:src/session.ts"},{type:"command",id:"command:run-1"}]}],limits:["Callers outside the folders were not read."],rejectedReferences:1,droppedFindings:0}},...over});

  test("the AI analysis needs a reviewed context, a chosen provider and an explicit confirmation before anything runs",async({page})=>{
    const {panel,ai}=await openImpact(page);
    await page.route("**/api/models/codex",route=>route.fulfill({json:[{id:"codex-catalog-1",label:"Codex catalog model",efforts:["low"]}]}));
    await expect(panel.getByRole("heading",{name:"Functional impact"})).toBeVisible();
    const calls:{action:string;body:Record<string,unknown>}[]=[];
    let release:(()=>void)|null=null;
    await page.route("**/api/flow/taskImpactAi*",async route=>{
      const action=new URL(route.request().url()).pathname.split("/").pop()!;
      const body=route.request().postDataJSON();calls.push({action,body});
      if(action==="taskImpactAiPreview")return route.fulfill({json:calls.filter(c=>c.action==="taskImpactAiRun").length?answered():preview()});
      if(action==="taskImpactAiCancel"){release?.();return route.fulfill({json:{cancelled:true}})}
      // Run: the first answers after the user cancels, the second is an answer the engine refused as invalid, the third succeeds.
      const runs=calls.filter(c=>c.action==="taskImpactAiRun").length;
      if(runs===1)await new Promise<void>(resolve=>{release=resolve});
      if(runs===1)return route.fulfill({status:400,body:"impactAi.cancelled"});
      if(runs===2)return route.fulfill({status:400,body:"impactAi.outputNotJson"});
      return route.fulfill({json:answered()});
    });
    expect(calls).toEqual([]);
    const open=panel.getByRole("button",{name:"Analyze with AI"});
    await open.click();
    const dialog=page.getByRole("dialog",{name:"Analyze with AI"});
    await expect(dialog).toBeVisible();
    await expect(dialog.getByText("The context below will be sent to claude.")).toBeVisible();
    await expect(dialog.getByText("It will use quota or tokens from your plan with that provider.")).toBeVisible();
    await expect(dialog.getByText(/Read only: it edits no files, runs no commands, approves no criteria and starts no agents\./)).toBeVisible();
    await expect(dialog.getByText("It does not include file contents, diffs or command output.")).toBeVisible();
    await expect(dialog.getByText("1 credential-like value was replaced with [redacted].")).toBeVisible();
    await expect(dialog.getByText("1 sensitive or out-of-scope file is not included.")).toBeVisible();
    await expect(dialog.getByText("3 of 4 files")).toBeVisible();
    await expect(dialog.getByText("This task is simulated: the answer is synthetic and no provider is called.")).toBeVisible();
    const run=dialog.getByRole("button",{name:"Run analysis"});
    await expect(run,"nothing runs before the confirmation").toBeDisabled();
    await expect(dialog.getByLabel("Reasoning level")).toBeDisabled();
    await dialog.getByLabel("Model").selectOption("claude-fixture-1");
    await dialog.getByLabel("Reasoning level").selectOption("high");
    await dialog.getByLabel("Provider").selectOption("codex");
    await expect(dialog.getByText("The context below will be sent to codex.")).toBeVisible();
    await expect(dialog.getByLabel("Reasoning level"),"changing provider resets the model and the level").toBeDisabled();
    await dialog.getByLabel("Model").selectOption("codex-catalog-1");
    await expect(dialog.getByLabel("Reasoning level").getByRole("option",{name:"low"})).toHaveCount(1);
    await dialog.screenshot({path:join(evidence,"impact-ai-model-catalog-light.png")});
    await dialog.getByLabel("Provider").selectOption("claude");
    await expect(dialog.getByLabel("Model")).toHaveValue("");
    await dialog.getByLabel("Model").selectOption("claude-fixture-1");
    await dialog.getByLabel("Reasoning level").selectOption("high");
    await dialog.getByText("Review the exact context").click();
    await expect(dialog.getByText('"file:src/session.ts"',{exact:false})).toBeVisible();
    await dialog.getByRole("checkbox").check();
    await expect(run).toBeEnabled();
    await page.screenshot({path:join(evidence,"impact-ai-dialog-light.png")});
    expect(calls.map(c=>c.action),"only the local preview so far").toEqual(["taskImpactAiPreview"]);

    // Cancel while it runs: the run answers as cancelled and nothing is shown as a result.
    await run.click();
    await expect(dialog.getByRole("status")).toContainText("Analyzing…");
    await dialog.getByRole("button",{name:"Cancel analysis"}).click();
    await expect(dialog.getByRole("alert")).toHaveText("Analysis cancelled. Nothing was saved.");
    expect(calls.map(c=>c.action)).toEqual(["taskImpactAiPreview","taskImpactAiRun","taskImpactAiCancel"]);
    expect(calls[1].body).toMatchObject({consent:true,contextHash:"hash-1",provider:"claude",model:"claude-fixture-1",effort:"high"});
    await expect(run,"a new run needs a new confirmation").toBeDisabled();

    // An answer the engine refused as invalid is explained, not shown.
    await dialog.getByRole("checkbox").check();
    await run.click();
    await expect(dialog.getByRole("alert")).toHaveText("The provider's answer did not have the expected format and was discarded.");

    // A valid answer replaces the dialog's state: the stored analysis appears with its provider, model, date and validity.
    await dialog.getByRole("checkbox").check();
    await run.click();
    await expect(dialog).toBeHidden();
    const notice=panel.getByRole("status").filter({hasText:"Analysis complete"});
    await expect(notice).toBeFocused();
    await expect(notice).toContainText("The result was saved here in Impact. Your criterion reviews are unchanged.");
    await expect(panel.getByText("Latest analysis")).toBeVisible();
    await expect(panel.getByText(/claude · claude-fixture-1 · high ·.*· simulated/)).toBeVisible();
    await expect(panel.getByText("Current: the task has not changed since")).toBeVisible();
    await expect(panel.getByText("Text generated by a model: treat it as a lead. What can be checked are the references.")).toBeVisible();
    await expect(panel.getByText("Certainty lowered: it did not cite a verifiable reference.")).toBeVisible();
    await expect(panel.getByText("1 reference did not exist in the context and were dropped.")).toBeVisible();
    await expect(panel.getByText("Callers outside the folders were not read.")).toBeVisible();
    await panel.getByText("Latest analysis").scrollIntoViewIfNeeded();
    await page.screenshot({path:join(evidence,"impact-ai-result-light.png")});
    await panel.getByRole("button",{name:/session.ts · View/}).click();
    await expect(panel.getByRole("heading",{name:"Change impact"})).toBeVisible();
    expect(ai.filter(u=>/Run/.test(u)).length,"every run was an explicit click").toBe(3);
  });

  test("without a way to run, the context can be reviewed but nothing can be sent",async({page})=>{
    await page.setViewportSize({width:420,height:900});
    const {panel}=await openImpact(page,{},"dark");
    await expect(panel.getByRole("heading",{name:"Functional impact"})).toBeVisible();
    let runs=0;
    await page.route("**/api/flow/taskImpactAi*",route=>{
      const action=new URL(route.request().url()).pathname.split("/").pop();
      if(action==="taskImpactAiRun")runs+=1;
      return route.fulfill({json:preview({canRun:false,simulated:false,latest:{...answered().latest,validity:"outdated"}})});
    });
    await panel.getByRole("button",{name:"Analyze with AI"}).click();
    const dialog=page.getByRole("dialog",{name:"Analyze with AI"});
    await expect(dialog.getByText(/No compatible provider is enabled/)).toBeVisible();
    await expect(dialog.getByRole("checkbox")).toBeDisabled();
    await expect(dialog.getByRole("button",{name:"Run analysis"})).toBeDisabled();
    await dialog.getByText("Review the exact context").click();
    await expect(dialog.getByText("Instructions to the provider")).toBeVisible();
    expect(await dialog.evaluate(el=>el.scrollWidth<=el.clientWidth+1),"the narrow dialog has no horizontal overflow").toBeTruthy();
    await page.screenshot({path:join(evidence,"impact-ai-no-run-dark.png")});
    await dialog.getByRole("button",{name:"Close"}).click();
    await expect(panel.getByText("Outdated: the task changed afterwards")).toBeVisible();
    expect(runs).toBe(0);
  });

  test("a live Antigravity analysis uses the model's native reasoning and requires consent",async({page})=>{
    const {panel}=await openImpact(page,{},"dark");
    await page.setViewportSize({width:420,height:900});
    await page.route("**/api/models/antigravity",route=>route.fulfill({json:[{id:"gemini-helium-low",label:"Gemini Helium (Low)",efforts:[]}]}));
    const calls:Record<string,unknown>[]=[];
    await page.route("**/api/flow/taskImpactAi*",async route=>{
      const action=new URL(route.request().url()).pathname.split("/").pop();
      if(action==="taskImpactAiRun")calls.push(route.request().postDataJSON());
      return route.fulfill({json:preview({simulated:false,providers:[{id:"antigravity",models:null,efforts:[]}]})});
    });
    await panel.getByRole("button",{name:"Analyze with AI"}).click();
    const dialog=page.getByRole("dialog",{name:"Analyze with AI"});
    await dialog.getByLabel("Model").selectOption("gemini-helium-low");
    await expect(dialog.getByLabel("Reasoning level")).toBeDisabled();
    await expect(dialog.getByText("The model or provider default will be used.")).toBeVisible();
    await expect(dialog.getByRole("button",{name:"Run analysis"})).toBeDisabled();
    await dialog.getByRole("checkbox").check();
    await expect(dialog.getByRole("button",{name:"Run analysis"})).toBeEnabled();
    await page.screenshot({path:join(evidence,"impact-ai-antigravity-consent-dark-420.png")});
    await dialog.getByRole("button",{name:"Run analysis"}).click();
    await expect.poll(()=>calls.length).toBe(1);
    expect(calls[0]).toMatchObject({provider:"antigravity",model:"gemini-helium-low",consent:true});
    expect(calls[0]).not.toHaveProperty("effort");
    expect(await dialog.evaluate(el=>el.scrollWidth<=el.clientWidth+1)).toBeTruthy();
  });

  test("the engine refuses an analysis without consent, for another context or for a provider that is not offered, and calls nothing",async()=>{
    // Enabling a provider only lists it as a choice; nothing contacts it.
    const wasOn=(await apiJson<{id:string;enabled:boolean}[]>("/api/providers")).find(p=>p.id==="claude")?.enabled??false;
    expect((await api.fetch("/api/providers",{method:"PUT",data:{id:"claude",enabled:true,selectedModels:null}})).ok()).toBe(true);
    try{
    const board=await apiJson<{columns:{id:string;items:{id:string;title:string;departmentId:string}[]}[]}>("/api/tasks/board");
    const task=board.columns.flatMap(c=>c.items).find(i=>i.title.includes(TITLE))!;
    const body={departmentId:task.departmentId,taskId:task.id};
    const preview=await apiJson<{context:{hash:string;text:string;instructions:string;redactions:number};providers:{id:string}[];simulated:boolean;canRun:boolean;latest:unknown}>("/api/flow/taskImpactAiPreview",{method:"POST",data:body});
    expect(preview.simulated).toBe(true);
    expect(preview.context.hash).toMatch(/^[0-9a-f]{64}$/);
    expect(preview.context.text).toContain(TITLE);
    expect(preview.context.instructions).toContain("read only");
    const refuse=async(data:Record<string,unknown>)=>{const r=await api.fetch("/api/flow/taskImpactAiRun",{method:"POST",data:{...body,...data}});return {status:r.status(),text:(await r.text()).trim()}};
    expect(await refuse({contextHash:preview.context.hash,provider:"claude"}),"no consent flag").toMatchObject({status:400});
    expect(await refuse({contextHash:preview.context.hash,consent:false,provider:"claude"})).toMatchObject({status:400,text:expect.stringContaining("impactAi.noConsent")});
    expect(await refuse({contextHash:"not-the-reviewed-context",consent:true,provider:"claude"})).toMatchObject({status:409,text:expect.stringContaining("impactAi.contextChanged")});
    expect(await refuse({contextHash:preview.context.hash,consent:true,provider:"not-a-provider"})).toMatchObject({status:400,text:expect.stringContaining("impactAi.providerUnavailable")});
    const offered=preview.providers.find(p=>p.id==="claude");
    expect(offered,"the provider the user enabled is offered").toBeTruthy();
    if(offered){
      expect(await refuse({contextHash:preview.context.hash,consent:true,provider:offered.id,model:"x",effort:"nonsense"}).then(r=>r.status)).toBe(400);
      // A simulated task answers with a synthetic analysis that went through the same validation and storage.
      const done=await apiJson<{latest:{simulated:boolean;validity:string;provider:string;analysis:{findings:{certainty:string}[]}}}>("/api/flow/taskImpactAiRun",{method:"POST",data:{...body,contextHash:preview.context.hash,consent:true,provider:offered.id}});
      expect(done.latest).toMatchObject({simulated:true,validity:"current",provider:offered.id});
      expect(done.latest.analysis.findings.length).toBeGreaterThan(0);
    }
    }finally{await api.fetch("/api/providers",{method:"PUT",data:{id:"claude",enabled:wasOn,selectedModels:null}}).catch(()=>{})}
  });
});
