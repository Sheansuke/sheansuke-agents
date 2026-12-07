// Run: node --experimental-strip-types --test modules/file-explorer/ui/changes.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {normalizePath,recentChanges,changeFor,RECENT_MS} from "./changes.ts";

const entry=(over:Record<string,unknown>)=>({id:"1",time:1000,departmentId:"d",agentId:"a1",agentName:"Ana",op:"write",path:"C:\\Users\\x\\departments\\d\\outputs\\a.md",outcome:"done",approval:"notNeeded",reasons:[],restorable:false,...over}) as never;

test("normalizePath ignores separators, case, trailing slash and the long-path prefix",()=>{
  assert.equal(normalizePath("\\\\?\\C:\\Users\\X\\Out\\"),"c:/users/x/out");
  assert.equal(normalizePath("C:/Users/X/Out"),"c:/users/x/out");
});

test("only done writes, edits, folders and moves by agents recent enough count",()=>{
  const now=1000+10;
  const list=[
    entry({id:"a"}),
    entry({id:"b",op:"read",path:"C:\\r.txt"}),
    entry({id:"c",outcome:"rejected",path:"C:\\rej.txt"}),
    entry({id:"d",agentId:"user",op:"restore",path:"C:\\u.txt"}),
    entry({id:"e",op:"move",path:"C:\\old.txt",to:"C:\\new.txt",agentName:"Beto"}),
    entry({id:"f",time:1000-RECENT_MS-1,path:"C:\\old-news.txt"}),
    entry({id:"g",op:"delete",path:"C:\\gone.txt"}),
  ];
  const map=recentChanges(list,now);
  assert.deepEqual([...map.keys()].sort(),["c:/new.txt","c:/users/x/departments/d/outputs/a.md"]);
  assert.equal(map.get("c:/new.txt")?.agent,"Beto");
});

test("newest change wins and folders inherit changes from inside",()=>{
  const map=recentChanges([entry({time:900,agentName:"Ana"}),entry({id:"2",time:950,agentName:"Beto"})],1000);
  assert.equal(changeFor(map,"C:\\Users\\x\\departments\\d\\outputs\\a.md",false)?.agent,"Beto");
  assert.equal(changeFor(map,"C:\\Users\\x\\departments\\d\\outputs",true)?.time,950);
  assert.equal(changeFor(map,"C:\\Users\\x\\departments\\d\\out",true),undefined);
  assert.equal(changeFor(map,"C:\\Users\\x\\departments\\d\\outputs",false),undefined);
});
