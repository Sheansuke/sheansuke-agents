/** Agents the "Add agent" form can bring into a department: the ones in the lobby (they simply join) and the ones that live in
 * other departments (moved or duplicated here). Coordinators stay out: the coordinator slot owns that role. `nameTaken`
 * mirrors the engine's per-department handle uniqueness (spaces become `_`, case ignored), so the row says why it is disabled. */
type Like={id:string;name:string;departmentId:string|null;isCoordinator?:boolean};
export type Existing<A extends Like=Like>={agent:A;nameTaken:boolean};
export type ExistingGroups<A extends Like=Like>={lobby:Existing<A>[];elsewhere:Existing<A>[]};
const handle=(name:string)=>name.trim().split(/\s+/).join("_").toLowerCase();
export function existingAgents<A extends Like>(agents:A[],departmentId:string):ExistingGroups<A>{
  const taken=new Set(agents.filter(a=>a.departmentId===departmentId).map(a=>handle(a.name)));
  const make=(a:A):Existing<A>=>({agent:a,nameTaken:taken.has(handle(a.name))});
  const others=agents.filter(a=>a.departmentId!==departmentId&&!a.isCoordinator);
  return {lobby:others.filter(a=>a.departmentId===null).map(make),elsewhere:others.filter(a=>a.departmentId!==null).map(make)};
}
