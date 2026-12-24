/** Shapes of the inbound coordinator MCP (engine: modules/inbound-mcp/store.rs and server.rs; camelCase JSON). */
/** "department": tied to ONE department (every token made before scopes existed). "all": the opt-in all-departments token. */
export type InboundScope="department"|"all";
/** What a token may do with agents and departments: nothing ("none", tasks only), read them, or also create empty ones and propose changes. */
export type InboundConfig="none"|"read"|"write";
export type InboundLimits={cooldownSecs:number;burstDepartments:number;burstAgents:number;/** 0 = off. */callsPerMin:number;/** 0 = off. */maxProposals:number};
export type InboundToken={id:string;scope:InboundScope;departmentId:string|null;departmentName:string|null;name:string;createdAt:string;lastUsedAt:string|null;revokedAt:string|null;config:InboundConfig;cooldownSecs:number;burstDepartments:number;burstAgents:number;callsPerMin:number;maxProposals:number;
  /** Autonomous mode 1 (off by default): what this tool sends is accepted/applied on arrival. `autoMode` is what automatic accepts use (simulated = no quota). */
  autoAccept:boolean;autoMode:InboundMode;autoLanguage:"es"|"en"};
export type InboundLogRow={id:number;at:string;tokenName:string;departmentId:string;tool:string;outcome:string;detail:string};
export type InboundPending={departmentId:string;count:number;callers:string[]};
export type InboundOverview={enabled:boolean;running:boolean;port:number;defaultPort:number;url:string;error:string|null;tokens:InboundToken[];backlogAccess?:Record<string,{level:"none"|"read"|"edit"|"queue";mode:InboundMode;language:"es"|"en"}>;pending:InboundPending[];configRevision:number;dataFingerprint:string;proposalsPending:InboundPending[];defaults:InboundLimits;log:InboundLogRow[]};
export type InboundStatus="pending"|"accepted"|"rejected"|"expired";
export type InboundItem={id:string;departmentId:string;tokenId:string;tokenName:string;title:string;text:string;references:string[];status:InboundStatus;createdAt:string;decidedAt:string|null;planId:string|null;conversationId:string|null;
  /** "followup": a message about an existing task; accepting it delivers it where `target` says, after the engine checks the task again. */
  kind?:"task"|"followup";parentId?:string|null;target?:FollowupTarget|null;reply?:string|null;outcome?:{result:string;to?:string;when?:string;why?:string}|null};
export type FollowupTarget={route:"step"|"coordinator";planId:string|null;planRevision:number|null;step:number|null;agent:string|null;stepStatus:string|null};
/** What creating or rotating a token returns: the token text exists only in this answer. */
export type InboundSecret={token:InboundToken;secret:string;url:string};
export type InboundMode="simulated"|"live";
export type InboundProposalKind="instructions"|"skill"|"flow"|"move"|"coordinator"|"setup";
export type InboundProposalStatus="pending"|"applying"|"applied"|"rejected"|"expired"|"stale"|"failed";
/** A change an outside tool asked for; it waits for the user's Apply. `payload`/`before` hold plain text the tool wrote or what is there now. */
/** Pending only: "inEffect" = the change is already how things are; "changed" = what it was based on moved, so Apply would fail as outdated. */
export type InboundObsolete="inEffect"|"changed";
export type InboundNotice={kind:"skillsUnreadable"|"ownSkillsUnreadable"}|{kind:"filesIncomplete";origin:string;skill:string}|{kind:"filesTooLarge"|"fileUnreadable";origin:string;skill:string;path:string}|{kind:"read";origin:string;code:string;ref?:string};
export type InboundReview={agentName:string;setup:{provider:string;model:string|null;effort:string|null;runtime:string|null};instructions:string;instructionsChars:number;skills:{origin:"own"|"shared"|"project";name:string;description:string;chars:number;content:string;files:{path:string;bytes:number;executable:boolean;sha256:string|null;text:string|null;unreadable:boolean}[]}[];others:{origin:string;name:string;status:"off"|"shadowed";shadowedBy:string|null}[];notices:InboundNotice[];noticesHash:string;hash:string;unavailable?:false};
export type InboundReviewUnavailable={unavailable:true;reason:string};
export type InboundProposal={review?:InboundReview|InboundReviewUnavailable;obsolete?:InboundObsolete;id:string;departmentId:string;tokenId:string;tokenName:string;kind:InboundProposalKind;targetId:string|null;summary:string;payload:Record<string,unknown>;before:Record<string,unknown>|unknown[]|null;status:InboundProposalStatus;error:string|null;createdAt:string;decidedAt:string|null};
export type InboundCreated={tokenName:string;kind:"department"|"agent";objectId:string;name:string;createdAt:string};
