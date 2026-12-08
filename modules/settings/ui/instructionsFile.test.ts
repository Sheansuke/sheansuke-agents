import {test} from "node:test";
import assert from "node:assert/strict";
import {checkDroppedMarkdown,combineInstructions,countText,decodeMarkdown,isMarkdownName} from "./instructionsFile.ts";

const bytes=(text:string)=>new TextEncoder().encode(text);

test("only one Markdown file is accepted, and it must be able to fit",()=>{
  assert.ok(isMarkdownName("rol.md")&&isMarkdownName("ROL.MD")&&isMarkdownName("a.markdown"));
  assert.ok(!isMarkdownName("rol.txt")&&!isMarkdownName("rol.md.exe")&&!isMarkdownName("md"));
  assert.equal(checkDroppedMarkdown([],8000),"none");
  assert.equal(checkDroppedMarkdown([{name:"a.md",size:1},{name:"b.md",size:1}],8000),"many");
  assert.equal(checkDroppedMarkdown([{name:"a.zip",size:1}],8000),"notMarkdown");
  assert.equal(checkDroppedMarkdown([{name:"a.md",size:8000*4+4}],8000),"tooBig");
  assert.equal(checkDroppedMarkdown([{name:"a.md",size:8000*4+3}],8000),"ok");
});

test("the file is decoded as UTF-8 with the engine's text rules",()=>{
  assert.deepEqual(decodeMarkdown(bytes("﻿# Rol\r\nSé breve.\r\n")),{ok:true,text:"# Rol\nSé breve."});
  assert.deepEqual(decodeMarkdown(new Uint8Array([0xff,0xfe,0x41])),{ok:false,reason:"notUtf8"});
  assert.deepEqual(decodeMarkdown(bytes("hola\u0000mundo")),{ok:false,reason:"invalid"});
  assert.deepEqual(decodeMarkdown(bytes("  \n\t ")),{ok:false,reason:"empty"});
  assert.deepEqual(decodeMarkdown(bytes("a\tb\nc")),{ok:true,text:"a\tb\nc"});
});

test("replace or append, counting like the engine",()=>{
  assert.equal(combineInstructions("old","new","replace"),"new");
  assert.equal(combineInstructions("old\n","new","append"),"old\n\nnew");
  assert.equal(combineInstructions("  ","new","append"),"new");
  assert.equal(countText("😀😀\r\n"),2);
});
