// Run: node --experimental-strip-types --test modules/agent-flow/ui/settingsChange.test.ts
/** Card rules for an `agent.settings` change of a configuration batch (engine: modules/orchestration/config_settings.rs): the provider,
 * model and thinking level of an EXISTING agent, shown as "from X to Y" per field. The engine checks the same things when Apply runs. */
export type Setup={provider:string;model:string|null;effort:string|null};
export type SettingsRisk="newSession"|"providerSwitch"|"effortUp"|"quotaLow"|"quotaExhausted";
export type SettingsMeta={agent:string;gone?:boolean;from?:Setup;to?:Setup;changed?:(keyof Setup)[];risks?:SettingsRisk[];reason?:string|null;inFlow?:boolean;
  quota?:{status?:string;lowestRemainingPercent?:number}|null;available:{id:string;models:string[]|null;efforts:string[]}[]};

export const isSettingsKind=(kind:string)=>kind==="agent.settings";

export type FieldRow={field:keyof Setup;from:string|null;to:string|null;changed:boolean};
/** One row per field, in a fixed order; `null` is the client default. A field the card shows as unchanged is still listed, so the user
 * sees the whole setup the agent will have. */
export function fieldRows(meta:Pick<SettingsMeta,"from"|"to">):FieldRow[]{
  if(!meta.from||!meta.to)return [];
  return (["provider","model","effort"] as const).map(field=>({field,from:meta.from![field],to:meta.to![field],changed:meta.from![field]!==meta.to![field]}));
}

/** Risks worth an amber warning (the rest are plain notes): a provider switch and a provider with no quota left. */
export const isSeriousRisk=(r:SettingsRisk)=>r==="providerSwitch"||r==="quotaExhausted";
