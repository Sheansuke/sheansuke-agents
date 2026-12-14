/** Where a new agent of a configuration proposal gets its setup (engine: agent.create in modules/orchestration/config_kinds.rs).
 * A department that already has agents COPIES one (an existing agent, or a new agent of the same proposal: `isNew`). In a department
 * with no agents EVERY new agent is made from scratch (the engine sends `copiesFrom: null`), and then the user picks the provider,
 * model and thinking level in each card. */
export type AgentOrigin={kind:"copy";from:string;isNew:boolean}|{kind:"scratch"};

export const originOf=(meta:{copiesFrom:string|null;copiesFromNew?:boolean}):AgentOrigin=>meta.copiesFrom===null?{kind:"scratch"}:{kind:"copy",from:meta.copiesFrom,isNew:meta.copiesFromNew===true};
