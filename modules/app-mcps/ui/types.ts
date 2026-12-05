/** Same shapes as modules/app-mcps/store.rs and proxy.rs (camelCase JSON). */
export type McpTransport="stdio"|"http";
/** auto: read-only tools run freely, the rest ask; ask: every call asks; allow: nothing asks. */
export type McpPolicy="auto"|"ask"|"allow";
export type McpMaskedPair={key:string;hasValue:boolean};
export type McpServer={id:string;name:string;enabled:boolean;transport:McpTransport;command:string;args:string[];env:McpMaskedPair[];cwd:string|null;url:string;headers:McpMaskedPair[];policy:McpPolicy;createdAt:number;updatedAt:number};
/** "dpapi": secrets sealed for the Windows user; "plain": stored as text (not Windows). */
export type McpOverview={allowAgents:boolean;protection:"dpapi"|"plain";file:string;servers:McpServer[]};
/** value null keeps the stored value of that key (editing). */
export type McpPairInput={key:string;value:string|null};
export type McpServerInput={name:string;transport:McpTransport;command:string;args:string[];env:McpPairInput[];cwd:string|null;url:string;headers:McpPairInput[];policy:McpPolicy};
export type McpRevealed={env:{key:string;value:string}[];headers:{key:string;value:string}[]};
export type McpTool={name:string;description:string;readOnly:boolean;destructive:boolean};
export type McpTestResult={ok:boolean;ms:number;tools:McpTool[];error?:string};
export type McpImportItem={name:string;transport:McpTransport;command:string;args:string[];envKeys:string[];url:string;headerKeys:string[];error?:string;warnings:string[]};
