/** Same shapes as modules/agent-files/gate.rs and access.rs (camelCase JSON). */
/** "ask": an agent of an ordered flow asks before an important action (phase D.1); path is what it intends to do.
 * "mcp": a tool call to one of the app's MCP servers (phase C.3); path is "server › tool". */
export type FileOp="list"|"read"|"find"|"write"|"edit"|"createFolder"|"move"|"delete"|"restore"|"mcp"|"ask"|"agentDelete"|"agentRestore"|"chatDelete"|"chatRestore";
export type FileReason="agentRequest"|"outside"|"link"|"sensitive"|"gitData"|"protected"|"readOnly"|"mcpAsk"|"mcpTrustRead"|"mcpUnknown"|"mcpDestructive"|"mcpNotReadOnly";
export type FilePreview={kind:"text"|"edit"|"delete"|"move"|"folder"|"list"|"mcp"|"request"|"command";before?:string;after?:string;truncated:boolean;exists:boolean;isDir:boolean;size?:number};
export type FileApproval={id:string;departmentId:string;agentId:string;agentName:string;op:FileOp;path:string;to?:string;reasons:FileReason[];preview:FilePreview;createdAt:number;expiresAt:number;
  /** The ordered flow whose step waits for this approval (phase D.1). */
  flowId?:string;command?:{command:string;cwd:string;shell:string;os:string;canRemember:boolean;canShare?:boolean;project?:string|null}};
export type FileOutcome="done"|"failed"|"rejected"|"expired";
export type FileApprovalKind="notNeeded"|"approved"|"rejected"|"expired"|"user";
export type FileActivityEntry={id:string;time:number;departmentId:string;agentId:string;agentName:string;op:FileOp;path:string;to?:string;outcome:FileOutcome;approval:FileApprovalKind;reasons:FileReason[];bytes?:number;trashId?:string;error?:string;restorable:boolean;
  /** What Undo needs: the agent turn, the flow and step it belonged to (absent on entries logged before Undo existed). */
  turnId?:string;flowId?:string;flowStep?:number;created?:boolean};
