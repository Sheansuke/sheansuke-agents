import {spawn,spawnSync} from "node:child_process";
import {cpSync,copyFileSync,mkdtempSync,mkdirSync,rmSync} from "node:fs";
import {dirname,join,resolve} from "node:path";
import {tmpdir} from "node:os";
import {fileURLToPath} from "node:url";

const repo=resolve(dirname(fileURLToPath(import.meta.url)),"../..");
// Keep the app profile outside the checkout: Git walks upward from a department folder,
// so a profile nested under test-results would make the checkout itself look like a source.
const runtime=mkdtempSync(join(tmpdir(),"sheansuke-playwright-server-"));
const home=join(runtime,"home");
const app=join(runtime,"app");
mkdirSync(home,{recursive:true});
mkdirSync(app,{recursive:true});
// Use an isolated test-mode build: a production build defaults to real agents.
const built=spawnSync(process.execPath,[join(repo,"node_modules","vite","bin","vite.js"),"build","--mode","test","--outDir",join(app,"dist"),"--emptyOutDir"],{cwd:repo,stdio:"inherit",shell:false});
if(built.error||built.status!==0){rmSync(runtime,{recursive:true,force:true});throw built.error??new Error(`Test UI build failed (${built.status})`)}
cpSync(join(repo,"demo"),join(app,"demo"),{recursive:true});
copyFileSync(join(repo,"Cargo.toml"),join(app,"Cargo.toml"));

const executable=process.env.SHEANSUKE_TEST_BINARY
  ?resolve(process.env.SHEANSUKE_TEST_BINARY)
  :join(repo,"target","debug",process.platform==="win32"?"sheansuke-agents.exe":"sheansuke-agents");
const env={...process.env,
  HOME:home,USERPROFILE:home,APPDATA:join(home,"AppData","Roaming"),LOCALAPPDATA:join(home,"AppData","Local"),
  XDG_CONFIG_HOME:join(home,".config"),XDG_DATA_HOME:join(home,".local","share"),
  CODEX_HOME:join(home,".sheansukeagents","codex-home"),
  SHEANSUKE_WEB_PORT:process.env.SHEANSUKE_TEST_PORT??"4380",
  SHEANSUKE_NO_BROWSER:"1",
};
for(const name of ["OPENAI_API_KEY","ANTHROPIC_API_KEY","ANTHROPIC_AUTH_TOKEN","CLAUDE_CODE_OAUTH_TOKEN","GEMINI_API_KEY","GOOGLE_API_KEY","GROQ_API_KEY","MISTRAL_API_KEY","OPENROUTER_API_KEY"])delete env[name];

let stopping=false;
let child;
let exitResolve;
const exited=new Promise(resolveExit=>{exitResolve=resolveExit});
function cleanup(){
  if(stopping)return;
  stopping=true;
  if(child&&!child.killed)child.kill("SIGTERM");
  exited.finally(()=>rmSync(runtime,{recursive:true,force:true}));
}
for(const signal of ["SIGINT","SIGTERM"])process.once(signal,()=>{cleanup();process.exitCode=0});

child=spawn(executable,[],{cwd:app,env,stdio:"inherit",shell:false});
child.once("error",error=>{console.error("Could not start the isolated Sheansuke test server:",error.message);exitResolve();cleanup();process.exitCode=1});
child.once("exit",code=>{exitResolve();if(!stopping){stopping=true;rmSync(runtime,{recursive:true,force:true});process.exitCode=code??1}});
