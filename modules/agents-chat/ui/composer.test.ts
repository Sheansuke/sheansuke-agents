// Run: node --experimental-strip-types --test modules/agents-chat/ui/composer.test.ts
import {test} from "node:test";
import assert from "node:assert/strict";
import {parseChat,findMentions,mentionAtCaret,insertMention,ERROR_MENTION,ERROR_MANY,ERROR_UNKNOWN,ERROR_LENGTH} from "./composer.ts";

const agents=["id-jean","id-ana"];
const names={"id-jean":"jean","id-ana":"ana"};
const parse=(draft:string,fixed?:string)=>parseChat(draft,null,{"id-jean":"gpt"},{},agents,names,fixed);

test("mention at the start: routed and removed from the text",()=>{
  assert.deepEqual(parse("@jean hola, ¿qué tal?"),{agent:"id-jean",model:"gpt",effort:undefined,text:"hola, ¿qué tal?"});
});
test("mention in the middle: routed and the whole message is sent",()=>{
  assert.deepEqual(parse("revisa esto @Ana por favor"),{agent:"id-ana",model:undefined,effort:undefined,text:"revisa esto @Ana por favor"});
});
test("mention at the end, with or without punctuation",()=>{
  assert.equal((parse("dskadas @jean") as {agent:string}).agent,"id-jean");
  assert.equal((parse("¿lo ves, @ana?") as {agent:string}).agent,"id-ana");
  assert.equal((parse("línea uno\n@jean") as {agent:string}).agent,"id-jean");
});
test("an email or a word glued to @ is not a mention",()=>{
  assert.deepEqual(parse("escribe a jean@empresa.com"),{error:ERROR_MENTION});
  assert.deepEqual(parse("x@ana hola"),{error:ERROR_MENTION});
  assert.deepEqual(findMentions("correo ana@x.com y @jean",agents,names).agents,["id-jean"]);
});
test("several mentions: same agent counts once, different agents are refused",()=>{
  assert.equal((parse("@jean mira esto @jean") as {agent:string}).agent,"id-jean");
  assert.deepEqual(parse("@jean y @ana, opinad"),{error:ERROR_MANY});
});
test("no mention, unknown agent and empty text",()=>{
  assert.deepEqual(parse("hola a todos"),{error:ERROR_MENTION});
  assert.deepEqual(parse("hola @pedro"),{error:ERROR_UNKNOWN});
  assert.deepEqual(parse("@jean"),{error:ERROR_LENGTH});
  assert.equal((parse("hola @pedro y @ana") as {agent:string}).agent,"id-ana","unknown @words are ignored when an agent is mentioned");
});
test("private chat needs no mention and ignores other mentions",()=>{
  assert.deepEqual(parse("hola sin mención","id-ana"),{agent:"id-ana",model:undefined,effort:undefined,text:"hola sin mención"});
  assert.equal((parse("@ana hola","id-ana") as {text:string}).text,"hola");
  assert.deepEqual(parse("pregúntale a @jean","id-ana"),{agent:"id-ana",model:undefined,effort:undefined,text:"pregúntale a @jean"});
});
test("model chosen with the picker still applies",()=>{
  const r=parseChat("@jean hola",{agent:"id-jean",id:"o3",effort:"high"},{},{},agents,names);
  assert.deepEqual(r,{agent:"id-jean",model:"o3",effort:"high",text:"hola"});
  // the mention can be anywhere
  assert.deepEqual(parseChat("hola @jean, ¿puedes?",{agent:"id-jean",id:"o3"},{},{},agents,names),{agent:"id-jean",model:"o3",effort:undefined,text:"hola @jean, ¿puedes?"});
  // private chat: selection for that agent applies, one for another agent is ignored
  assert.deepEqual(parseChat("hola",{agent:"id-jean",id:"o3",effort:"low"},{"id-jean":"gpt"},{},agents,names,"id-jean"),{agent:"id-jean",model:"o3",effort:"low",text:"hola"});
  assert.deepEqual(parseChat("hola",{agent:"id-ana",id:"o3"},{"id-jean":"gpt"},{},agents,names,"id-jean"),{agent:"id-jean",model:"gpt",effort:undefined,text:"hola"});
  assert.deepEqual(parseChat("@jean hola @ana",{agent:"id-jean",id:"o3"},{},{},agents,names),{error:ERROR_MANY});
});
test("suggestions open at the caret and insert the name there",()=>{
  assert.deepEqual(mentionAtCaret("dskadas @je",11),{start:8,query:"je"});
  assert.equal(mentionAtCaret("mail ana@x",10),null);
  assert.deepEqual(insertMention("dskadas @je",11,"jean"),{draft:"dskadas @jean ",caret:14});
  assert.deepEqual(insertMention("hola @ mundo",6,"ana"),{draft:"hola @ana mundo",caret:10});
  assert.deepEqual(insertMention("",0,"ana"),{draft:"@ana ",caret:5});
});

import {tokenize} from "./composer.ts";
const kinds=(text:string,o={})=>tokenize(text,agents,names,o).map(s=>[s.kind,s.text]);
test("tokenizer: mention at the start, middle and end",()=>{
  assert.deepEqual(kinds("@jean hola"),[["mention","@jean"],["plain"," hola"]]);
  assert.deepEqual(kinds("hola @Ana, ¿vale?"),[["plain","hola "],["mention","@Ana"],["plain",", ¿vale?"]]);
  assert.deepEqual(kinds("dskadas @jean"),[["plain","dskadas "],["mention","@jean"]]);
  assert.equal(tokenize("@jean",agents,names)[0].agent,"id-jean");
});
test("tokenizer: emails are plain, unknown names and a second agent are invalid",()=>{
  assert.deepEqual(kinds("jean@x.com"),[["plain","jean@x.com"]]);
  assert.deepEqual(kinds("hola @pedro"),[["plain","hola "],["invalid","@pedro"]]);
  assert.deepEqual(kinds("@jean y @ana y @jean"),[["mention","@jean"],["plain"," y "],["invalid","@ana"],["plain"," y "],["mention","@jean"]]);
});
test("tokenizer: agrees with parseChat on the recipient",()=>{
  for(const text of ["@jean hola","hola @ana","x @pedro @jean fin","@jean y @ana"]){
    const first=tokenize(text,agents,names).find(s=>s.kind==="mention")?.agent;
    const parsed=parse(text);
    const many=tokenize(text,agents,names).some(s=>s.kind==="invalid"&&agents.some(id=>`@${names[id as keyof typeof names]}`===s.text.toLowerCase()));
    if("agent" in parsed)assert.equal(first,parsed.agent,text);else assert.ok(!first||many,text);
  }
});
test("tokenizer: #refs, model prefix agent and private chat",()=>{
  assert.deepEqual(kinds("mira #src/main.rs ya"),[["plain","mira "],["ref","#src/main.rs"],["plain"," ya"]]);
  assert.deepEqual(kinds("issue#3"),[["plain","issue#3"]]);
  assert.deepEqual(kinds("y @ana",{initial:"id-jean"}),[["plain","y "],["invalid","@ana"]]);
  assert.deepEqual(kinds("@ana dile a @jean",{fixedAgent:"id-ana"}),[["mention","@ana"],["plain"," dile a @jean"]]);
});

import {buildQuote,withQuote,splitQuote,findMentions as mentions} from "./composer.ts";
test("quote: markdown lines with attribution and no @",()=>{
  assert.equal(buildQuote("hola\r\n\r\nadiós","@Jean dijo:"),"> Jean dijo:\n> hola\n>\n> adiós\n");
});
test("quote: mentions inside a quote never add a recipient",()=>{
  const draft=buildQuote("pregunta a @ana y @jean","Jean dijo:")+"\n@jean ¿qué opinas?";
  assert.deepEqual(mentions(draft,agents,names).agents,["id-jean"]);
  assert.equal((parse(draft) as {agent:string}).agent,"id-jean");
  assert.ok(tokenize(draft,agents,names).every(s=>s.kind!=="invalid"),"no red highlight inside the quote");
  assert.deepEqual(parse(buildQuote("dile a @ana","Jean dijo:")+"\nresúmelo"),{error:ERROR_MENTION});
});
test("quote bar: the quote travels as a block before the user's text",()=>{
  const q={author:"Jean",attribution:"Jean dijo:",text:"línea 1\nlínea 2"};
  assert.equal(withQuote(q,"@ana ¿qué opinas?"),"> Jean dijo:\n> línea 1\n> línea 2\n\n@ana ¿qué opinas?");
  assert.equal(withQuote(null,"hola"),"hola");
  assert.ok(withQuote({...q,text:"x".repeat(2000)},"hola").includes("x…"),"long quotes are shortened");
});
test("quote bar: recipient comes only from the user's text",()=>{
  const q={author:"Jean",attribution:"Jean dijo:",text:"dile a @ana y a @pedro"};
  const typed="@jean resúmelo";
  const parsed=parse(typed) as {agent:string;text:string};
  assert.equal(parsed.agent,"id-jean");
  const sent=withQuote(q,parsed.text);
  assert.deepEqual(mentions(sent,agents,names).agents,[],"mentions inside the sent quote are ignored");
  assert.ok(tokenize(sent,agents,names).every(s=>s.kind==="plain"||s.kind==="ref"));
});
test("splitQuote: new and old stored messages",()=>{
  assert.deepEqual(splitQuote("> Jean dijo:\n> a\n>\n> b\n\nhola @ana"),{attribution:"Jean dijo:",quoted:"a\n\nb",body:"hola @ana"});
  assert.deepEqual(splitQuote("> solo cita\nresto"),{attribution:null,quoted:"solo cita",body:"resto"});
  assert.equal(splitQuote("sin cita > no"),null);
});

// "#" references (B.4)
import {findReferences,referenceAtCaret,insertReference,formatReference,MAX_REFERENCES} from "./composer.ts";
test("references: plain, quoted with spaces, trailing punctuation and quotes are read the same way everywhere",()=>{
  assert.deepEqual(findReferences("mira #resources/brief.md y #\"resources/mi archivo.txt\", gracias"),["resources/brief.md","resources/mi archivo.txt"]);
  assert.deepEqual(findReferences("¿ves #outputs/plan.md? y (#src/main.rs)."),["outputs/plan.md"],"punctuation at the end is not part of the path; a # glued to ( is not a reference");
  assert.deepEqual(findReferences("#a.md #A.md #a.md"),["a.md"],"repeated references count once");
  assert.deepEqual(findReferences("# Título\n## sub\ncorreo a#b y issue#3"),[],"markdown headings and glued # are not references");
  assert.deepEqual(findReferences("> Jean dijo:\n> usa #resources/x.md\n\nvale #outputs"),["outputs"],"quotes never add references");
  assert.deepEqual(findReferences("carpeta #resources/"),["resources/"]);
});
test("references: tokenizer marks valid, missing and pending references and keeps the exact text",()=>{
  const text="@jean lee #resources/brief.md y #nada.md";
  const segments=tokenize(text,["j"],{j:"jean"},{refs:ref=>ref==="nada.md"?"missing":"valid"});
  assert.equal(segments.map(s=>s.text).join(""),text,"the mirror keeps the same characters");
  assert.deepEqual(segments.filter(s=>s.ref).map(s=>[s.kind,s.ref]),[["ref","resources/brief.md"],["refMissing","nada.md"]]);
  assert.equal(tokenize("#x",[],{}).find(s=>s.ref)?.kind,"ref","unchecked references stay neutral");
  const quoted=tokenize('ver #"a b/c d.txt"',[],{});
  assert.deepEqual(quoted.filter(s=>s.ref).map(s=>[s.text,s.ref]),[['#"a b/c d.txt"',"a b/c d.txt"]]);
});
test("references: caret detection, insertion with quotes and entering folders",()=>{
  assert.deepEqual(referenceAtCaret("hola #res",9),{start:5,query:"res",quoted:false});
  assert.deepEqual(referenceAtCaret('#"mi ar',7),{start:0,query:"mi ar",quoted:true});
  assert.equal(referenceAtCaret("a#b",3),null);
  assert.equal(referenceAtCaret("> cita #x",9),null,"not inside a quote");
  assert.deepEqual(insertReference("hola #bri resto",9,"resources/brief.md"),{draft:"hola #resources/brief.md resto",caret:25});
  assert.equal(insertReference("#mi",3,"resources/mi archivo.txt").draft,'#"resources/mi archivo.txt" ');
  assert.equal(insertReference("#res",4,"resources",true).draft,"#resources/");
  assert.equal(insertReference('#"mi',4,"mi carpeta",true).draft,'#"mi carpeta/');
  assert.equal(insertReference('#"mi carpeta/do"',15,"mi carpeta/doc 1.md").draft,'#"mi carpeta/doc 1.md" ',"the closing quote is replaced, not doubled");
  for(const ref of ["resources/brief.md","a b.md","ends.","x#y","dir/"]){assert.deepEqual(findReferences(formatReference(ref)+" fin"),[ref],ref)}
  assert.equal(MAX_REFERENCES,10);
});

import {cleanAgentName,validAgentName,agentHandle,sameAgentName,freeAgentName} from "./composer.ts";
test("agent names are free labels and mentions use their handle",()=>{
  assert.equal(cleanAgentName("  director   visual "),"director visual");
  for(const ok of ["director visual","el pepe 2","Ñandú","ana_dev","qa-bot","a"])assert.ok(validAgentName(ok),ok);
  for(const bad of [""," ","x".repeat(25),"ana@dev","hola.mundo","a/b"])assert.ok(!validAgentName(bad),bad);
  assert.ok(validAgentName("tab\tok"),"blanks are collapsed to one space");
  assert.equal(agentHandle("Director Visual"),"director_visual");
  assert.ok(sameAgentName("director visual","Director_Visual"));
  assert.equal(freeAgentName("el pepe",n=>n==="el pepe"),"el pepe 2");
  assert.equal(freeAgentName("ana",n=>n==="ana"),"ana_2");
  const names={a:"Director Visual",b:"Ñandú",c:"ana"};
  assert.deepEqual(findMentions("hola @director_visual, ¿y @ñandú?",["a","b","c"],names),{agents:["a","b"],unknown:[]});
  assert.deepEqual(insertMention("hola @dir",9,"Director Visual"),{draft:"hola @director_visual ",caret:22});
  const parsed=parseChat("@director_visual haz el logo",null,{},{},["a","c"],names);
  assert.ok(!("error" in parsed)&&parsed.agent==="a"&&parsed.text==="haz el logo");
  assert.equal(tokenize("@ñandú hola",["b"],names)[0].kind,"mention");
});
