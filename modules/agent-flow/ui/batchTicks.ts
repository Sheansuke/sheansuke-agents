// Run: node --experimental-strip-types --test modules/agent-flow/ui/batchTicks.test.ts
/** Ticking rules of a configuration batch (engine: modules/orchestration/config_batch.rs). A change may belong to earlier ones
 * (`dependsOn` holds their indexes): unticking a parent unticks everything that depends on it, ticking a child ticks its parents.
 * The engine enforces the same rule when Apply runs; this only keeps the card honest. */
export type BatchChange={id:string;index:number;dependsOn:number[]};

const byIndex=(changes:BatchChange[],index:number)=>changes.find(c=>c.index===index);

/** The ids ticked after the user toggles `id`. */
export function toggleChange(changes:BatchChange[],ticked:ReadonlySet<string>,id:string):Set<string>{
  const target=changes.find(c=>c.id===id);
  if(!target)return new Set(ticked);
  const next=new Set(ticked);
  if(next.has(id)){
    // Off: this change and, transitively, everything that depends on it.
    const off=new Set<number>([target.index]);
    for(let again=true;again;){again=false;for(const c of changes)if(!off.has(c.index)&&c.dependsOn.some(d=>off.has(d))){off.add(c.index);again=true}}
    for(const c of changes)if(off.has(c.index))next.delete(c.id);
  }else{
    // On: this change and, transitively, the parents it belongs to.
    const on=[target];
    for(let i=0;i<on.length;i++)for(const d of on[i].dependsOn){const p=byIndex(changes,d);if(p&&!on.includes(p))on.push(p)}
    for(const c of on)next.add(c.id);
  }
  return next;
}

/** The changes that go off together with `id` when it is unticked (for the card's note). */
export function dependentsOf(changes:BatchChange[],id:string):string[]{
  const target=changes.find(c=>c.id===id);
  if(!target)return [];
  const off=new Set<number>([target.index]);
  for(let again=true;again;){again=false;for(const c of changes)if(!off.has(c.index)&&c.dependsOn.some(d=>off.has(d))){off.add(c.index);again=true}}
  return changes.filter(c=>off.has(c.index)&&c.id!==id).map(c=>c.id);
}
