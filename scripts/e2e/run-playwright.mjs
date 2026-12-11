import {spawn} from "node:child_process";
import {createServer} from "node:net";
import {dirname,join,resolve} from "node:path";
import {fileURLToPath} from "node:url";

const repo=resolve(dirname(fileURLToPath(import.meta.url)),"../..");
const port=await new Promise((resolvePort,reject)=>{
  const server=createServer();
  server.once("error",reject);
  server.listen(0,"127.0.0.1",()=>{
    const address=server.address();
    if(!address||typeof address==="string")return reject(new Error("Could not reserve a local test port."));
    server.close(error=>error?reject(error):resolvePort(address.port));
  });
});
const cli=join(repo,"node_modules","@playwright","test","cli.js");
const child=spawn(process.execPath,[cli,"test",...process.argv.slice(2)],{
  cwd:repo,
  env:{...process.env,SHEANSUKE_TEST_PORT:String(port)},
  stdio:"inherit",
  shell:false,
});
child.once("error",error=>{console.error("Could not start Playwright:",error.message);process.exitCode=1});
child.once("exit",(code,signal)=>{process.exitCode=code??(signal?1:0)});
