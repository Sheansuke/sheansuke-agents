import {test} from "node:test";
import assert from "node:assert/strict";
import {chatMarkdown,parseTime} from "./chatExport.ts";

test("engine times are UTC, ISO times are kept",()=>{
  assert.equal(parseTime("2026-12-06 21:05:09"),Date.UTC(2026,11,6,21,5,9));
  assert.equal(parseTime("2026-12-06T21:05:09.000Z"),Date.UTC(2026,11,6,21,5,9));
  assert.equal(parseTime(undefined),null);
  assert.equal(parseTime("nope"),null);
});
test("each message has author, step, time and its full text",()=>{
  const now=new Date(2026,11,6,22,0).getTime();
  const at=new Date(2026,11,6,21,5);
  const iso=at.toISOString();
  const text=chatMarkdown({title:"Chat general",department:"Estudio",es:true,now,messages:[
    {role:"user",agentName:"guionista",text:"haz un corto",flowId:"f1",createdAt:iso},
    {role:"assistant",agentName:"guionista",provider:"Claude",text:"# Guion\nescena 1\n\nHANDOFF:\nPara el animador: anima\r\n",flowId:"f1",flowStep:1,createdAt:iso},
    {role:"user",agentName:"animador",text:"@animador hola"},
    {role:"assistant",agentName:"animador",text:"error x",failed:true},
  ]});
  assert.match(text,/^# Chat general — Estudio\n\n_Copiado el 2026-12-06 22:00 · 4 mensajes_\n/);
  assert.match(text,/\*\*Tú → Flujo\*\* · 2026-12-06 21:05\n\nhaz un corto\n/);
  assert.match(text,/\*\*@guionista \(Claude\)\*\* · paso 1 · 2026-12-06 21:05\n\n# Guion\nescena 1\n\nHANDOFF:\nPara el animador: anima\n/,"handoff instructions are included");
  assert.match(text,/\*\*Tú → @animador\*\*\n\n@animador hola\n/);
  assert.match(text,/\*\*@animador\*\* · _falló_\n\nerror x\n$/);
});
import {chatFileName} from "./chatExport.ts";
test("download file name",()=>{
  assert.equal(chatFileName("Chat general · Guión del corto",new Date(2026,11,6,21,5).getTime()),"chat-chat-general-guion-del-corto-2026-12-06_21-05.md");
  assert.equal(chatFileName("@@@",new Date(2026,0,2,3,4).getTime()),"chat-chat-2026-01-02_03-04.md");
});
