import test from "node:test";
import assert from "node:assert/strict";
import {groupDependents,impactEligible,impactNodes,impactSummary,resolveSelection,shortPath} from "./impactView.ts";
import type {FileChange,ImpactFile,TaskImpact} from "./types";

const scan={complete:true,reason:null,scanned:3,skipped:0,roots:1} as TaskImpact["scan"];
const file=(state:ImpactFile["state"],deps:ImpactFile["dependencies"]=[]):ImpactFile=>({path:"/p/"+state+".ts",state,dependencies:deps,dependenciesTruncated:false});
const dep=(resolution:"resolved"|"notFound"|"blocked")=>({specifier:"./x",resolution,line:1,text:"import x from './x'",alsoChanged:false});
const impact=(over:Partial<TaskImpact>):TaskImpact=>({files:[],omittedFiles:0,dependents:[],scan,supported:["ts"],...over});

test("only current, non-folder entries count as files to analyse",()=>{
  const files=[{kind:"edited",undone:false},{kind:"folder",undone:false},{kind:"created",undone:true},{kind:"moved",undone:false}] as FileChange[];
  assert.equal(impactEligible(files),2);
  assert.equal(impactEligible([]),0);
});

test("a positive result separates observed imports, unresolved ones and possible impact",()=>{
  const d=[{path:"/p/user.ts",specifier:"./a",line:4,text:"import a from './a'",imports:"/p/a.ts"}];
  const s=impactSummary(impact({files:[file("analyzed",[dep("resolved"),dep("notFound"),dep("blocked")]),file("unsupported"),file("missing")],dependents:d}));
  assert.deepEqual({observed:s.observed,unresolved:s.unresolved,dependents:s.dependents,analyzed:s.analyzed,unsupported:s.unsupported,unavailable:s.unavailable,empty:s.empty},
    {observed:1,unresolved:2,dependents:1,analyzed:1,unsupported:1,unavailable:1,empty:null});
});

test("absent data is named: no files, nothing readable and no relations are different results",()=>{
  assert.equal(impactSummary(impact({})).empty,"noFiles");
  assert.equal(impactSummary(impact({files:[file("unsupported"),file("sensitive")]})).empty,"nothingReadable");
  assert.equal(impactSummary(impact({files:[file("analyzed")]})).empty,"noRelations");
  const stylesheetOnly=impactSummary(impact({files:[file("unsupported")],dependents:[{path:"/p/b.tsx",specifier:"./a.css",line:1,text:"",imports:"/p/a.css"}]}));
  assert.equal(stylesheetOnly.empty,null,"an unreadable changed file can still have dependents");
});

test("an incomplete search is carried to the screen so that absence is not read as evidence",()=>{
  assert.equal(impactSummary(impact({files:[file("analyzed")],scan:{...scan,complete:false,reason:"depth"}})).searchComplete,false);
  assert.equal(impactSummary(impact({files:[file("analyzed")]})).searchComplete,true);
});

test("dependents are grouped under the changed file they import, in order of appearance",()=>{
  const item=(path:string,imports:string)=>({path,specifier:"./x",line:1,text:"",imports});
  const groups=groupDependents([item("/p/1.ts","/p/b.ts"),item("/p/2.ts","/p/a.ts"),item("/p/3.ts","/p/b.ts")]);
  assert.deepEqual(groups.map(g=>[g.imports,g.items.map(i=>i.path)]),[["/p/b.ts",["/p/1.ts","/p/3.ts"]],["/p/a.ts",["/p/2.ts"]]]);
  assert.deepEqual(groupDependents([]),[]);
});

test("nodes join each changed file with its imports and its importers, matching paths across separators and case",()=>{
  const d=(path:string,imports:string)=>({path,specifier:"./a",line:3,text:"import a",imports});
  const nodes=impactNodes(impact({files:[{...file("analyzed",[dep("resolved")]),path:"C:\\Repo\\src\\A.ts"},file("unsupported")],dependents:[d("/p/u.ts","c:/repo/src/a.ts"),d("/p/v.ts","/p/elsewhere.ts")]}));
  assert.deepEqual(nodes.map(n=>[n.path,n.state,n.imports.length,n.importers.length]),[["C:\\Repo\\src\\A.ts","analyzed",1,1],["/p/unsupported.ts","unsupported",0,0],["/p/elsewhere.ts",null,0,1]]);
  assert.deepEqual(impactNodes(impact({})),[]);
});

test("a selection that no longer exists falls back instead of showing something invented",()=>{
  const nodes=impactNodes(impact({files:[file("analyzed",[dep("resolved")])]}));
  const key=nodes[0].key;
  assert.equal(resolveSelection([],{node:key,relation:null}),null);
  assert.deepEqual(resolveSelection(nodes,null),{node:key,relation:null});
  assert.deepEqual(resolveSelection(nodes,{node:"gone",relation:null}),{node:key,relation:null});
  assert.deepEqual(resolveSelection(nodes,{node:key,relation:{kind:"import",index:5}}),{node:key,relation:null});
  assert.deepEqual(resolveSelection(nodes,{node:key,relation:{kind:"import",index:0}}),{node:key,relation:{kind:"import",index:0}});
  assert.deepEqual(resolveSelection(nodes,{node:key,relation:{kind:"importer",index:0}}),{node:key,relation:null});
});

test("long paths are shortened for narrow panels from either separator",()=>{
  assert.equal(shortPath("C:\\Repo\\src\\ui\\A.tsx"),"…/src/ui/A.tsx");
  assert.equal(shortPath("/a/b/c"),"a/b/c");
  assert.equal(shortPath("A.ts"),"A.ts");
  assert.equal(shortPath(""),"");
});
