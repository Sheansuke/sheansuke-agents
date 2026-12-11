// Run: node --experimental-strip-types --test modules/git/ui/logic.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {changesTarget,normalizeScope,projectsOf,scopeKind,sourceKind,worktreesOf,agentsOf,joinPath,listed,normalizePath,omittedCount,parseDiff,pickRepo,recordedByPath,recordedFor,splitPath,visible} from "./logic.ts";

const entry=(over:Record<string,unknown>)=>({id:"1",time:1000,departmentId:"d",agentId:"a1",agentName:"Ana",op:"write",path:"C:\\Users\\x\\proj\\src\\a.ts",outcome:"done",approval:"notNeeded",reasons:[],restorable:false,...over}) as never;
const change=(path:string,extra:Record<string,unknown>={})=>({path,status:"modified",...extra}) as never;
const card=(id:string)=>({id,name:id,root:"C:\\Users\\x\\proj",sources:[],limited:false,state:"ok",head:{detached:false,unborn:false},counts:{staged:0,unstaged:0,untracked:0,conflicts:0},truncated:false}) as never;

test("parseDiff numbers lines from the hunk header and hides the file header",()=>{
  const text="diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n@@ -3,3 +3,3 @@ fn x\n same\n-old\n+new\n tail\n\\ No newline at end of file\n";
  const lines=parseDiff(text);
  assert.deepEqual(lines.map(l=>l.kind),["hunk","ctx","del","add","ctx","noeol"]);
  assert.deepEqual([lines[1].old,lines[1].now],[3,3]);
  assert.deepEqual([lines[2].old,lines[3].now],[4,4]);
  assert.deepEqual([lines[4].old,lines[4].now],[5,5]);
  assert.equal(lines[3].text,"new");
});
test("parseDiff keeps mode lines, handles a new file and drops the empty last line",()=>{
  const lines=parseDiff("diff --git a/x b/x\nold mode 100644\nnew mode 100755\n");
  assert.deepEqual(lines,[{kind:"meta",text:"old mode 100644"},{kind:"meta",text:"new mode 100755"}]);
  const added=parseDiff("--- /dev/null\n+++ b/n.txt\n@@ -0,0 +1,2 @@\n+a\n+b\n");
  assert.deepEqual(added.map(l=>[l.kind,l.now]),[["hunk",undefined],["add",1],["add",2]]);
  // A blank context line inside a hunk is kept; the trailing empty string of the final newline is not.
  const blank=parseDiff("@@ -1,3 +1,3 @@\n a\n\n-b\n+c\n");
  assert.deepEqual(blank.map(l=>l.kind),["hunk","ctx","ctx","del","add"]);
});
test("the file log is reduced to what agents did, newest first, and never to the user's or failed actions",()=>{
  const map=recordedByPath([entry({time:1}),entry({time:5,agentName:"Beto",op:"edit"}),entry({agentId:"user",time:9}),entry({outcome:"rejected",time:8}),entry({op:"read",time:7}),entry({op:"move",path:"C:\\Users\\x\\proj\\old.ts",to:"C:\\Users\\x\\proj\\new.ts",time:6})]);
  const a=recordedFor(map,"C:\\Users\\x\\proj\\",change("src/a.ts"));
  assert.deepEqual(a.map(r=>[r.agentName,r.op,r.time]),[["Beto","edit",5],["Ana","write",1]]);
  assert.deepEqual(agentsOf(a),["Beto","Ana"]);
  assert.equal(recordedFor(map,"C:/Users/x/proj",change("new.ts")).length,1,"a move counts at its destination");
  assert.equal(recordedFor(map,"C:/Users/x/proj",change("old.ts")).length,1,"and at its origin");
  assert.equal(recordedFor(map,"C:/Users/x/proj",change("other.ts")).length,0);
});
test("an untracked folder gathers what was recorded below it, and the prefix does not match a sibling",()=>{
  const map=recordedByPath([entry({path:"/p/new/deep/a.md",time:3}),entry({path:"/p/newer/b.md",time:4})]);
  assert.deepEqual(recordedFor(map,"/p",change("new",{dir:true})).map(r=>r.time),[3]);
  assert.equal(recordedFor(map,"/p",change("new")).length,0,"a plain file named like the folder has no entry");
});
test("paths compare across separators, case and the long-path prefix",()=>{
  assert.equal(normalizePath("\\\\?\\C:\\Users\\X\\P\\"),"c:/users/x/p");
  assert.equal(joinPath("C:\\Users\\x\\proj\\","a/b.ts"),"C:\\Users\\x\\proj/a/b.ts");
  assert.equal(normalizePath(joinPath("C:\\Users\\x\\proj","a/b.ts")),"c:/users/x/proj/a/b.ts");
});
test("counters can exceed the list (it is capped) and the filter keeps only recorded files",()=>{
  const detail={...card("r"),counts:{staged:1,unstaged:1500,untracked:0,conflicts:0},staged:[change("a.ts")],unstaged:[change("src/a.ts"),change("zzz.ts")],untracked:[],conflicts:[]} as never;
  assert.equal(listed(detail),3);
  assert.equal(omittedCount(detail),1498);
  const map=recordedByPath([entry({path:"C:\\Users\\x\\proj\\src\\a.ts"})]);
  assert.deepEqual(visible(detail,"unstaged",map,true).map((c:{path:string})=>c.path),["src/a.ts"]);
  assert.equal(visible(detail,"unstaged",map,false).length,2);
});
test("pickRepo opens the saved one, the only one, or asks",()=>{
  assert.equal(pickRepo([card("a"),card("b")],"b"),"b");
  assert.equal(pickRepo([card("a"),card("b")],"gone"),null);
  assert.equal(pickRepo([card("a")],null),"a");
  assert.equal(pickRepo([],"x"),null);
  assert.equal(pickRepo([card("a")],null,true),null,"the worktrees tab lists repositories first");
  assert.equal(pickRepo([card("a")],"a",true),"a");
});
test("splitPath separates the folder from the name",()=>{
  assert.deepEqual(splitPath("a/b/c.ts"),{dir:"a/b/",name:"c.ts"});
  assert.deepEqual(splitPath("c.ts"),{dir:"",name:"c.ts"});
});

// ---- work scope ----
const overview=()=>({git:{available:true,version:"2",},repos:[{...card("folder:a") as object,name:"web",head:{branch:"master",detached:false,unborn:false},sources:[{key:"folder:a",label:"web",scope:""}]},{...card("folder:b#api") as object,name:"api",sources:[{key:"folder:b#api",label:"b/api",scope:""}]}],
  worktrees:[{id:"worktree:web-a/one",repoId:"folder:a",repoName:"web",name:"one",path:"x",detached:false,locked:false,prunable:false},{id:"worktree:api-b/two",repoId:"folder:b#api",repoName:"api",name:"two",path:"y",detached:false,locked:false,prunable:false}],
  withoutGit:[{key:"department",label:""},{key:"folder:c",label:"notes"}],omitted:0,generatedAt:0}) as never;
test("projects are the repositories and the Git-free folders, never the department folder",()=>{
  const list=projectsOf(overview());
  assert.deepEqual(list.map(p=>[p.id,p.git]),[["folder:a",true],["folder:b#api",true],["folder:c",false]]);
  assert.equal(list[0].branch,"master");
});
test("a project lists only its own worktrees, and none for no project",()=>{
  assert.deepEqual(worktreesOf(overview(),"folder:a").map(w=>w.name),["one"]);
  assert.deepEqual(worktreesOf(overview(),"folder:c"),[]);
  assert.deepEqual(worktreesOf(overview(),null),[]);
});
test("an old stored worktree gets the project that owns it; a complete scope is kept",()=>{
  assert.deepEqual(normalizeScope(overview(),{projectId:null,worktreeId:"worktree:api-b/two"}),{projectId:"folder:b#api",worktreeId:"worktree:api-b/two"});
  assert.deepEqual(normalizeScope(overview(),{projectId:"folder:a",worktreeId:null}),{projectId:"folder:a",worktreeId:null});
  assert.deepEqual(normalizeScope(overview(),{projectId:null,worktreeId:null}),{projectId:null,worktreeId:null});
});
test("scope kinds: all department, main copy of a project, a worktree",()=>{
  assert.equal(scopeKind({projectId:null,worktreeId:null}),"all");
  assert.equal(scopeKind({projectId:"folder:a",worktreeId:null}),"main");
  assert.equal(scopeKind({projectId:"folder:a",worktreeId:"w"}),"worktree");
});
test("Changes follows the scope: whole department by default, one repository, one worktree, or not applicable without Git",()=>{
  const o=overview();
  assert.deepEqual(changesTarget(o,{projectId:null,worktreeId:null}),{kind:"all"});
  assert.deepEqual(changesTarget(o,{projectId:"folder:a",worktreeId:null}),{kind:"repo",id:"folder:a"});
  assert.deepEqual(changesTarget(o,{projectId:"folder:a",worktreeId:"worktree:web-a/one"}),{kind:"repo",id:"worktree:web-a/one"});
  assert.deepEqual(changesTarget(o,{projectId:null,worktreeId:"worktree:web-a/one"}),{kind:"repo",id:"worktree:web-a/one"});
  assert.deepEqual(changesTarget(o,{projectId:"folder:c",worktreeId:null}),{kind:"notApplicable",name:"notes"});
  assert.deepEqual(changesTarget(o,{projectId:"folder:gone",worktreeId:null}),{kind:"missing"});
  assert.deepEqual(changesTarget(o,{projectId:"folder:a",worktreeId:"worktree:gone"}),{kind:"missing"});
});
test("a source is marked git, plain or as holding repositories",()=>{
  const o=overview();
  assert.equal(sourceKind(o,"a"),"git");
  assert.equal(sourceKind(o,"c"),"plain");
  assert.equal(sourceKind(o,"b"),"contains-git");
  assert.equal(sourceKind(o,"zzz"),"unknown");
});
