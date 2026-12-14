/** Where a new agent of a configuration proposal gets its setup (engine: agent.create in modules/orchestration/config_kinds.rs).
 * A department that already has agents always COPIES one; only the first agent of an empty department is made from scratch
 * (the engine sends `copiesFrom: null`), and then the user picks the provider, model and thinking level in the card. */
export type AgentOrigin={kind:"copy";from:string}|{kind:"scratch"};

export const originOf=(meta:{copiesFrom:string|null}):AgentOrigin=>meta.copiesFrom===null?{kind:"scratch"}:{kind:"copy",from:meta.copiesFrom};
