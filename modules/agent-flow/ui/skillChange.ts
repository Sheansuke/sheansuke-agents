// Run: node --experimental-strip-types --test modules/agent-flow/ui/skillChange.test.ts
/** Card rules for Skill changes of a configuration batch (engine: modules/orchestration/config_skills.rs). The engine enforces the
 * same rules when Apply runs; these only keep the card honest. */
export type DiffLine={op:"same"|"add"|"del";text:string};
export type SkillMeta={agent:string;agentIsNew?:boolean;skill:string;diff?:DiffLine[];rewrite?:boolean;flags?:string[];secret?:boolean;outdated?:boolean;
  budget?:{limit:number;reducedBefore:number;reducedAfter:number}|null};
export type CheckedChange={id:string;flags?:string[];problems:string[]};

export const isSkillKind=(kind:string)=>kind==="skill.create"||kind==="skill.edit";

/** Lines added and removed by a diff. */
export function diffCounts(diff:DiffLine[]):{added:number;removed:number}{
  let added=0,removed=0;
  for(const l of diff){if(l.op==="add")added++;else if(l.op==="del")removed++}
  return {added,removed};
}

/** Context around changes: unchanged runs longer than 2*context+1 lines fold into one "…N unchanged lines" entry. */
export type ShownLine=DiffLine|{op:"skip";count:number};
export function foldDiff(diff:DiffLine[],context=2):ShownLine[]{
  const keep=diff.map(()=>false);
  diff.forEach((l,i)=>{if(l.op!=="same")for(let j=Math.max(0,i-context);j<=Math.min(diff.length-1,i+context);j++)keep[j]=true});
  const out:ShownLine[]=[];
  for(let i=0;i<diff.length;){
    if(keep[i]){out.push(diff[i]);i++;continue}
    let j=i;while(j<diff.length&&!keep[j])j++;
    out.push({op:"skip",count:j-i});i=j;
  }
  return out;
}

/** Whether Apply can run for the ticked changes: none has a problem, and every flagged one is confirmed a second time. */
export function applyCheck(changes:CheckedChange[],ticked:ReadonlySet<string>,confirmed:ReadonlySet<string>):{blocked:boolean;unconfirmed:string[]}{
  const picked=changes.filter(c=>ticked.has(c.id));
  return {blocked:picked.some(c=>c.problems.length>0),unconfirmed:picked.filter(c=>(c.flags?.length??0)>0&&!confirmed.has(c.id)).map(c=>c.id)};
}

/** The confirmations to send: only ticked, flagged changes the user confirmed. */
export const confirmedToSend=(changes:CheckedChange[],ticked:ReadonlySet<string>,confirmed:ReadonlySet<string>)=>
  changes.filter(c=>ticked.has(c.id)&&confirmed.has(c.id)&&(c.flags?.length??0)>0).map(c=>c.id);
