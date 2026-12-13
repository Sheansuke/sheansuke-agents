import type {RunRecord} from "../modules/run-details";
export type Phase="codex"|"claude"|"approval"|"saved"|"failed"|"interrupted";
export type Run={id:string; mode:"simulated"|"live"; phase:Phase; revision:number; analysis:string|null; proposal:string|null; detail:string};

export type AgentId=string;
export type Provider="codex"|"claude"|"antigravity";
/** Providers with a usable integration in the UI. The engine may still store others (grok, cursor) that have no live integration. */
export const PROVIDERS:readonly Provider[]=["codex","claude","antigravity"];
/** Where an agent's platform CLI gets its model: "ollama" = a local Ollama model (the platform is still `provider`: claude or codex). */
export type Runtime="ollama";
/** Key of the model catalog an agent uses: its provider's, or "ollama" for a local-model agent. */
export type CatalogKey=Provider|"ollama";
export const catalogKey=(agent:{provider:Provider;runtime?:Runtime|null}):CatalogKey=>agent.runtime==="ollama"?"ollama":agent.provider;
export const isProvider=(id:string):id is Provider=>(PROVIDERS as readonly string[]).includes(id);
/** departmentId null means the agent is in the lobby, outside every department. */
/** instructions: what the user wants the agent to be and do (role, goal, responsibilities, way of working); "" when none. */
export type DepartmentAgent={id:AgentId;departmentId:string|null;name:string;provider:Provider;enabled:boolean;defaultModel:string|null;defaultEffort:string|null;instructions:string;
  /** Absolute path of the agent's own folder (skills, settings), named by its id. Older engines may omit it. */
  folder?:string;
  /** Turn in the department's ordered flow (1 = first); null when not active in the flow (phase D.1). */
  flowPosition?:number|null;
  /** The department's planning coordinator: at most one per department, never with a turn in the flow. */
  isCoordinator?:boolean;
  /** "ollama" when the agent runs a local Ollama model through its platform CLI (`provider`); null/absent otherwise. */
  runtime?:Runtime|null};
/** Same limit as the engine (characters, counted as Unicode code points). */
export const MAX_AGENT_INSTRUCTIONS=8000;
/** folder: absolute path of the department folder, derived from the id (renaming does not move it). */
export type DepartmentInfo={id:string;name:string;folder:string};
/** An extra folder the user assigned to a department. exists is false when it was moved or deleted later; broad marks drive roots, the user folder and system folders. */
export type DepartmentFolder={id:string;departmentId:string;path:string;createdAt:string;exists:boolean;broad:boolean};
/** replaced: assigned folders that were inside the new one and were replaced by it. */
export type AddedDepartmentFolder={folder:DepartmentFolder;replaced:string[]};
/** The department that always exists. The engine decides which department is active (shown in the scene and used by chat). */
export const DEFAULT_DEPARTMENT="default";
export type ChatMode="simulated"|"live";
export type ChatTurn={role:"user"|"assistant";text:string};

export type ModelChoice={id:string;label:string;efforts:string[];isDefault?:boolean};
export type AgentModels=Partial<Record<AgentId,string>>;
export type AgentEfforts=Partial<Record<AgentId,string>>;

export type Language="en"|"es";

export type TokenUsage={input_tokens:number|null;output_tokens:number|null;cached_input_tokens:number|null;cache_creation_input_tokens:number|null};
/** turnId: the agent turn that wrote the reply; its file changes are logged under it (see modules/agent-files/ui/undo.ts). */
/** run: the engine's run details of the turn (modules/run-details), also stored with the reply when it is saved. */
export type ChatReply={text:string;usage:TokenUsage|null;turnId?:string;run?:RunRecord};

export type UsageWindow={kind:string;used_percent:number;window_minutes:number|null;resets_at:string|null};
