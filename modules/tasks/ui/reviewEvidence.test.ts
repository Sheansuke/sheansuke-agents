import test from "node:test";
import assert from "node:assert/strict";
import {reviewPath,reviewTargets,reviewDiffs,taskCommandRuns} from "./reviewEvidence.ts";
import type {FileChange} from "./types";
import type {GitDetail} from "../../git";
import type {CommandRun} from "../../agent-commands";

test("matches the nearest checkout, handles moves and excludes undone and folder entries",()=>{
  const files=[
    {path:"C:\\Repo\\src\\A.ts",to:"C:\\Repo\\worktrees\\x\\B.ts",kind:"moved"},
    {path:"C:\\Repo\\ignored",kind:"edited",undone:true},
    {path:"C:\\Repo\\folder",kind:"folder"},
    {path:"C:\\Repository\\outside",kind:"edited"},
  ] as FileChange[];
  const targets=reviewTargets(files,[{id:"main",root:"C:/Repo"},{id:"tree",root:"C:/Repo/worktrees/x"}]);
  assert.deepEqual([...targets.get("main")!],["c:/repo/src/a.ts"]);
  assert.deepEqual([...targets.get("tree")!],["c:/repo/worktrees/x/b.ts"]);
  assert.equal(reviewPath("/Repo/A.ts"),"/Repo/A.ts");
});

test("only requests status-listed paths, keeping Git sides separate",()=>{
  const detail={id:"r",root:"C:/Repo",staged:[{path:"src/A.ts"}],unstaged:[{path:"src/A.ts"},{path:"other.ts"}],untracked:[],conflicts:[]} as GitDetail;
  assert.deepEqual(reviewDiffs(detail,new Set(["c:/repo/src/a.ts"])).map(d=>[d.side,d.path]),[["staged","src/A.ts"],["unstaged","src/A.ts"]]);
});

test("command evidence belongs to both the department and the flow",()=>{
  const runs=[{id:"a",departmentId:"d",flowId:"f"},{id:"b",departmentId:"d",flowId:"other"},{id:"c",departmentId:"other",flowId:"f"},{id:"d",departmentId:"d",flowId:null}] as CommandRun[];
  assert.deepEqual(taskCommandRuns(runs,"d","f").map(r=>r.id),["a"]);
});
