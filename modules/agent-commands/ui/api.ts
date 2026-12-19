import {invoke,isTauri} from "@tauri-apps/api/core";

export type CommandRun={
  id:string;departmentId:string;agentId:string;agentName:string;flowId:string|null;
  command:string;cwd:string;status:"running"|"done"|"failed"|"cancelled"|"timedOut"|"interrupted";
  result:{exitCode:number|null;cancelled:boolean;timedOut:boolean;stdout:string;stderr:string;stdoutTruncated:boolean;stderrTruncated:boolean}|null;
  error:string|null;
};

/** Read the engine's persisted command activity. A flow ID links a run to a task. */
export async function commandRuns(departmentId:string):Promise<CommandRun[]>{
  if(isTauri())return invoke("command_runs",{departmentId});
  const response=await fetch(`/api/departments/${encodeURIComponent(departmentId)}/command-runs`);
  if(!response.ok)throw Error("commands.readFailed");
  return response.json();
}
