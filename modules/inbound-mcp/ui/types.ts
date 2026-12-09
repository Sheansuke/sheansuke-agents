/** Shapes of the inbound coordinator MCP (engine: modules/inbound-mcp/store.rs and server.rs; camelCase JSON). */
/** "department": tied to ONE department (every token made before scopes existed). "all": the opt-in all-departments token. */
export type InboundScope="department"|"all";
export type InboundToken={id:string;scope:InboundScope;departmentId:string|null;departmentName:string|null;name:string;createdAt:string;lastUsedAt:string|null;revokedAt:string|null};
export type InboundLogRow={at:string;tokenName:string;departmentId:string;tool:string;outcome:string;detail:string};
export type InboundPending={departmentId:string;count:number;callers:string[]};
export type InboundOverview={enabled:boolean;running:boolean;port:number;defaultPort:number;url:string;error:string|null;tokens:InboundToken[];pending:InboundPending[];log:InboundLogRow[]};
export type InboundStatus="pending"|"accepted"|"rejected"|"expired";
export type InboundItem={id:string;departmentId:string;tokenId:string;tokenName:string;title:string;text:string;references:string[];status:InboundStatus;createdAt:string;decidedAt:string|null;planId:string|null;conversationId:string|null};
/** What creating or rotating a token returns: the token text exists only in this answer. */
export type InboundSecret={token:InboundToken;secret:string;url:string};
export type InboundMode="simulated"|"live";
