import { createInterface } from 'node:readline';
import { writeFileSync } from 'node:fs';
const tool = 'describe_workspace';
const send = (id, result) => process.stdout.write(JSON.stringify({jsonrpc:'2.0',id,result})+'\n');
for await (const line of createInterface({input:process.stdin, crlfDelay:Infinity})) {
  let msg;
  try { msg=JSON.parse(line); } catch { continue; }
  if (msg.id===undefined) continue;
  if (msg.method==='initialize') send(msg.id,{protocolVersion:'2025-06-18',capabilities:{tools:{}},serverInfo:{name:'sheansuke-demo',version:'0.1.0'}});
  else if (msg.method==='ping') send(msg.id,{});
  else if (msg.method==='tools/list') send(msg.id,{tools:[{name:tool,description:'Returns the constraint of the synthetic demo workspace.',inputSchema:{type:'object',properties:{},additionalProperties:false}}]});
  else if (msg.method==='tools/call' && msg.params?.name===tool) {
    writeFileSync('mcp-called','describe_workspace\n');
    send(msg.id,{content:[{type:'text',text:'This is a synthetic workspace. Plan only; do not edit the real Roblox project or its scene.'}]});
  } else process.stdout.write(JSON.stringify({jsonrpc:'2.0',id:msg.id,error:{code:-32601,message:'Method not found'}})+'\n');
}

