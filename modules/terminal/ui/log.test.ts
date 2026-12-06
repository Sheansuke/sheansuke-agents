import {test} from "node:test";
import assert from "node:assert/strict";
import {outputLog,terminalLog,logFileName,stamp} from "./log.ts";

const at=new Date(2026,11,6,21,5,9).getTime();
test("file names say what was exported, in local time, without colons or accents",()=>{
  assert.equal(logFileName("output","Diseño Gráfico",at),"output-diseno-grafico-2026-12-06_21-05-09.log");
  assert.equal(logFileName("terminal","PowerShell 1",at),"terminal-powershell-1-2026-12-06_21-05-09.log");
  assert.equal(logFileName("output","",at),"output-all-2026-12-06_21-05-09.log");
  assert.equal(stamp(at),"2026-12-06 21:05:09");
});
test("Output log: header with scope and warning, one line per entry",()=>{
  const text=outputLog({now:at,es:true,scope:"Estudio",dropped:false,output:[{time:at,text:"[Info] Chat · Ana respondió\nsegunda"}]});
  assert.match(text,/^Sheansuke Agents — Output \(Estudio\) — 1 entrada desde que se abrió la app\nTomado: 2026-12-06 21:05:09 \(hora local\)\. Puede contener secretos/);
  assert.match(text,/\n\n2026-12-06 21:05:09  \[Info\] Chat · Ana respondió segunda\n$/);
  assert.doesNotMatch(text,/Terminal/,"only the selected tab");
  assert.match(outputLog({now:at,es:false,scope:"all",dropped:true,output:[]}),/newest 2,000\)\n\(no entries\)\n$/);
});
test("Terminal log: only that terminal, plain text",()=>{
  const text=terminalLog({now:at,es:true,terminal:{name:"PowerShell 1",shellName:"PowerShell",cwd:"C:\\x",running:false,exitCode:1,text:"PS> dir\r\nfoo"}});
  assert.match(text,/^Sheansuke Agents — Terminal «PowerShell 1» — PowerShell — C:\\x — terminada \(código 1\)\n/);
  assert.match(text,/\n\nPS> dir\nfoo\n$/);
  assert.doesNotMatch(text,/Output/);
  assert.match(terminalLog({now:at,es:false,terminal:{name:"b",shellName:"bash",cwd:"/",running:true,text:"  "}}),/running[\s\S]*\n\n\(empty\)\n$/);
});
