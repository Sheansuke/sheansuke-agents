// Run: node --experimental-strip-types --test modules/agent-flow/ui/instructionsChange.test.ts
/** Card rules for an `agent.instructions` change of a configuration batch (engine: modules/orchestration/config_instructions.rs): the
 * WHOLE new instructions of an EXISTING agent (never the coordinator), shown as a line diff. The engine checks the same things when
 * Apply runs (hash guard, busy agent, secrets, second confirmation of flagged lines); these only keep the card honest. */
import type {DiffLine} from "./skillChange.ts";

export type InstructionsMeta={agent:string;diff?:DiffLine[];rewrite?:boolean;flags?:string[];secret?:boolean;outdated?:boolean;
  chars?:number;limit?:number;reason?:string|null;inFlow?:boolean};

export const isInstructionsKind=(kind:string)=>kind==="agent.instructions";

/** "1,234 / 8,000" style counter of the new text, and whether it is close to the limit (90% or more). */
export function charsInfo(meta:Pick<InstructionsMeta,"chars"|"limit">):{chars:number;limit:number;near:boolean}|null{
  if(typeof meta.chars!=="number"||typeof meta.limit!=="number"||meta.limit<=0)return null;
  return {chars:meta.chars,limit:meta.limit,near:meta.chars>=meta.limit*0.9};
}
