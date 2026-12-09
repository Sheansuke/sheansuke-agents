import {test} from "node:test";
import assert from "node:assert/strict";
import {checkDroppedZip,checkSkill,choiceProblems,defaultChoices,deliverySummary,formatBytes,parseBudgetInput,freeName,hasExecutables,MAX_ZIP_BYTES,originKind,problemsByOrigin,resources,suggestSkillName,validSkillName,type AgentSkill,type ImportPreview} from "./rules.ts";

const limits={maxDescription:1024,maxBody:12000};

test("names follow the Agent Skills rules, like the engine",()=>{
  for(const ok of ["review","code-review","pdf2text","a","x".repeat(64)])assert.ok(validSkillName(ok),ok);
  for(const bad of ["","Review","code_review","-review","review-","code--review","revisión","two words","../x","x".repeat(65)])assert.ok(!validSkillName(bad),bad);
});

test("a valid name is suggested from free text",()=>{
  assert.equal(suggestSkillName("Revisar PRs rápido"),"revisar-prs-rapido");
  assert.equal(suggestSkillName("  --Ñandú__2-- "),"nandu-2");
  assert.ok(validSkillName(suggestSkillName("x ".repeat(80))));
});

test("each field reports its own problem",()=>{
  assert.deepEqual(checkSkill({name:"review",description:"Reviews code.",body:"Steps"},limits,[]),{});
  assert.deepEqual(checkSkill({name:"Bad",description:" ",body:"\n"},limits,[]),{name:"invalidName",description:"descriptionRequired",body:"bodyRequired"});
  assert.deepEqual(checkSkill({name:"review",description:"d".repeat(1025),body:"😀".repeat(12001)},limits,["review"]),{name:"nameTaken",description:"descriptionTooLong",body:"bodyTooLong"});
  assert.deepEqual(checkSkill({name:"ok",description:"d",body:"😀".repeat(12000)},limits,[]),{},"emoji count once, like the engine");
});

const preview=(skills:Partial<ImportPreview["skills"][number]>[]):ImportPreview=>({token:"t",owner:"agent:a",ignored:0,freeSlots:30,
  skills:skills.map((s,i)=>({index:i,folder:"",name:"x",description:"d",chars:1,files:{list:[],truncated:false},problem:null,needsRename:false,conflict:false,...s}))});

test("imports start with a safe choice for each skill",()=>{
  const p=preview([{name:"pdf"},{name:"docx",conflict:true},{name:"My Skill",needsRename:true},{name:"long",problem:"skill.bodyTooLong"},{name:"pdf"}]);
  assert.deepEqual(defaultChoices(p,["docx"]),[
    {index:0,action:"import"},{index:1,action:"rename",name:"docx-2"},{index:2,action:"rename",name:"my-skill"},{index:3,action:"skip"},{index:4,action:"rename",name:"pdf-2"}]);
  assert.equal(freeName("pdf",["pdf-2","pdf-3"]),"pdf-4");
  assert.ok(validSkillName(freeName("x".repeat(64),[])));
});

test("choices that would overwrite or collide are flagged, replace is explicit",()=>{
  const p=preview([{name:"pdf",conflict:true},{name:"a"},{name:"b"}]);
  assert.deepEqual(choiceProblems(p,[{index:0,action:"import"},{index:1,action:"rename",name:"same"},{index:2,action:"rename",name:"same"}],["pdf"]),{0:"nameTaken",2:"importDuplicate"});
  assert.deepEqual(choiceProblems(p,[{index:0,action:"replace"},{index:1,action:"rename",name:"Bad"},{index:2,action:"skip"}],["pdf"]),{1:"invalidName"});
});

test("resources and scripts are told apart from SKILL.md",()=>{
  const files={list:[{path:"SKILL.md",bytes:10,executable:false},{path:"scripts/run.py",bytes:2048,executable:true}],truncated:false};
  assert.deepEqual(resources(files).map(f=>f.path),["scripts/run.py"]);
  assert.ok(hasExecutables(files)&&!hasExecutables(undefined));
  assert.equal(formatBytes(12,"en"),"12 B");
  assert.equal(formatBytes(2048,"en"),"2 KB");
  assert.equal(formatBytes(1.5*1024*1024,"en"),"1.5 MB");
});

test("problems are grouped by place in resolution order",()=>{
  const groups=problemsByOrigin([{folder:"D:\\gone",code:"skill.folderMissing",origin:"folder:f1"},{folder:"x",code:"skill.missingSkillFile",origin:"department"},{folder:"y",code:"skill.notUtf8"}]);
  assert.deepEqual(groups.map(([key,list])=>[key,list.length]),[["agent",1],["department",1],["folder:f1",1]]);
  assert.equal(originKind("folder:abc"),"folder");
  assert.equal(originKind("department"),"department");
});

test("a drop must be exactly one .zip within the size limit",()=>{
  assert.equal(checkDroppedZip([]),"none");
  assert.equal(checkDroppedZip([{name:"a.zip",size:1},{name:"b.zip",size:1}]),"many");
  assert.equal(checkDroppedZip([{name:"notes.md",size:1}]),"notZip");
  assert.equal(checkDroppedZip([{name:"zip",size:1}]),"notZip");
  assert.equal(checkDroppedZip([{name:"SKILLS.ZIP",size:MAX_ZIP_BYTES}]),"ok");
  assert.equal(checkDroppedZip([{name:"big.zip",size:MAX_ZIP_BYTES+1}]),"tooBig");
});

const skill=(name:string,status:AgentSkill["status"],delivery:AgentSkill["delivery"]):AgentSkill=>({name,description:"d",origin:{kind:"agent"},originKey:"agent",status,shadowedBy:null,chars:10,delivery});

test("every active skill shows up in exactly one delivery list, switched-off ones in none",()=>{
  const summary=deliverySummary([skill("a","active","full"),skill("b","active","catalogOnly"),skill("c","active","omitted"),skill("d","active","full"),skill("e","disabled",null),skill("f","shadowed",null)]);
  assert.deepEqual(summary,{full:["a","d"],catalogOnly:["b"],omitted:["c"]});
  assert.deepEqual(deliverySummary([]),{full:[],catalogOnly:[],omitted:[]});
});

test("the limit field accepts whole numbers in range, like the engine, and nothing else",()=>{
  const limits={min:1000,max:200000};
  assert.equal(parseBudgetInput("16000",limits),16000);
  assert.equal(parseBudgetInput(" 24.000 ",limits),24000);
  assert.equal(parseBudgetInput("24,000",limits),24000);
  assert.equal(parseBudgetInput("1000",limits),1000);
  assert.equal(parseBudgetInput("200000",limits),200000);
  for(const bad of ["","abc","999","200001","-5","1e5","12k","0","99999999999"])assert.equal(parseBudgetInput(bad,limits),null,bad);
});
